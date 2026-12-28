//! Exercise the public recipes in an isolated checkout with fake process boundaries.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Output},
};
use tempfile::TempDir;

const FAKE: &str = r#"#!/bin/sh
set -eu
name=${0##*/}
if [ "$name" = cargo ] && [ "${1:-}" = run ]; then
    name=tools
    while [ "$1" != -- ]; do
        if [ "$1" = tools/clean/Cargo.toml ]; then name=clean; fi
        if [ "$1" = --target-dir ] && [ -d "$2" ] && [ ! -e tools/target ]; then isolated=yes; fi
        shift
    done
    shift
    if [ "$name" = clean ]; then test "${isolated:-no}" = yes; fi
    case "${1:-}" in
        run|stop|logs)
            if [ "$VALIDATE_DEV" = yes ]; then exec "$TOOLS" "$@"; fi ;;
    esac
fi
{
    printf '%s' "$name"
    for arg do printf '\t%s' "$arg"; done
    printf '\n'
} >> "$TRACE"
if [ "$name" = "$FAIL" ] || [ "$name" = git ]; then exit 23; fi
"#;

fn invoke(args: &[&str], fail: &str, validate_dev: bool) -> (Output, String) {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::write(root.join("justfile"), include_str!("../../justfile")).unwrap();
    for path in [
        "node_modules/.bin",
        "design/web",
        "docs",
        "infra/scaleway/bootstrap",
        "src/eigin_ios",
        "src/eigin_relay",
    ] {
        fs::create_dir_all(root.join(path)).unwrap();
    }
    for tool in ["vite", "playwright"] {
        let path = root.join("node_modules/.bin").join(tool);
        fs::write(&path, FAKE).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    for name in [
        "cargo",
        "npm",
        "node",
        "mdbook",
        "mdbook-mermaid",
        "docker",
        "terraform",
        "git",
        "xcodebuild",
        "bundle",
        "swift",
        "python3",
        "npx",
    ] {
        let path = bin.join(name);
        fs::write(&path, FAKE).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let trace = root.join("trace");
    let output = Command::new("just")
        .current_dir(root)
        .args(args)
        .env_clear()
        .env("HOME", root)
        .env(
            "PATH",
            format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
        )
        .env("TRACE", &trace)
        .env("FAIL", fail)
        .env("TOOLS", env!("CARGO_BIN_EXE_eigin-tools"))
        .env("VALIDATE_DEV", if validate_dev { "yes" } else { "no" })
        .output()
        .expect("just must be installed for dispatch tests");
    (output, fs::read_to_string(trace).unwrap_or_default())
}

fn successful(args: &[&str]) -> String {
    let (output, trace) = invoke(args, "", false);
    assert!(output.status.success(), "{args:?}: {output:?}\n{trace}");
    trace
}

#[test]
fn only_explicit_ios_generation_can_resolve_new_package_versions() {
    let (output, trace) = invoke(&["generate", "ios"], "xcodebuild", false);
    assert!(!output.status.success());
    assert!(
        trace.contains("xcodebuild\t-resolvePackageDependencies"),
        "{trace}"
    );
    for args in [["build", "ios"], ["test", "ios"]] {
        let trace = successful(&args);
        assert!(trace.contains("tools\tgenerate\tios"), "{trace}");
        assert!(!trace.contains("-resolvePackageDependencies"), "{trace}");
    }
}

#[test]
fn website_build_generates_only_website_inputs_then_builds_its_workspace() {
    assert_eq!(
        successful(&["build", "website"]),
        "tools\tgenerate\twebsite\nnpm\trun\tbuild\t--workspace\t@eigin/website\n"
    );
    for fail in ["tools", "npm"] {
        let (output, trace) = invoke(&["build", "website"], fail, false);
        assert!(!output.status.success(), "{fail}: {output:?}");
        assert!(trace.lines().last().unwrap().starts_with(fail), "{trace}");
    }
}

#[test]
fn website_browser_tests_are_opt_in() {
    for (args, script) in [
        (vec!["test", "website"], "test"),
        (vec!["test", "website", "e2e"], "test:e2e"),
    ] {
        let build = if script == "test:e2e" {
            "npm\trun\tbuild\t--workspace\t@eigin/website\n"
        } else {
            ""
        };
        assert_eq!(
            successful(&args),
            format!(
                "tools\tgenerate\twebsite\n{build}npm\trun\t{script}\t--workspace\t@eigin/website\n"
            )
        );
    }
}

#[test]
fn docs_build_generates_prerequisites_before_mdbook() {
    assert_eq!(
        successful(&["build", "docs"]),
        "tools\tgenerate\tdocs\nmdbook\tbuild\n"
    );
}

#[test]
fn generation_scopes_products_and_preserves_notice_check_mode() {
    for product in ["website", "webapp", "gallery", "contributor", "docs"] {
        assert_eq!(
            successful(&["generate", product]),
            format!("tools\tgenerate\t{product}\n")
        );
    }
    assert_eq!(
        successful(&["generate", "sdk", "notices", "--check"]),
        "tools\tgenerate\tsdk\tnotices\t--check\n"
    );
}

#[test]
fn default_generation_excludes_capture_rendering_and_publishing() {
    for args in [vec!["generate"], vec!["generate", "all"]] {
        let trace = successful(&args);
        assert_eq!(
            trace,
            "tools\tcheck-prerequisites\tall\ntools\tconfig\texport\tios\ntools\tgenerate\tall\n"
        );
    }
}

#[test]
fn showcase_forwards_selected_ids_and_png_flag() {
    let trace = successful(&[
        "generate", "gallery", "showcase", "first", "second", "--png",
    ]);
    assert!(
        trace.ends_with(
            "node\t--experimental-strip-types\tscripts/showcase/cli.mjs\tfirst\tsecond\t--png\n"
        ),
        "{trace}"
    );
}

#[test]
fn ios_device_names_and_log_filters_keep_argument_boundaries() {
    let device = "Daniel's iPhone (2) $(echo unsafe)";
    for command in ["run", "logs"] {
        let mut args = vec![command, "ios", "device", device, "--env", "production"];
        if command == "logs" {
            args.extend(["--since", "30s", "--follow"]);
        }
        let trace = successful(&args);
        let argv: Vec<_> = trace.trim_end().split('\t').collect();
        assert_eq!(&argv[..3], &["tools", command, "ios"]);
        assert!(argv.windows(2).any(|w| w == ["device", device]), "{trace}");
        assert!(
            argv.windows(2).any(|w| w == ["--env", "production"]),
            "{trace}"
        );
        if command == "logs" {
            assert!(argv.windows(2).any(|w| w == ["--since", "30s"]), "{trace}");
            assert!(argv.contains(&"--follow"), "{trace}");
        }
    }
}

#[test]
fn cleanup_protects_worktree_boundaries() {
    let target = TempDir::new().unwrap();
    let status = Command::new("cargo")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "test",
            "--locked",
            "--manifest-path",
            "clean/Cargo.toml",
            "--target-dir",
        ])
        .arg(target.path())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn cleanup_forwards_target_and_preview_to_the_cleaner() {
    assert_eq!(successful(&["clean"]), "clean\n");
    assert_eq!(
        successful(&["clean", "weaver", "--dry-run"]),
        "clean\tweaver\t--dry-run\n"
    );
}

#[test]
fn invalid_targets_variants_and_obsolete_recipes_start_no_work() {
    for args in [
        vec!["eval", "screening", "--unknown"],
        vec!["test", "webiste"],
        vec!["test", "web"],
        vec!["test", "website", "postgres"],
        vec!["test", "sdk", "wasm"],
        vec!["test", "relay", "postgres", "extra"],
        vec!["build", "web", "site"],
        vec!["build", "website", "--env", "production"],
        vec!["build", "sdk", "apple"],
        vec!["build", "ios", "production"],
        vec!["generate", "ios", "screenshots", "--env", "production"],
        vec!["run", "web", "app"],
        vec!["run", "ios", "simulator", "production"],
        vec!["logs", "web", "gallery"],
        vec!["stop", "web"],
        vec!["docs", "serve"],
        vec!["sdk-notices", "--check"],
        vec!["showcase"],
        vec!["assets", "upload"],
    ] {
        let (output, trace) = invoke(&args, "", true);
        assert!(!output.status.success(), "{args:?}: {trace}");
        assert!(trace.is_empty(), "{args:?}: {trace}");
        if args == ["test", "webiste"] {
            let help = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(help.contains("website"), "{help}");
        }
    }
}

#[test]
fn explicit_targets_actions_and_signing_sources_are_required() {
    for command in [
        "run", "stop", "logs", "config", "version", "hooks", "model", "grant", "infra",
    ] {
        let (output, trace) = invoke(&[command], "", true);
        assert!(!output.status.success(), "{command}: {trace}");
        assert!(trace.is_empty(), "{command}: {trace}");
    }
    for args in [
        vec!["infra", "plan"],
        vec!["infra", "deploy", "production"],
        vec!["infra", "bootstrap", "--env", "staging"],
        vec!["grant", "sign"],
        vec!["grant", "sign-remote", "staging"],
        vec!["grant", "sign", "--local", "--env", "production"],
        vec!["grant", "sign", "--env", "preview"],
    ] {
        let (output, trace) = invoke(&args, "", true);
        assert!(!output.status.success(), "{args:?}");
        assert!(trace.is_empty(), "{args:?}: {trace}");
    }
}

#[test]
fn standard_suites_cover_each_workspace_once_and_exclude_integrations() {
    for verb in ["build", "test"] {
        let trace = successful(&[verb]);
        assert_eq!(trace, successful(&[verb, "all"]));
        assert_eq!(trace.matches("tools\tgenerate\tios\n").count(), 1);
        assert_eq!(trace.matches("tools\tgenerate\twebapp\n").count(), 1);
        assert_eq!(trace.matches("--workspaces").count(), 1);
        assert!(trace.contains("tools\tbuild-sdk\n"));
        assert!(trace.contains("src/eigin_cli/Cargo.toml"));
        assert!(!trace.contains("docker") && !trace.contains("test:e2e"));
        if verb == "test" {
            assert!(trace.contains("tools\ttest\tios\t--env\tstaging"));
            assert!(trace.contains("relay-test.log"));
            assert!(trace.contains("tools\tcheck-sdk-bindings\tapple"));
            assert!(trace.contains("test:content"));
            assert!(!trace.contains("@eigin/sdk"));
        } else {
            assert!(trace.contains("relay-build.log"));
            assert!(trace.contains("ios-build.log"));
            assert!(trace.ends_with("mdbook\tbuild\n"));
        }
    }
}

#[test]
fn runtime_variants_and_ios_selectors_survive_just_parsing() {
    for runtime in ["wasm", "native"] {
        assert_eq!(
            successful(&["build", "sdk", runtime]),
            format!("tools\tbuild-sdk\t{runtime}\n")
        );
    }
    let trace = successful(&[
        "test",
        "ios",
        "EiginTests/Example/test name",
        "--env",
        "production",
        "-v",
    ]);
    assert!(trace.ends_with("tools\ttest\tios\t--env\tproduction\t--selector\tEiginTests/Example/test name\t--verbose\n"), "{trace}");
}

#[test]
fn targeted_quality_commands_check_and_fix_only_the_selected_product() {
    use std::os::unix::fs::symlink;
    use std::path::Path;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::write(root.join("justfile"), include_str!("../../justfile")).unwrap();
    for (name, script) in [
        ("git", "#!/bin/sh\npwd\n"),
        (
            "cargo",
            "#!/bin/sh\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$TOOLS\" \"$@\"\n",
        ),
    ] {
        let path = root.join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |args: &[&str]| {
        Command::new("just")
            .current_dir(root)
            .args(args)
            .env("TOOLS", env!("CARGO_BIN_EXE_eigin-tools"))
            .env(
                "PATH",
                format!("{}:{}", root.display(), std::env::var("PATH").unwrap()),
            )
            .output()
            .unwrap()
    };
    let site = root.join("src/eigin_website/example.js");
    let app = root.join("src/eigin_web/example.js");
    let source = "const x=1";
    for file in [&site, &app] {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, source).unwrap();
    }
    for args in [
        vec!["format"],
        vec!["lint", "all"],
        vec!["format", "website"],
    ] {
        let result = run(&args);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("npm ci"));
    }
    symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../node_modules"),
        root.join("node_modules"),
    )
    .unwrap();
    for args in [
        vec!["lint", "web"],
        vec!["format", "website", "cli"],
        vec!["lint", "website"],
    ] {
        assert!(!run(&args).status.success());
    }
    assert_eq!(fs::read_to_string(&site).unwrap(), source);
    for verb in ["format", "lint"] {
        let result = run(&[verb, "website"]);
        assert!(result.status.success(), "{result:?}");
    }
    assert_eq!(fs::read_to_string(site).unwrap(), "const x = 1;\n");
    assert_eq!(fs::read_to_string(app).unwrap(), source);
}

