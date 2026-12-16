use anyhow::{Result, bail};
use std::path::PathBuf;
use std::process::Command;

use super::{process, registry::Registry};

/// Run local iOS tests with disposable simulator and build ownership.
#[derive(clap::Args)]
pub struct Args {
    #[arg(value_parser = ["ios"])]
    target: String,
    #[arg(long, default_value = "staging", value_parser = ["staging", "production"])]
    env: String,
    #[arg(long, default_value = "")]
    selector: String,
    #[arg(long)]
    verbose: bool,
}

pub fn run(args: Args) -> Result<()> {
    let signals = process::Signals::install()?;
    let root = crate::config::repo_root()?;
    let registry = Registry::open(&root)?;
    registry.prune();
    let key = format!("test-{}", uuid::Uuid::new_v4());
    let lease = registry.lock(&key)?;
    let output = registry.root.join("logs/ios-tests").join(&key);
    std::fs::create_dir_all(&output)?;
    let caller_build = std::env::var_os("IOS_TEST_DERIVED_DATA").map(PathBuf::from);
    let derived = caller_build
        .clone()
        .unwrap_or_else(|| output.join("DerivedData"));
    let mut record =
        registry.prepare_test(&key, caller_build.is_none().then(|| derived.clone()))?;
    let result = (|| -> Result<i32> {
        record = registry.ensure(&key, &lease)?;
        let udid = record
            .udid
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Simulator creation returned no UUID"))?;
        let mut command = test_command(&args, &root, udid, &derived, &output)?;
        process::run(&mut command, &lease, &registry, &key, &mut record, &signals)
    })();
    // The in-memory group also protects cleanup when persisting its ownership failed.
    let cleanup = registry.delete(&key, &record, &lease);
    if let Err(error) = &cleanup {
        eprintln!("iOS cleanup deferred until the next run: {error:#}");
    }
    let code = result?;
    drop(lease);
    if code != 0 {
        std::process::exit(code);
    }
    cleanup?;
    Ok(())
}

fn test_command(
    args: &Args,
    root: &str,
    udid: &str,
    derived: &PathBuf,
    output: &PathBuf,
) -> Result<Command> {
    if std::env::var_os("IOS_TEST_DESTINATION").is_some() {
        bail!("Caller-owned destinations use just test ios directly");
    }
    let mut command = if args.verbose {
        Command::new("xcodebuild")
    } else {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args(["exec", "--log"])
            .arg(output.join("test.log"))
            .args(["--label", "Running iOS tests", "--", "xcodebuild"]);
        command
    };
    command
        .args([
            "-project",
            &format!("{root}/src/eigin_ios/Eigin-iOS.xcodeproj"),
            "-scheme",
            if args.env == "staging" {
                "EiginDev"
            } else {
                "Eigin"
            },
            "-destination",
            &format!("platform=iOS Simulator,id={udid}"),
            "-onlyUsePackageVersionsFromResolvedFile",
            "-skipMacroValidation",
            "-skip-testing:EiginTests/ProviderIntegrationTests",
        ])
        .args(["-parallel-testing-enabled", "NO"])
        .args(["-maximum-concurrent-test-simulator-destinations", "1"])
        .arg("-derivedDataPath")
        .arg(derived)
        .arg("-resultBundlePath")
        .arg(
            std::env::var_os("IOS_TEST_RESULT_BUNDLE")
                .map(PathBuf::from)
                .unwrap_or_else(|| output.join("tests.xcresult")),
        );
    if std::env::var_os("IOS_TEST_DERIVED_DATA").is_none() {
        command
            .arg(format!(
                "SYMROOT={}",
                derived.join("Build/Products").display()
            ))
            .arg(format!(
                "OBJROOT={}",
                derived.join("Build/Intermediates.noindex").display()
            ));
    }
    if let Some(packages) = std::env::var_os("IOS_TEST_PACKAGES") {
        command.arg("-clonedSourcePackagesDirPath").arg(packages);
    }
    if std::env::var("IOS_TEST_AD_HOC_SIGNING").as_deref() == Ok("true") {
        command.args([
            "CODE_SIGNING_ALLOWED=YES",
            "CODE_SIGNING_REQUIRED=YES",
            "CODE_SIGN_IDENTITY=-",
            "CODE_SIGN_STYLE=Manual",
            "DEVELOPMENT_TEAM=",
        ]);
    }
    if !args.selector.is_empty() {
        command.arg(format!("-only-testing:{}", args.selector));
    }
    command.arg("test");
    println!("iOS test results: {}", output.display());
    Ok(command)
}
