//! Detached Vite and mdBook servers.

use anyhow::{Context, Result, bail};
use std::fs;
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use super::{
    contributor_database,
    logs::{self, Since},
};

/// Independently runnable web surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum WebTarget {
    Gallery,
    #[value(name = "website")]
    Site,
    #[value(name = "webapp")]
    App,
    Contributor,
    Docs,
}

impl WebTarget {
    fn port(self) -> u16 {
        match self {
            Self::Gallery => 5173,
            Self::Site => 5174,
            Self::App => 5175,
            Self::Contributor => 5176,
            Self::Docs => 3000,
        }
    }
    fn local_url(self) -> String {
        format!("http://localhost:{}", self.port())
    }
    fn directory(self) -> &'static str {
        match self {
            Self::Gallery => "design/web",
            Self::Site => "src/eigin_website",
            Self::App => "src/eigin_web",
            Self::Contributor => "src/eigin_contributors",
            Self::Docs => "docs",
        }
    }
    fn workspace(self) -> &'static str {
        match self {
            Self::Gallery => "@eigin/ui",
            Self::Site => "@eigin/website",
            Self::App => "@eigin/app",
            Self::Contributor => "@eigin/contributors",
            Self::Docs => unreachable!("mdBook has no npm workspace"),
        }
    }
    fn identity(self) -> &'static str {
        match self {
            Self::Gallery => "web",
            Self::Site => "website",
            Self::App => "app",
            Self::Contributor => "contributors",
            Self::Docs => "docs",
        }
    }
}

impl std::fmt::Display for WebTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use clap::ValueEnum;
        f.write_str(self.to_possible_value().unwrap().get_name())
    }
}

const READY_TIMEOUT: Duration = Duration::from_secs(60);

fn log_file(root: &str, target: WebTarget) -> PathBuf {
    PathBuf::from(root).join(format!("logs/{}.log", target.identity()))
}

fn pid_file(root: &str, target: WebTarget) -> PathBuf {
    PathBuf::from(root).join(format!("logs/{}.pid", target.identity()))
}

fn web_dir(root: &str, target: WebTarget) -> PathBuf {
    PathBuf::from(root).join(target.directory())
}

/// Start a web dev server, replacing the tracked instance for this surface.
pub fn start(root: &str, target: WebTarget) -> Result<()> {
    if !web_dir(root, target).exists() {
        bail!(
            "no {} — the web surface is not checked out",
            target.directory()
        );
    }
    fs::create_dir_all(PathBuf::from(root).join("logs")).context("creating the logs directory")?;
    if target == WebTarget::Docs {
        let _lock = docs_lock(root)?;
        crate::design::web::generate_docs(root)?;
        return serve_docs(root, Command::new("mdbook"), target.port());
    }
    let contributor_config = (target == WebTarget::Contributor)
        .then(|| crate::config::resolve::resolve(root))
        .transpose()?;
    let contributor_env = contributor_config
        .as_ref()
        .map(crate::config::render::contributors::environment)
        .unwrap_or_default();
    if !PathBuf::from(root).join("node_modules/.bin/vite").is_file() {
        bail!("Missing Vite. Run `npm ci` at the repository root.");
    }

    if target == WebTarget::App {
        crate::sdk::preflight(root, crate::sdk::SdkTarget::Web)?;
    }
    crate::design::web::generate_assets(root)?;
    if target == WebTarget::App {
        crate::sdk::generate(root, crate::sdk::SdkTarget::Web)?;
    }

    let database_url = if target == WebTarget::Contributor {
        let url = contributor_database::start(root)?;
        let status = Command::new("npm")
            .current_dir(root)
            .args(["run", "db:migrate", "--workspace", target.workspace()])
            .env("DATABASE_URL", &url)
            .status()
            .context("running contributor database migrations")?;
        if !status.success() {
            bail!("contributor database migration failed");
        }
        Some(url)
    } else {
        None
    };

    stop_running(root, target, target.port())?;
    reclaim_port(target.port(), root, target)?;

    let mut command = Command::new("npm");
    command
        .envs(contributor_env)
        .args([
            "run",
            "dev",
            "--workspace",
            target.workspace(),
            "--",
            "--port",
            &target.port().to_string(),
            "--strictPort",
        ])
        .current_dir(root);
    if let Some(url) = database_url {
        command
            .env("ORIGIN", target.local_url())
            .env("DATABASE_URL", url);
    }
    launch(command, root, target, target.port())
}

fn serve_docs(root: &str, mut command: Command, port: u16) -> Result<()> {
    let target = WebTarget::Docs;
    stop_running(root, target, port)?;
    std::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))
        .with_context(|| format!("cannot serve docs on port {port}"))?;
    command.current_dir(web_dir(root, target)).args([
        "serve",
        "--hostname",
        "127.0.0.1",
        "--port",
        &port.to_string(),
    ]);
    launch(command, root, target, port)
}

fn docs_lock(root: &str) -> Result<fs::File> {
    let lock = fs::File::options()
        .create(true)
        .append(true)
        .open(PathBuf::from(root).join("logs/docs.lock"))?;
    lock.try_lock()
        .context("another docs start or stop is in progress")?;
    Ok(lock)
}

