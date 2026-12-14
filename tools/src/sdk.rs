//! Reproducible SDK bindings and local artifacts.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;
use std::process::Command;

mod apple;
pub mod notices;
mod wasm_bindgen;
mod wasm_toolchain;
pub(crate) use wasm_bindgen::ensure as ensure_wasm_bindgen;
pub(crate) use wasm_toolchain::run as run_wasm;

/// SDK runtime to compile independently of host binding generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Runtime {
    Native,
    Wasm,
}

/// Independently selectable SDK outputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::Subcommand)]
pub enum SdkTarget {
    #[default]
    All,
    Apple,
    Web,
    /// Generate shared runtime notices without building bindings.
    Notices {
        /// Verify committed notices without writing files.
        #[arg(long)]
        check: bool,
    },
}

/// Check host and build prerequisites before version synchronization.
pub fn preflight(root: &str, target: SdkTarget) -> Result<()> {
    if matches!(target, SdkTarget::Notices { .. }) {
        return Ok(());
    }
    if matches!(target, SdkTarget::Apple | SdkTarget::All)
        && (!cfg!(target_os = "macos")
            || !Command::new("xcodebuild")
                .arg("-version")
                .output()
                .is_ok_and(|out| out.status.success()))
    {
        bail!(
            "Apple SDK bindings require macOS and Xcode. Install Xcode and select it with xcode-select."
        );
    }
    ensure_web_dependencies(root)?;
    if matches!(target, SdkTarget::Web | SdkTarget::All) {
        wasm_toolchain::tools()?;
    }
    Ok(())
}

/// Generate SDK host artifacts without loading application configuration.
pub fn generate(root: &str, target: SdkTarget) -> Result<()> {
    if let SdkTarget::Notices { check } = target {
        return notices::generate(root, check);
    }
    crate::prompts::catalog::generate(root, false)?;
    notices::generate(root, false)?;
    if matches!(target, SdkTarget::Web | SdkTarget::All) {
        web(root)?;
    }
    if matches!(target, SdkTarget::Apple | SdkTarget::All) {
        apple::generate(root)?;
    }
    Ok(())
}

/// Build the selected SDK runtime, or both with the pinned toolchain.
pub fn build(root: &str, runtime: Option<Runtime>) -> Result<()> {
    let mut cargo = Command::new("cargo");
    cargo
        .args(["build", "--locked", "-p", "eigin_sdk"])
        .current_dir(Path::new(root).join("src/eigin_sdk"));
    if runtime != Some(Runtime::Wasm) {
        run(&mut cargo)?;
    }
    if runtime != Some(Runtime::Native) {
        run_wasm(cargo.args(["--target", "wasm32-unknown-unknown"]))?;
    }
    Ok(())
}

fn web(root: &str) -> Result<()> {
    let cli = Path::new(root).join("node_modules/.bin/ubrn");
    let staging = format!("{root}/src/eigin_sdk/target/web-bindings");
    if Path::new(&staging).exists() {
        fs::remove_dir_all(&staging)?;
    }
    run_wasm(
        Command::new(cli)
            .env("UBRN_WASM_BINDGEN", wasm_bindgen::ensure(root)?)
            .args([
                "build",
                "wasm2",
                "--config",
                "ubrn.config.yaml",
                "--release",
            ])
            .current_dir(format!("{root}/src/eigin_sdk/web")),
    )?;
    sync_generated(
        Path::new(&staging),
        Path::new(&format!("{root}/src/eigin_sdk/web/src/generated")),
    )
}

/// Require workspace tooling installed from the shared lockfile.
pub(crate) fn ensure_web_dependencies(root: &str) -> Result<()> {
    let modules = Path::new(root).join("node_modules/.bin");
    for tool in ["ubrn", "vite"] {
        if !modules.join(tool).is_file() {
            bail!("Missing {tool}. Run `npm ci` at the repository root.");
        }
    }
    Ok(())
}

fn copy_if_changed(source: &Path, destination: &Path) -> Result<()> {
    if fs::read(destination).ok().as_deref() != Some(fs::read(source)?.as_slice()) {
        fs::copy(source, destination)?;
    }
    Ok(())
}

/// Synchronize a dedicated generated tree while preserving unchanged file timestamps.
fn sync_generated(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(destination)? {
        let entry = entry?;
        if !source.join(entry.file_name()).exists() {
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            sync_generated(&entry.path(), &target)?;
        } else {
            copy_if_changed(&entry.path(), &target)?;
        }
    }
    Ok(())
}

pub(crate) fn run(command: &mut Command) -> Result<()> {
    // Respect the SDK toolchain file when launched through the repository tools crate.
    command.env_remove("RUSTUP_TOOLCHAIN");
    let status = command
        .status()
        .with_context(|| format!("running {command:?}"))?;
    if !status.success() {
        bail!("SDK command failed: {command:?}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_workspace_tools_report_setup_command() {
        let root = tempfile::tempdir().unwrap();
        let error = ensure_web_dependencies(root.path().to_str().unwrap()).unwrap_err();
        assert!(error.to_string().contains("npm ci"));
    }

    #[test]
    fn generated_sync_removes_stale_files_and_keeps_unchanged_outputs() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("generated");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&destination).unwrap();
        fs::write(source.join("api.ts"), "current").unwrap();
        fs::write(destination.join("api.ts"), "current").unwrap();
        fs::write(destination.join("stale.ts"), "old").unwrap();
        let before = fs::metadata(destination.join("api.ts"))
            .unwrap()
            .modified()
            .unwrap();
        sync_generated(&source, &destination).unwrap();
        assert!(!destination.join("stale.ts").exists());
        assert_eq!(
            before,
            fs::metadata(destination.join("api.ts"))
                .unwrap()
                .modified()
                .unwrap()
        );
        fs::write(source.join("api.ts"), "updated").unwrap();
        sync_generated(&source, &destination).unwrap();
        assert_eq!(
            fs::read_to_string(destination.join("api.ts")).unwrap(),
            "updated"
        );
    }
}
