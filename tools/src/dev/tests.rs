use super::*;

#[derive(Parser)]
enum Dev {
    Run(RunArgs),
    Logs(LogsArgs),
    Stop(StopArgs),
}

#[test]
fn run_keeps_cli_flags_and_quoted_values() {
    let Dev::Run(run) = Dev::parse_from([
        "tools",
        "run",
        "cli",
        "--",
        "--env",
        "two words",
        "--",
        "-f",
    ]) else {
        panic!()
    };
    assert_eq!(run.args, ["--env", "two words", "--", "-f"]);
}

#[test]
fn ios_run_uses_named_environments_and_preserves_device_names() {
    let Dev::Run(run) = Dev::parse_from([
        "tools",
        "run",
        "ios",
        "--",
        "device",
        "Daniel's iPhone (2)",
        "--env",
        "production",
    ]) else {
        panic!()
    };
    let options = RunOptions::try_parse_from(run.args).unwrap();
    assert_eq!(options.env, Env::Production);
    assert_eq!(options.selectors, ["device", "Daniel's iPhone (2)"]);
    assert_eq!(
        RunOptions::try_parse_from(["simulator"]).unwrap().env,
        Env::Staging
    );
    assert!(RunOptions::try_parse_from(["--env"]).is_err());
    assert!(RunOptions::try_parse_from(["--env", "preview"]).is_err());
    assert!(RunOptions::try_parse_from(["--env", "staging", "--env", "production"]).is_err());
    assert!(ios_mode(&["device", "production"]).is_err());
    assert!(ios_mode(&["simulator", "extra"]).is_err());
    assert!(ios_mode(&[]).is_err());
}

#[test]
fn logs_accept_flags_and_windows_after_device_names() {
    let Dev::Logs(logs) = Dev::parse_from([
        "tools",
        "logs",
        "ios",
        "device",
        "Phone 📱",
        "--env",
        "production",
        "2h",
    ]) else {
        panic!()
    };
    assert_eq!(logs.env, Some(Env::Production));
    assert_eq!(
        logs.selectors().unwrap(),
        (
            Some(IosMode::Device(Some("Phone 📱"))),
            Some(Since::parse("2h").unwrap())
        )
    );
    for flag in ["-f", "--follow"] {
        let Dev::Logs(logs) = Dev::parse_from(["tools", "logs", "docs", flag, "--since", "30s"])
        else {
            panic!()
        };
        assert!(logs.follow);
        assert_eq!(
            logs.selectors().unwrap(),
            (None, Some(Since::parse("30s").unwrap()))
        );
    }
}

#[test]
fn rejects_obsolete_commands_before_repo_discovery() {
    for args in [
        &["run", "web", "--", "site"][..],
        &["run", "relay", "--", "production"],
        &["run", "ios", "--", "device", "staging"],
        &["run", "docs", "--", "serve"],
        &["run", "gallery", "--", "--env", "production"],
        &["logs", "web", "app"],
        &["stop", "web"],
    ] {
        let result = match Dev::parse_from(["tools"].iter().chain(args)) {
            Dev::Run(command) => run(command),
            Dev::Logs(command) => logs(command),
            Dev::Stop(command) => stop(command),
        };
        assert!(result.is_err(), "{args:?}");
    }
}

#[test]
fn rejects_unsupported_selectors_and_repeated_windows() {
    for args in [
        &["relay", "device"][..],
        &["docs", "--env", "staging"],
        &["website", "1h", "--since", "30s"],
        &["ios", "device", "staging"],
        &["ios", "unknown"],
        &["gallery", "10m", "20m"],
    ] {
        let Dev::Logs(logs) = Dev::parse_from(["tools", "logs"].iter().chain(args)) else {
            panic!()
        };
        assert!(logs.selectors().is_err(), "{args:?}");
    }
    assert!(Dev::try_parse_from(["tools", "stop", "relay", "extra"]).is_err());
    for command in ["logs", "run", "stop"] {
        assert!(Dev::try_parse_from(["tools", command]).is_err());
        for target in ["website", "gallery", "webapp", "contributor", "docs"] {
            assert_eq!(
                web_target(command, target, "relay").unwrap().to_string(),
                target
            );
        }
        for target in ["web", "site", "app", "webiste"] {
            assert!(web_target(command, target, "relay").is_err());
        }
    }
}
