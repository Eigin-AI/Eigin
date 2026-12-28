//! Exercise the real cleanup binary from a disposable linked checkout.
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

struct Checkout {
    home: TempDir,
    root: PathBuf,
    other: PathBuf,
}

fn write(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![1u8; 1024 * 1024]).unwrap();
}

impl Checkout {
    fn new() -> Self {
        let home = TempDir::new().unwrap();
        let root = home.path().join("work tree");
        let other = home.path().join("other");
        let repo = Self { home, root, other };
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for name in [".gitignore", "src/eigin_weaver/.gitignore"] {
            let dest = repo.other.join(name);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(source.join(name), dest).unwrap();
        }
        repo.git(&["init", "-q"]);
        repo.git(&["add", "."]);
        repo.git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "fixture",
        ]);
        repo.git(&["worktree", "add", "-q", "--detach", "../work tree"]);
        write(&repo.other.join("tools/target/debug/binary"));
        write(&repo.root.join("tools/target/debug/binary"));
        repo
    }

    fn command(&self, name: &str) -> Command {
        let mut cmd = Command::new(name);
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.home.path())
            .env("GIT_CONFIG_NOSYSTEM", "1");
        cmd
    }

    fn git(&self, args: &[&str]) {
        assert!(
            self.command("git")
                .current_dir(&self.other)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }

    fn run(&self, args: &[&str], success: bool) -> String {
        let output = self
            .command(env!("CARGO_BIN_EXE_eigin-clean"))
            .current_dir(&self.root)
            .env("CARGO_TARGET_DIR", self.other.join("tools/target"))
            .env("GIT_DIR", self.other.join(".git"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        assert!(self.other.join("tools/target/debug/binary").is_file());
        String::from_utf8(output.stdout).unwrap()
    }

    fn reject(&self) {
        self.run(&[], false);
        assert!(self.root.join("tools/target/debug/binary").is_file());
    }
}

#[test]
fn preview_select_all_and_repeat() {
    let repo = Checkout::new();
    let binary = repo.root.join("src/eigin_weaver/target/debug/weaver");
    write(&binary);
    let report = repo.run(&["weaver", "--dry-run"], true);
    assert!(report.contains("src/eigin_weaver/target") && !report.contains("tools/target"));
    assert!(binary.is_file());
    repo.run(&["weaver"], true);
    assert!(!binary.exists());
    assert!(repo.root.join("tools/target/debug/binary").is_file());
    let keep = [
        ".env",
        "node_modules/lib/index.js",
        "src/eigin_ios/DerivedData/SourcePackages/source",
    ];
    let products = [
        "src/eigin_ios/DerivedData/Build/app",
        "src/eigin_web/dist/index.html",
        "docs/book/index.html",
    ];
    for name in keep.iter().chain(&products) {
        write(&repo.root.join(name));
    }
    repo.run(&[], true);
    assert!(!repo.root.join("tools/target").exists());
    assert!(keep.iter().all(|p| repo.root.join(p).exists()));
    assert!(products.iter().all(|p| !repo.root.join(p).exists()));
    assert!(repo.run(&[], true).contains("0.0 MiB"));
}

#[test]
fn unsafe_paths_stop_the_whole_plan() {
    let repo = Checkout::new();
    repo.run(&["../other"], false);
    let weaver = repo.root.join("src/eigin_weaver/target");
    symlink(repo.other.join("tools/target"), &weaver).unwrap();
    repo.reject();
    fs::remove_file(weaver).unwrap();
    symlink(repo.other.join("tools"), repo.root.join("src/eigin_cli")).unwrap();
    repo.reject();
}

#[test]
fn tracked_files_and_nested_repositories_are_protected() {
    let repo = Checkout::new();
    let marker = repo.root.join("src/eigin_weaver/target/debug/.git");
    write(&marker);
    repo.reject();
    fs::remove_file(marker).unwrap();
    let path = "src/eigin_weaver/target/debug/fixture";
    write(&repo.root.join(path));
    repo.git(&["-C", "../work tree", "add", "-f", path]);
    repo.reject();
    assert!(repo.root.join(path).exists());
}

#[test]
fn private_files_and_scripts_stop_cleanup() {
    let repo = Checkout::new();
    let target = repo.root.join("src/eigin_weaver/target");
    for name in [
        "debug/.env.local",
        "debug/.cargo/config.toml",
        "debug/review.py",
        "debug/signing.p12",
        "debug/signing.Key",
        "debug/.ßh/id",
        "debug/review.sh",
        "review.py",
    ] {
        write(&target.join(name));
        repo.reject();
        assert!(target.join(name).exists());
        fs::remove_dir_all(&target).unwrap();
    }
}

#[test]
fn nested_checkout_above_the_output_is_protected() {
    let repo = Checkout::new();
    repo.git(&["init", "-q", "../work tree/src/eigin_cli"]);
    let file = repo.root.join("src/eigin_cli/target/debug/binary");
    write(&file);
    repo.reject();
    assert!(file.exists());
}

#[test]
fn nested_links_are_unlinked_without_following_them() {
    let repo = Checkout::new();
    symlink(
        repo.other.join("tools/target"),
        repo.root.join("tools/target/external"),
    )
    .unwrap();
    repo.run(&["tools"], true);
    assert!(!repo.root.join("tools/target").exists());
}
