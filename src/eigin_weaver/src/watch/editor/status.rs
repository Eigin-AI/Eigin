// Model and account labels are presentation only. Accept tokens, never arbitrary dialog text.
pub(super) fn model(line: &str) -> bool {
    if line.starts_with('↑') {
        return usage(line);
    }
    match line.split_once(' ') {
        Some((model, account)) => token(model) && label(account),
        None => label(line),
    }
}

fn token(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
        && !s.contains("...")
        && s.chars()
            .all(|c| c.is_alphanumeric() || "-_.:/+".contains(c))
}

fn label(s: &str) -> bool {
    s.strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .is_some_and(|label| !label.contains('/') && token(label))
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn decimal(value: &str) -> bool {
    match value.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(value),
    }
}

fn count(value: &str) -> bool {
    decimal(value.strip_suffix(['k', 'M', 'G']).unwrap_or(value))
}

fn percent(value: &str) -> bool {
    value.strip_suffix('%').is_some_and(decimal)
}

fn usage(line: &str) -> bool {
    let fields: Vec<_> = line.split(' ').filter(|s| !s.is_empty()).collect();
    let Some((counts, rest)) = fields.split_at_checked(5) else {
        return false;
    };
    let rest = match rest {
        [account, rest @ ..] if label(account) => rest,
        rest => rest,
    };
    let [context, mode, provider, name, "•", effort] = rest else {
        return false;
    };
    counters(counts)
        && context_window(context)
        && [mode, provider].into_iter().all(|s| label(s))
        && [name, effort].into_iter().all(|s| token(s))
}

fn counters(counts: &[&str]) -> bool {
    let [input, output, read, hit, cost] = counts else {
        return false;
    };
    input.strip_prefix('↑').is_some_and(count)
        && output.strip_prefix('↓').is_some_and(count)
        && read.strip_prefix('R').is_some_and(count)
        && hit.strip_prefix("CH").is_some_and(percent)
        && cost.strip_prefix('$').is_some_and(decimal)
}

fn context_window(context: &str) -> bool {
    context
        .split_once('/')
        .is_some_and(|(used, limit)| percent(used) && count(limit))
}

pub(super) fn stage(line: &str) -> bool {
    if line == "Ops > Ops" {
        return true;
    }
    let Some((done, total)) = line
        .strip_prefix("⚙️ Ops > Ops ✅ ")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    digits(done)
        && digits(total)
        && matches!((done.parse::<u32>(), total.parse::<u32>()), (Ok(n), Ok(m)) if n <= m && m > 0)
}