fn launch(mut command: Command, root: &str, target: WebTarget, port: u16) -> Result<()> {
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file(root, target))
        .context("opening the web log")?;
    command
        .stdout(log.try_clone()?)
        .stderr(log)
        .stdin(std::process::Stdio::null());
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().with_context(|| {
        if target == WebTarget::Docs {
            return "Install mdBook with `cargo install mdbook mdbook-mermaid`".to_string();
        }
        format!(
            "starting {target} with {}",
            command.get_program().to_string_lossy()
        )
    })?;
    let started = fs::write(pid_file(root, target), format!("{}\n", child.id()))
        .context("writing the pid file")
        .and_then(|_| wait_until_serving(&mut child, target, port));
    if started.is_ok() {
        println!("{target} running at {}", target.local_url());
        let _ = std::io::stdout().flush();
        return Ok(());
    }

    let _ = fs::remove_file(pid_file(root, target));
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stderr(std::process::Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
    let log = fs::read_to_string(log_file(root, target)).unwrap_or_default();
    eprintln!("{}", logs::tail(&log, 20));
    started.with_context(|| format!("{target} did not come up on port {port}"))
}

/// Stop the tracked web surface, if it is still running.
pub fn stop(root: &str, target: WebTarget) -> Result<()> {
    let _lock = if target == WebTarget::Docs && PathBuf::from(root).join("logs").exists() {
        Some(docs_lock(root)?)
    } else {
        None
    };
    stop_running(root, target, target.port())?;
    println!("{target} stopped.");
    Ok(())
}

pub fn show_logs(since: Option<Since>, follow: bool, root: &str, target: WebTarget) -> Result<()> {
    let path = log_file(root, target);
    if follow {
        let status = Command::new("tail")
            .args(["-n", "50", "-f"])
            .arg(&path)
            .status()
            .context("running tail")?;
        if !status.success() {
            bail!("no {target} log yet — run `just run {target}`");
        }
        return Ok(());
    }

    let text = logs::read(&path, &format!("run `just run {target}`"))?;
    match since {
        Some(since) => print!(
            "{}",
            logs::filter_since(&text, &since.cutoff(logs::now_unix()))
        ),
        None => println!("{}", logs::tail(&text, 50)),
    }
    Ok(())
}

/// Reclaim this checkout's matching Vite process; refuse unrelated listeners.
fn reclaim_port(port: u16, root: &str, target: WebTarget) -> Result<()> {
    for pid in listeners(port) {
        let command = process_command(pid);
        if !is_server(&command, root, target) {
            bail!("port {port} is held by pid {pid} ({command}) — stop it and try again");
        }
        println!("→ Reclaiming port {port} from a stale web server (pid {pid})…");
        if kill(pid, "TERM") {
            wait_for_exit(pid)?;
        }
    }
    Ok(())
}

/// Match both the checkout and target port before reclaiming a listener.
fn is_server(command: &str, root: &str, target: WebTarget) -> bool {
    let executables = [
        format!("{root}/node_modules/.bin/vite"),
        format!("{root}/{}/node_modules/.bin/vite", target.directory()),
    ];
    executables
        .iter()
        .any(|path| command.contains(&format!(" {path} ")))
        && command.ends_with(&format!("--port {} --strictPort", target.port()))
}