#[test]
fn unknown_showcase_ids_fail_before_generation_or_browser_setup() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    for (file, contents) in [
        (
            "scripts/showcase/cli.mjs",
            include_str!("../../design/web/scripts/showcase/cli.mjs"),
        ),
        (
            "src/gallery/showcase/entries.ts",
            include_str!("../../design/web/src/gallery/showcase/entries.ts"),
        ),
    ] {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let result = Command::new("node")
        .current_dir(root)
        .args([
            "--experimental-strip-types",
            "scripts/showcase/cli.mjs",
            "hero",
            "typo",
        ])
        .output()
        .unwrap();
    assert!(!result.status.success());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(
        error.contains("Unknown shots: typo") && error.contains("hero"),
        "{error}"
    );
}

#[test]
fn host_failure_stops_before_config_or_suite_work() {
    for (args, workflow) in [
        (vec!["generate"], "all"),
        (vec!["generate", "ios"], "ios"),
        (vec!["generate", "ios", "screenshots"], "ios"),
        (vec!["build", "ios"], "ios"),
        (vec!["test", "ios"], "ios"),
        (vec!["test", "sdk"], "sdk"),
    ] {
        let (output, trace) = invoke(&args, "tools", false);
        assert!(!output.status.success());
        assert_eq!(
            trace,
            format!("tools\tcheck-prerequisites\t{workflow}\n"),
            "{args:?}"
        );
    }
}
