use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::process;

const PREFIX: &str = "Eigin-managed-";

#[derive(Serialize, Deserialize)]
pub struct Record {
    pub root: PathBuf,
    pub kind: String,
    pub name: String,
    pub udid: Option<String>,
    #[serde(default)]
    pub process_group: Option<i32>,
    #[serde(default)]
    pub derived_data: Option<PathBuf>,
    #[serde(default)]
    pub external_destination: bool,
}

impl Record {
    pub fn active(&self) -> bool {
        self.process_group.is_some_and(process::active)
    }
}

pub struct Registry {
    pub root: PathBuf,
    directory: PathBuf,
    simctl: PathBuf,
}

impl Registry {
    pub fn open(root: &str) -> Result<Self> {
        let home = std::env::var_os("HOME").context("HOME is not set")?;
        Self::new(
            Path::new(root),
            &PathBuf::from(home).join("Library/Application Support/Eigin/simulators"),
            PathBuf::from("xcrun"),
        )
    }

    pub(super) fn new(root: &Path, directory: &Path, simctl: PathBuf) -> Result<Self> {
        fs::create_dir_all(directory)?;
        Ok(Self {
            root: root.canonicalize()?,
            directory: directory.to_path_buf(),
            simctl,
        })
    }

    pub fn worktree_key(&self) -> String {
        format!(
            "dev-{}",
            &hex::encode(Sha256::digest(self.root.as_os_str().as_encoded_bytes()))[..24]
        )
    }

