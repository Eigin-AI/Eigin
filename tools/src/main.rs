use anyhow::Result;
use clap::{Parser, Subcommand};

mod assets;
mod codegen;
mod config;
mod confirm;
mod contributor;
mod design;
mod dev;
mod exec;
mod generate;
mod grant;
mod hooks;
mod ios;
mod knowledge;
mod localize;
mod prompts;
mod quality;
mod sdk;
mod sdk_fixtures;
mod security;
mod version;
mod watermark;
mod website;

#[derive(Parser)]
#[command(name = "eigin-tools")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show, synchronize, or validate product and SDK versions.
    Version(version::Args),
    /// Run all code generation tasks for the project.
    Generate(generate::GenerateArgs),
    /// Check host prerequisites before starting a multi-step workflow.
    CheckPrerequisites { workflow: generate::Prerequisites },
    /// Generate shared SDK runtime notices, or check committed output.
    SdkNotices {
        #[arg(long)]
        check: bool,
    },
    /// Generate or check the embedded prompt catalog and binding probes.
    SdkPrompts {
        #[arg(long)]
        check: bool,
    },
    /// Build native and browser SDK runtimes.
    BuildSdk { runtime: Option<sdk::Runtime> },
    /// Check test-only SDK bindings for web or Apple.
    CheckSdkBindings(sdk_fixtures::Args),
    /// Manage and upload self-hosted model assets.
    Assets(assets::AssetsArgs),
    /// Format all code in the repo.
    Format(quality::Args),
    /// Generate and sign credit grant tokens.
    Grant(grant::GrantArgs),
    /// Read, resolve and render project configuration.
    Config(config::Args),
    /// Manage and run git hooks.
    Hooks(hooks::Args),
    /// Lint all code in the repo without modifying files.
    Lint(quality::Args),
    /// Localization codegen and validation.
    Localize(localize::Args),
    /// Start a target: the relay, or the iOS app on a simulator or a device.
    Run(dev::RunArgs),
    /// Stop a detached target.
    Stop(dev::StopArgs),
    /// Show a target's logs.
    Logs(dev::LogsArgs),
    /// Run local tests with owned development resources.
    Test(ios::TestArgs),
    /// Run a command, capturing output to a log file.
    Exec(exec::ExecArgs),
    /// Scan dependencies and the Relay image for known vulnerabilities.
    Security(security::SecurityArgs),
    /// Inspect Eigin's best-effort text watermark.
    Watermark(watermark::WatermarkArgs),
    /// Manage website branding assets, publishing and verification.
    Website(website::Args),
    /// Publish the production contributor portal.
    Contributor(contributor::Args),
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::SdkPrompts { check } => prompts::catalog::generate(&config::repo_root()?, check),
        Command::SdkNotices { check } => sdk::notices::generate(&config::repo_root()?, check),
        Command::Version(args) => version::run(args),
        Command::Generate(args) => generate::run(args),
        Command::CheckPrerequisites { workflow } => {
            generate::check(&config::repo_root()?, workflow)
        }
        Command::BuildSdk { runtime } => sdk::build(&config::repo_root()?, runtime),
        Command::CheckSdkBindings(args) => sdk_fixtures::run_check(args),
        Command::Assets(args) => assets::run(args),
        Command::Format(args) => quality::run(args, quality::Mode::Write),
        Command::Grant(args) => grant::run(args),
        Command::Config(args) => config::run(args),
        Command::Hooks(args) => hooks::run(args),
        Command::Lint(args) => quality::run(args, quality::Mode::Check),
        Command::Localize(args) => localize::run(args),
        Command::Run(args) => dev::run(args),
        Command::Stop(args) => dev::stop(args),
        Command::Logs(args) => dev::logs(args),
        Command::Test(args) => ios::test(args),
        Command::Exec(args) => exec::run(args),
        Command::Security(args) => security::run(args),
        Command::Watermark(args) => watermark::run(args),
        Command::Contributor(args) => contributor::run(args),
        Command::Website(args) => website::run(args),
    }
}
