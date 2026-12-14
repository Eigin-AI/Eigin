use anyhow::{Context, Result, ensure};
use std::path::Path;
use std::process::Command;

use crate::sdk::{self, SdkTarget};
use crate::{codegen, config, design, knowledge, localize, prompts, version};

/// Generate product prerequisites, defaulting to all standard outputs.
#[derive(clap::Args, Default)]
pub struct GenerateArgs {
    #[command(subcommand)]
    target: Option<GenerateTarget>,
}

impl GenerateArgs {
    /// Select only the outputs required by the iOS application.
    pub fn ios() -> Self {
        Self {
            target: Some(GenerateTarget::Ios),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::Subcommand)]
#[command(disable_help_subcommand = true)]
enum GenerateTarget {
    #[default]
    All,
    Ios,
    Webapp,
    Website,
    Gallery,
    Contributor,
    Docs,
    /// Generate both SDK hosts by default.
    #[command(disable_help_subcommand = true)]
    Sdk {
        #[command(subcommand)]
        target: Option<SdkTarget>,
    },
}

/// Apple-dependent workflows that must validate the host before loading configuration.
#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Prerequisites {
    Ios,
    All,
    Sdk,
}

/// Check the requested workflow without resolving secrets or writing outputs.
pub fn check(root: &str, workflow: Prerequisites) -> Result<()> {
    if !matches!(workflow, Prerequisites::Sdk) {
        ensure!(
            is_installed("xcodegen"),
            "iOS generation requires macOS and Xcode. Install XcodeGen with `brew install xcodegen`."
        );
    }
    let host = match workflow {
        Prerequisites::Ios => SdkTarget::Apple,
        Prerequisites::All | Prerequisites::Sdk => SdkTarget::All,
    };
    sdk::preflight(root, host)
}

/// Generate the requested outputs, sharing SDK and design work across products.
pub fn run(args: GenerateArgs) -> Result<()> {
    let root = config::repo_root()?;
    let target = args.target.unwrap_or_default();
    let host = match target {
        GenerateTarget::Docs => return design::web::generate_docs(&root),
        GenerateTarget::Sdk { target } => Some(target.unwrap_or_default()),
        GenerateTarget::Ios => Some(SdkTarget::Apple),
        GenerateTarget::All => Some(SdkTarget::All),
        GenerateTarget::Webapp => Some(SdkTarget::Web),
        GenerateTarget::Website | GenerateTarget::Gallery | GenerateTarget::Contributor => None,
    };
    if let Some(SdkTarget::Notices { check }) = host {
        return sdk::notices::generate(&root, check);
    }
    match (target, host) {
        (GenerateTarget::Ios, _) => check(&root, Prerequisites::Ios)?,
        (GenerateTarget::All, _) => check(&root, Prerequisites::All)?,
        (_, Some(host)) => sdk::preflight(&root, host)?,
        (_, None) => {}
    }
    version::generate(Path::new(&root))?;
    if let Some(host) = host {
        sdk::generate(&root, host)?;
    }
    match target {
        GenerateTarget::Sdk { .. } => Ok(()),
        GenerateTarget::Webapp
        | GenerateTarget::Website
        | GenerateTarget::Gallery
        | GenerateTarget::Contributor => design::web::generate_assets(&root),
        GenerateTarget::All => {
            design::generate_all(&root)?;
            design::web::generate_docs(&root)?;
            generate_ios_project(&root)
        }
        GenerateTarget::Ios => {
            design::generate_ios(&root)?;
            generate_ios_project(&root)
        }
        GenerateTarget::Docs => unreachable!("handled before version generation"),
    }
}

fn generate_ios_project(root: &str) -> Result<()> {
    let ios_dir = format!("{root}/src/eigin_ios");
    // XcodeGen scans source directories, so all app inputs must exist first.
    localize::generate_all(root)?;
    prompts::generate_all(root)?;
    knowledge::generate_all(root)?;

    // Stale registries in Design/Generated cause duplicate filenames in the widget.
    codegen::remove_stale_duplicates(
        &format!("{ios_dir}/Sources/Core/Content/Generated"),
        &format!("{ios_dir}/Sources/Core/Design/Generated"),
    )?;

    run_cmd(
        Command::new("xcodegen")
            .arg("generate")
            .env("BUNDLE_ID", config::load(root)?.app.identity.bundle_id)
            .current_dir(&ios_dir),
        "xcodegen generate",
    )?;

    // Build server configuration is only needed for IDE integration.
    if !is_installed("xcodebuild") || !is_installed("xcode-build-server") {
        println!("Skipping the build server config: needs Xcode and xcode-build-server.");
        return Ok(());
    }

    run_cmd(
        Command::new("xcode-build-server")
            .args([
                "config",
                "-project",
                "Eigin-iOS.xcodeproj",
                "-scheme",
                "Eigin",
            ])
            .current_dir(&ios_dir),
        "xcode-build-server config",
    )
}

fn is_installed(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn run_cmd(cmd: &mut Command, label: &str) -> Result<()> {
    let status = cmd.status().with_context(|| format!("running {label}"))?;
    ensure!(status.success(), "{label} failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: GenerateArgs,
    }

    #[test]
    fn generation_targets_are_explicit() {
        for args in [
            "generate",
            "generate all",
            "generate ios",
            "generate webapp",
            "generate website",
            "generate gallery",
            "generate contributor",
            "generate docs",
            "generate sdk",
            "generate sdk apple",
            "generate sdk web",
            "generate sdk all",
            "generate sdk notices",
        ] {
            Cli::try_parse_from(args.split_whitespace()).unwrap();
        }
        let cli = Cli::try_parse_from(["generate", "sdk", "notices", "--check"]).unwrap();
        assert_eq!(
            cli.args.target,
            Some(GenerateTarget::Sdk {
                target: Some(SdkTarget::Notices { check: true }),
            })
        );
    }

    #[test]
    fn reject_obsolete_targets_and_misplaced_variants_before_generation() {
        for args in [
            "generate web",
            "generate relay",
            "generate --web",
            "generate ios apple",
            "generate website web",
            "generate sdk wasm",
            "generate sdk --check",
            "generate sdk web --check",
            "generate sdk notices extra",
        ] {
            assert!(
                Cli::try_parse_from(args.split_whitespace()).is_err(),
                "{args}"
            );
        }
    }
}