    pub fn lock(&self, key: &str) -> Result<File> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.directory.join(format!("{key}.lock")))?;
        file.try_lock()
            .with_context(|| format!("Simulator operation is active: {key}"))?;
        Ok(file)
    }

    pub fn read(&self, key: &str) -> Result<Option<Record>> {
        match fs::read(self.directory.join(format!("{key}.json"))) {
            Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, key: &str, record: &Record) -> Result<()> {
        let temporary = self.directory.join(format!("{key}.tmp"));
        fs::write(&temporary, serde_json::to_vec_pretty(record)?)?;
        fs::rename(temporary, self.directory.join(format!("{key}.json")))?;
        Ok(())
    }

    fn output(&self, args: &[&str], lease: Option<&File>) -> Result<String> {
        let mut command = Command::new(&self.simctl);
        command.arg("simctl").args(args);
        if let Some(lease) = lease {
            process::inherit(&mut command, lease);
        }
        let output = command.output().context("running simctl")?;
        if !output.status.success() {
            bail!(
                "simctl {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(String::from_utf8(output.stdout)?.trim().to_string())
    }

    fn devices(&self) -> Result<Vec<Value>> {
        let listing: Value =
            serde_json::from_str(&self.output(&["list", "devices", "--json"], None)?)?;
        Ok(listing["devices"]
            .as_object()
            .context("missing simulator listing")?
            .values()
            .flat_map(|group| group.as_array().into_iter().flatten().cloned())
            .collect())
    }

    pub fn device(&self, record: &Record) -> Result<Option<String>> {
        if !record.name.starts_with(PREFIX) {
            bail!("Invalid simulator ownership record");
        }
        let devices = self.devices()?;
        if let Some(udid) = &record.udid {
            if let Some(device) = devices.iter().find(|d| d["udid"].as_str() == Some(udid)) {
                if device["name"] != record.name {
                    bail!("Simulator ownership changed: {udid}");
                }
                return Ok(Some(udid.clone()));
            }
            return Ok(None);
        }
        let matches: Vec<_> = devices
            .iter()
            .filter(|d| d["name"] == record.name)
            .collect();
        if matches.len() > 1 {
            bail!("Ambiguous simulator ownership: {}", record.name);
        }
        Ok(matches
            .first()
            .and_then(|d| d["udid"].as_str())
            .map(str::to_owned))
    }

    pub fn prepare_test(&self, key: &str, derived_data: Option<PathBuf>) -> Result<Record> {
        let mut record = self.fresh("test");
        record.derived_data = derived_data;
        self.save(key, &record)?;
        Ok(record)
    }

    fn fresh(&self, kind: &str) -> Record {
        Record {
            root: self.root.clone(),
            kind: kind.into(),
            name: format!("{PREFIX}{}", uuid::Uuid::new_v4()),
            udid: None,
            process_group: None,
            derived_data: None,
            external_destination: false,
        }
    }

    pub fn ensure(&self, key: &str, lease: &File) -> Result<Record> {
        let mut record = self.read(key)?.unwrap_or_else(|| self.fresh("dev"));
        if record.active() {
            bail!("Simulator command is still running: {key}");
        }
        if let Some(udid) = self.device(&record)? {
            record.udid = Some(udid);
            self.save(key, &record)?;
            return Ok(record);
        }
        let listing: Value =
            serde_json::from_str(&self.output(&["list", "runtimes", "--json"], None)?)?;
        let runtime = listing["runtimes"]
            .as_array()
            .context("missing runtimes")?
            .iter()
            .filter(|r| {
                r["isAvailable"] == true
                    && r["identifier"]
                        .as_str()
                        .is_some_and(|id| id.contains(".iOS-"))
            })
            .max_by_key(|r| {
                r["version"]
                    .as_str()
                    .unwrap_or("")
                    .split('.')
                    .map(|n| n.parse::<u32>().unwrap_or(0))
                    .collect::<Vec<_>>()
            })
            .and_then(|r| r["identifier"].as_str())
            .context("Install an iOS simulator runtime in Xcode first")?;
        record.udid = None;
        self.save(key, &record)?;
        record.udid = Some(self.output(
            &[
                "create",
                &record.name,
                "com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro",
                runtime,
            ],
            Some(lease),
        )?);
        self.save(key, &record)?;
        Ok(record)
    }

    pub fn delete(&self, key: &str, record: &Record, lease: &File) -> Result<()> {
        if record.active() {
            bail!("Simulator command is still running: {key}");
        }
        if !record.external_destination {
            self.delete_devices(record, lease)?;
        }
        if let Some(derived) = &record.derived_data {
            self.delete_derived_data(key, record, derived)?;
        }
        fs::remove_file(self.directory.join(format!("{key}.json")))?;
        Ok(())
    }

    fn delete_devices(&self, record: &Record, lease: &File) -> Result<()> {
        let device = self.device(record)?;
        let clone = regex::Regex::new(&format!(
            "^Clone [0-9]+ of {}$",
            regex::escape(&record.name)
        ))?;
        for item in self.devices()? {
            if clone.is_match(item["name"].as_str().unwrap_or("")) {
                self.output(
                    &[
                        "delete",
                        item["udid"].as_str().context("missing clone UUID")?,
                    ],
                    Some(lease),
                )?;
            }
        }
        if let Some(udid) = device {
            self.output(&["delete", &udid], Some(lease))?;
        }
        Ok(())
    }

    fn delete_derived_data(&self, key: &str, record: &Record, derived: &Path) -> Result<()> {
        let expected = record
            .root
            .join("logs/ios-tests")
            .join(key)
            .join("DerivedData");
        if record.kind != "test"
            || !key
                .strip_prefix("test-")
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
            || derived != expected
        {
            bail!("Invalid temporary build ownership");
        }
        if derived.exists() {
            if derived.canonicalize()? != expected {
                bail!("Temporary build path contains a symlink");
            }
            fs::remove_dir_all(derived)?;
        }
        Ok(())
    }

    pub fn prune(&self) {
        let result = (|| -> Result<()> {
            for entry in fs::read_dir(&self.directory)? {
                let path = entry?.path();
                if path.extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                self.prune_record(&path)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("Could not inspect stale iOS simulators: {error:#}");
        }
    }

    fn prune_record(&self, path: &Path) -> Result<()> {
        let key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("invalid record path")?;
        let Ok(lease) = self.lock(key) else {
            return Ok(());
        };
        let Some(record) = self.read(key)? else {
            return Ok(());
        };
        if !record.active() && (record.kind == "test" || !record.root.exists()) {
            match self.delete(key, &record, &lease) {
                Ok(()) => eprintln!("Removed unused iOS simulator resources: {key}"),
                Err(error) => eprintln!("Could not clean up {key}: {error:#}"),
            }
        }
        Ok(())
    }
}
