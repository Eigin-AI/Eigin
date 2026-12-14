//! Start local targets, read their logs and stop detached servers.

use anyhow::{Result, bail, ensure};
use clap::{Parser, ValueEnum};

mod contributor_database;
mod device;
mod ios;
mod logs;
mod relay;
mod web;

use crate::config::model::Env;
use logs::Since;
use web::WebTarget;

/// Start a local target. Only the CLI runs in the foreground.
#[derive(clap::Args)]
pub struct RunArgs {
    /// ios | relay | cli | website | gallery | contributor | webapp | docs
    target: String,
    /// Target arguments, forwarded unchanged to the foreground CLI.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
}

/// Just passes the target arguments after `--` to preserve CLI flags.
#[derive(Parser)]
#[command(no_binary_name = true, disable_help_flag = true)]
struct RunOptions {
    #[arg(long, value_enum, default_value = "staging")]
    env: Env,
    selectors: Vec<String>,
}

/// Stop a detached target.
#[derive(clap::Args)]
pub struct StopArgs {
    /// relay | website | gallery | contributor | webapp | docs
    target: String,
}

/// Show a target's logs.
#[derive(clap::Args)]
pub struct LogsArgs {
    /// ios | relay | website | gallery | contributor | webapp | docs
    target: String,
    /// Optional iOS mode (simulator | device), device name and log window.
    args: Vec<String>,
    /// iOS environment (defaults to staging).
    #[arg(long, value_enum)]
    env: Option<Env>,
    /// How far back to read: 30s, 10m, 2h, 7d, or a date like 2026-09-02.
    #[arg(long)]
    since: Option<String>,
    /// Keep streaming, except on physical iOS devices.
    #[arg(short, long)]
    follow: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum IosMode<'a> {
    Simulator,
    Device(Option<&'a str>),
}

fn ios_mode<'a>(selectors: &[&'a str]) -> Result<IosMode<'a>> {
    match selectors {
        ["simulator"] => Ok(IosMode::Simulator),
        ["device"] => Ok(IosMode::Device(None)),
        ["device", name]
            if !name.is_empty()
                && !name.starts_with('-')
                && !matches!(*name, "production" | "staging") =>
        {
            Ok(IosMode::Device(Some(name)))
        }
        _ => bail!(
            "Expected ios simulator | ios device [name], with optional --env staging|production"
        ),
    }
}

fn web_target(command: &str, target: &str, others: &str) -> Result<WebTarget> {
    WebTarget::from_str(target, false).map_err(|_| {
        anyhow::anyhow!("Unknown {command} target: {target} (use {others} | website | gallery | contributor | webapp | docs)")
    })
}

/// Start the requested app or server after validating its selectors.
pub fn run(args: RunArgs) -> Result<()> {
    match args.target.as_str() {
        "relay" => {
            let options = RunOptions::try_parse_from(args.args)?;
            ensure!(
                options.selectors.is_empty(),
                "Use: just run relay [--env staging|production]"
            );
            relay::start(options.env, &crate::config::repo_root()?)
        }
        "ios" => {
            let options = RunOptions::try_parse_from(args.args)?;
            let selectors: Vec<_> = options.selectors.iter().map(String::as_str).collect();
            let mode = ios_mode(&selectors)?;
            let root = crate::config::repo_root()?;
            crate::generate::check(&root, crate::generate::Prerequisites::Ios)?;
            match mode {
                IosMode::Simulator => ios::run_simulator(options.env, &root),
                IosMode::Device(name) => ios::run_device(name, options.env, &root),
            }
        }
        "cli" => {
            let status = std::process::Command::new("cargo")
                .args([
                    "+1.99.1",
                    "run",
                    "--locked",
                    "--manifest-path",
                    "src/eigin_cli/Cargo.toml",
                    "--",
                ])
                .args(&args.args)
                .current_dir(crate::config::repo_root()?)
                .status()?;
            ensure!(status.success(), "Eigin CLI exited with {status}");
            Ok(())
        }
        target => {
            let server = web_target("run", target, "ios | relay | cli")?;
            ensure!(args.args.is_empty(), "Use: just run {target}");
            web::start(&crate::config::repo_root()?, server)
        }
    }
}

/// Stop the tracked instance for this checkout.
pub fn stop(args: StopArgs) -> Result<()> {
    match args.target.as_str() {
        "relay" => relay::stop(&crate::config::repo_root()?),
        target => {
            let server = web_target("stop", target, "relay")?;
            web::stop(&crate::config::repo_root()?, server)
        }
    }
}

impl LogsArgs {
    fn selectors(&self) -> Result<(Option<IosMode<'_>>, Option<Since>)> {
        let mut since = self.since.as_deref().map(Since::parse).transpose()?;
        let mut selectors = Vec::new();
        for arg in &self.args {
            if Since::looks_like(arg) {
                ensure!(since.is_none(), "Repeated log window");
                since = Some(Since::parse(arg)?);
            } else {
                selectors.push(arg.as_str());
            }
        }
        if self.target == "ios" {
            let mode = if selectors.is_empty() {
                IosMode::Simulator
            } else {
                ios_mode(&selectors)?
            };
            return Ok((Some(mode), since));
        }
        ensure!(
            self.env.is_none() && selectors.is_empty(),
            "Use: just logs {} [--since 10m] [-f]",
            self.target
        );
        Ok((None, since))
    }
}

/// Read or follow logs for one target.
pub fn logs(args: LogsArgs) -> Result<()> {
    let server = match args.target.as_str() {
        "relay" | "ios" => None,
        target => Some(web_target("logs", target, "ios | relay")?),
    };
    let (mode, since) = args.selectors()?;
    let root = crate::config::repo_root()?;
    if let Some(mode) = mode {
        let env = args.env.unwrap_or(Env::Staging);
        let since = since.unwrap_or(Since::parse(Since::DEFAULT)?);
        return match mode {
            IosMode::Device(name) => ios::device_logs(name, env, &since, args.follow, &root),
            IosMode::Simulator => ios::simulator_logs(env, &since, args.follow, &root),
        };
    }
    match server {
        Some(target) => web::show_logs(since, args.follow, &root, target),
        None => relay::show_logs(since, args.follow, &root),
    }
}

#[cfg(test)]
mod tests;
