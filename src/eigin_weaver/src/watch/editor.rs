//! Recognize a complete, empty Pi editor for the already verified participant.
use anyhow::{Result, ensure};
use rustix::fs::{Mode, OFlags, open, openat};
use std::{fs::File, io::Read, path::Path};

mod status;
#[cfg(test)]
mod tests;

/// The footer corroborates a pinned checkout; it cannot establish session identity.
pub(crate) fn blank(raw: &[u8], checkout: &Path) -> bool {
    if raw.len() > 16384 {
        return false;
    }
    let Ok(clean) = footer(raw) else {
        return false;
    };
    let lines: Vec<_> = clean.lines().collect();
    let [top, edit, bottom, path, model, stage] = lines.as_slice() else {
        return false;
    };
    blank_row([top, edit, bottom])
        && checkout_line(path, checkout)
        && status::model(model)
        && status::stage(stage)
}

fn blank_row([top, edit, bottom]: [&str; 3]) -> bool {
    let width = top.chars().count();
    width >= 24
        && top == bottom
        && top.chars().all(|c| c == '─')
        && edit.len() == width
        && edit.bytes().all(|c| c == b' ')
}

fn checkout_line(line: &str, checkout: &Path) -> bool {
    let Some((path, branch)) = location(line) else {
        return false;
    };
    path_matches(path, checkout)
        && branch_name(branch)
        && current_branch(checkout).is_ok_and(|head| head == branch)
}

fn location(line: &str) -> Option<(&str, &str)> {
    if line.chars().any(char::is_control) {
        return None;
    }
    let location = match line.split_once(" • ") {
        None => line,
        Some((location, title)) if session_title(title) => location,
        Some(_) => return None,
    };
    let (path, branch) = location.strip_suffix(')')?.rsplit_once(" (")?;
    if path.ends_with(')') && path.contains(" (") {
        return None;
    }
    Some((path, branch))
}

// Read Git's symbolic HEAD without running repository code or following links.
fn current_branch(checkout: &Path) -> Result<String> {
    let text = read_head(checkout)?;
    let branch = text
        .strip_suffix('\n')
        .unwrap_or(&text)
        .strip_prefix("ref: refs/heads/")
        .ok_or_else(|| anyhow::anyhow!("Unknown branch"))?;
    Ok(branch.to_owned())
}

fn read_head(checkout: &Path) -> Result<String> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let git = open(
        checkout.join(".git"),
        flags | OFlags::DIRECTORY,
        Mode::empty(),
    )?;
    let head = File::from(openat(git, "HEAD", flags, Mode::empty())?);
    ensure!(head.metadata()?.is_file(), "Invalid HEAD");
    let mut text = String::new();
    head.take(4097).read_to_string(&mut text)?;
    ensure!(text.len() <= 4096, "Oversize HEAD");
    Ok(text)
}

fn session_title(title: &str) -> bool {
    !title.is_empty()
        && title.trim() == title
        && !title.ends_with("...")
        && title.chars().any(char::is_alphanumeric)
        && title
            .chars()
            .all(|c| c.is_alphanumeric() || " -_.,:'".contains(c))
}

// Only render an alias for the already pinned absolute cwd, never resolve a footer path.
fn path_matches(path: &str, checkout: &Path) -> bool {
    if !checkout.is_absolute() {
        return false;
    }
    checkout.as_os_str() == path
        || home_alias(checkout).is_some_and(|alias| alias.as_os_str() == path)
}

fn home_alias(checkout: &Path) -> Option<std::path::PathBuf> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    if !home.is_absolute() {
        return None;
    }
    let relative = checkout.strip_prefix(home).ok()?;
    if relative.as_os_str().is_empty() {
        return Some("~".into());
    }
    Some(Path::new("~").join(relative))
}

fn branch_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('.')
        && ["..", "@{"].iter().all(|bad| !name.contains(bad))
        && !name
            .chars()
            .any(|c| c.is_whitespace() || "()~^:?*[\\".contains(c))
        && name.split('/').all(branch_component)
}

fn branch_component(part: &str) -> bool {
    !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock")
}

fn footer(raw: &[u8]) -> Result<String> {
    let mut bytes = raw.iter().copied();
    let mut clean = Vec::new();
    while let Some(b) = bytes.next() {
        if b != 27 {
            clean.push(b);
            continue;
        }
        skip_color(&mut bytes)?;
    }
    Ok(String::from_utf8(clean)?)
}

fn skip_color(bytes: &mut impl Iterator<Item = u8>) -> Result<()> {
    ensure!(bytes.next() == Some(b'['), "Unknown escape");
    let end = bytes.find(|b| !matches!(b, b'0'..=b'9' | b';'));
    ensure!(end == Some(b'm'), "Unsafe terminal control");
    Ok(())
}
