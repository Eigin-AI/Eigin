use anyhow::{Context, Result, ensure};
use std::path::Path;
use std::process::Command;

use crate::{config, localize};

/// Product scope shared by lint and format.
#[derive(clap::Args)]
pub struct Args {
    /// All includes Rust tooling. Gallery includes the shared UI library.
    #[arg(value_enum, default_value = "all")]
    target: Target,
}

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
enum Target {
    All,
    Ios,
    Webapp,
    Website,
    Gallery,
    Contributor,
    Relay,
    Cli,
    Sdk,
    Docs,
}

/// Check files without edits or apply formatting fixes.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Check,
    Write,
}

/// Run every selected lint check; stop formatting on the first failure.
pub fn run(args: Args, mode: Mode) -> Result<()> {
    let root = config::repo_root()?;
    ensure!(!root.is_empty(), "run inside the Eigin repository");
    let target = args.target;
    let mut passed = true;
    for mut cmd in commands(Path::new(&root), target, mode)? {
        let status = cmd.status().with_context(|| {
            let setup = match cmd.get_program().to_str() {
                Some("swiftformat") => "install SwiftFormat (`brew install swiftformat`)",
                Some("cargo") => "install Rust via rustup and run `rustup component add rustfmt`",
                _ => "install Node.js and run `npm ci` at the repository root",
            };
            format!("running {cmd:?}; {setup}")
        })?;
        if !status.success() {
            eprintln!("{cmd:?} failed ({status})");
            ensure!(mode == Mode::Check, "formatting failed");
            passed = false;
        }
    }
    if mode == Mode::Check && matches!(target, Target::All | Target::Ios) {
        passed &= localize::validate_all(&root)?;
    }
    ensure!(passed, "one or more lint checks failed");
    Ok(())
}

fn commands(root: &Path, target: Target, mode: Mode) -> Result<Vec<Command>> {
    let includes = |product| target == Target::All || target == product;
    let mut commands = Vec::new();
    if includes(Target::Ios) {
        commands.push(swift(
            root,
            mode,
            &[
                "src/eigin_ios/Sources",
                "src/eigin_ios/Tests",
                "src/eigin_ios/Widgets",
            ],
        ));
    }
    if includes(Target::Relay) {
        commands.push(rust(root, mode, "src/eigin_relay", RustScope::Package));
    }
    if target == Target::All {
        commands.push(rust(root, mode, "tools", RustScope::Package));
    }
    if includes(Target::Cli) {
        // cargo fmt --all follows the CLI's path dependency into the SDK.
        commands.push(rust(root, mode, "src/eigin_cli", RustScope::PinnedPackage));
    }
    if includes(Target::Sdk) {
        commands.push(rust(
            root,
            mode,
            "src/eigin_sdk",
            RustScope::PinnedWorkspace,
        ));
        commands.push(swift(
            root,
            mode,
            &[
                "src/eigin_sdk/apple/EiginSDK/Sources/EiginSDK",
                "src/eigin_sdk/apple/EiginSDK/Tests",
                "src/eigin_sdk/apple/EiginSDK/Package.swift",
                "src/eigin_sdk/tests/swift/Tests",
                "src/eigin_sdk/tests/swift/Package.swift",
            ],
        ));
    }
    web_commands(root, target, mode, &mut commands)?;
    Ok(commands)
}

fn swift(root: &Path, mode: Mode, paths: &[&str]) -> Command {
    let mut cmd = Command::new("swiftformat");
    if mode == Mode::Check {
        cmd.args(["--lint", "--quiet"]);
    }
    cmd.args(paths.iter().map(|path| root.join(path)));
    cmd
}

enum RustScope {
    Package,
    PinnedPackage,
    PinnedWorkspace,
}

fn rust(root: &Path, mode: Mode, dir: &str, scope: RustScope) -> Command {
    let mut cmd = Command::new("cargo");
    if !matches!(scope, RustScope::Package) {
        cmd.arg("+1.99.1");
    }
    cmd.args(["fmt", "--manifest-path"])
        .arg(root.join(dir).join("Cargo.toml"));
    if matches!(scope, RustScope::PinnedWorkspace) {
        cmd.arg("--all");
    }
    if mode == Mode::Check {
        cmd.args(["--", "--check"]);
    }
    cmd
}

fn web_commands(
    root: &Path,
    target: Target,
    mode: Mode,
    commands: &mut Vec<Command>,
) -> Result<()> {
    use Target::*;
    let scopes: &[(Target, &str, &[&str])] = &[
        (Sdk, ".", &["src/eigin_sdk/web"]),
        (
            Webapp,
            ".",
            &["--plugin", "prettier-plugin-svelte", "src/eigin_web"],
        ),
        (Gallery, "design/web", &["src", "tests"]),
        (Website, "src/eigin_website", &["."]),
        (
            Contributor,
            ".",
            &[
                "--plugin",
                "prettier-plugin-svelte",
                "src/eigin_contributors/src",
                "src/eigin_contributors/tests",
                "src/eigin_contributors/scripts",
            ],
        ),
        // Contributor agreements are signed by version and must stay byte-identical.
        (
            Docs,
            ".",
            &["docs/src/**/*.md", "!docs/src/contributing/*-agreement.md"],
        ),
    ];
    for &(product, dir, paths) in scopes {
        if target != All && product != target {
            continue;
        }
        let mut prettier = web_tool(root, dir, "prettier")?;
        prettier.arg(if mode == Mode::Check {
            "--check"
        } else {
            "--write"
        });
        if dir == "." {
            prettier.args(["--ignore-path", ".gitignore"]);
        }
        prettier.args(paths);
        commands.push(prettier);
        if product == Gallery {
            let mut eslint = web_tool(root, dir, "eslint")?;
            if mode == Mode::Write {
                eslint.arg("--fix");
            }
            eslint.arg(".");
            commands.push(eslint);
        }
    }
    Ok(())
}

fn web_tool(root: &Path, dir: &str, name: &str) -> Result<Command> {
    let path = root.join("node_modules/.bin").join(name);
    ensure!(
        path.is_file(),
        "missing {name}; run `npm ci` at the repository root"
    );
    let mut cmd = Command::new(path);
    cmd.current_dir(root.join(dir));
    Ok(cmd)
}