fn listeners(port: u16) -> Vec<u32> {
    let Ok(output) = Command::new("lsof")
        .args(["-ti", &format!("tcp:{port}"), "-sTCP:LISTEN"])
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

fn process_command(pid: u32) -> String {
    Command::new("ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|command| !command.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn stop_running(root: &str, target: WebTarget, port: u16) -> Result<()> {
    if let Some(pid) = read_pid(root, target) {
        let command = process_command(pid);
        if command != "unknown" {
            let (directory, matches_command) = if target == WebTarget::Docs {
                (web_dir(root, target), is_mdbook(&command, port))
            } else {
                (
                    PathBuf::from(root),
                    command.starts_with("npm run dev ")
                        && command.contains(&format!("--port {} --strictPort", target.port())),
                )
            };
            if !matches_command || !owns_directory(pid, &directory)? {
                bail!("pid {pid} no longer belongs to this web target — refusing to stop it");
            }
            // The detached process owns the whole server process group.
            let status = Command::new("kill")
                .args(["-TERM", "--", &format!("-{pid}")])
                .status()?;
            if !status.success() {
                bail!("could not stop web process group {pid}");
            }
            wait_for_exit(pid)?;
        }
    }
    let _ = fs::remove_file(pid_file(root, target));
    Ok(())
}

fn owns_directory(pid: u32, directory: &std::path::Path) -> Result<bool> {
    let directory = directory.canonicalize()?;
    if let Ok(cwd) = fs::read_link(format!("/proc/{pid}/cwd")) {
        return Ok(cwd == directory);
    }
    let cwd = Command::new("lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
        .output()
        .context("checking web process directory")?;
    Ok(String::from_utf8_lossy(&cwd.stdout)
        .lines()
        .any(|line| line == format!("n{}", directory.display())))
}

fn is_mdbook(command: &str, port: u16) -> bool {
    command
        .strip_suffix(&format!(" serve --hostname 127.0.0.1 --port {port}"))
        .is_some_and(|program| program == "mdbook" || program.ends_with("/mdbook"))
}

fn read_pid(root: &str, target: WebTarget) -> Option<u32> {
    fs::read_to_string(pid_file(root, target))
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn kill(pid: u32, signal: &str) -> bool {
    Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(pid.to_string())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn wait_for_exit(pid: u32) -> Result<()> {
    for _ in 0..40 {
        let state = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()?;
        let state = String::from_utf8_lossy(&state.stdout);
        if state.trim().is_empty() || state.trim().starts_with('Z') {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    bail!("server process {pid} did not stop");
}

/// A server that never accepts a connection is a failed start: a taken port
/// or a missing npm both end up here. Vite binds whichever loopback stack it
/// likes (often ::1), so probe both.
fn wait_until_serving(child: &mut std::process::Child, target: WebTarget, port: u16) -> Result<()> {
    let addrs = [
        SocketAddr::from(([127, 0, 0, 1], port)),
        SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port)),
    ];
    let addrs = if target == WebTarget::Docs {
        &addrs[..1]
    } else {
        &addrs[..]
    };
    let deadline = std::time::Instant::now() + READY_TIMEOUT;
    while std::time::Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            bail!("server exited with {status}");
        }
        if addrs
            .iter()
            .any(|addr| TcpStream::connect_timeout(addr, Duration::from_millis(200)).is_ok())
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("timed out waiting for server");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn docs_restart_stop_and_failed_start_clean_up() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir()?;
        let root = temp.path().to_str().unwrap();
        let docs = WebTarget::Docs;
        fs::create_dir(temp.path().join("logs"))?;
        fs::create_dir(web_dir(root, docs))?;
        let mdbook = temp.path().join("mdbook");
        fs::write(
            &mdbook,
            r#"#!/usr/bin/env python3
import socket, sys
assert sys.argv[1:5] == ['serve', '--hostname', '127.0.0.1', '--port']
with socket.socket() as server:
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(('127.0.0.1', int(sys.argv[5])))
    server.listen()
    print('serving docs', flush=True)
    server.settimeout(15)
    while True:
        client, _ = server.accept()
        client.close()
"#,
        )?;
        fs::set_permissions(&mdbook, fs::Permissions::from_mode(0o755))?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        serve_docs(root, Command::new(&mdbook), port)?;
        let first = read_pid(root, docs).unwrap();
        serve_docs(root, Command::new(&mdbook), port)?;
        assert_ne!(read_pid(root, docs), Some(first));
        stop_running(root, docs, port)?;
        assert!(!pid_file(root, docs).exists());
        assert_eq!(
            fs::read_to_string(log_file(root, docs))?
                .matches("serving docs")
                .count(),
            2
        );
        assert!(serve_docs(root, Command::new("false"), port).is_err());
        assert!(!pid_file(root, docs).exists());
        Ok(())
    }

    #[test]
    fn docs_process_must_match_the_program_and_port() {
        let command = "/bin/mdbook serve --hostname 127.0.0.1 --port 3000";
        assert!(is_mdbook(command, 3000));
        assert!(!is_mdbook(command, 3001));
        assert!(!is_mdbook(&command.replace("mdbook", "other-mdbook"), 3000));
    }

    #[test]
    fn reclaims_workspace_vite_only_for_its_checkout_and_target() {
        for (target, sibling) in [
            (WebTarget::Site, WebTarget::Gallery),
            (WebTarget::Gallery, WebTarget::Site),
            (WebTarget::App, WebTarget::Site),
            (WebTarget::Contributor, WebTarget::Site),
        ] {
            let command = format!(
                "node /repo/{}/node_modules/.bin/vite --port {} --strictPort",
                target.directory(),
                target.port()
            );
            assert!(is_server(&command, "/repo", target));
            assert!(!is_server(&command, "/other", target));
            assert!(!is_server(&command, "/repo", sibling));
            let wrong_workspace = format!(
                "node /repo/{}/node_modules/.bin/vite --port {} --strictPort",
                sibling.directory(),
                target.port()
            );
            assert!(!is_server(&wrong_workspace, "/repo", target));
            let prefixed_checkout = command.replace("/repo/", "/other/repo/");
            assert!(!is_server(&prefixed_checkout, "/repo", target));
            let wrong_executable = command.replace("/.bin/vite ", "/.bin/vite-unrelated ");
            assert!(!is_server(&wrong_executable, "/repo", target));
        }
    }

    #[test]
    fn only_reclaims_our_target() {
        let command = "node /repo/node_modules/.bin/vite --port 5174 --strictPort";
        assert!(is_server(command, "/repo", WebTarget::Site));
        assert!(!is_server(command, "/repo", WebTarget::Gallery));
        assert!(!is_server(command, "/other", WebTarget::Site));
        assert!(!is_server(
            "python -m http.server 5174",
            "/repo",
            WebTarget::Site
        ));
    }
}
