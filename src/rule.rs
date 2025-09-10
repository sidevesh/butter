mod name;
mod object;
pub use object::GRule;
use zbus::zvariant;

use std::{cmp, fs, io::{Result, ErrorKind, Read}, os::unix::prelude::OsStrExt, os::unix::fs::PermissionsExt, path::PathBuf, process::{Command, exit}};

use chrono::{DateTime, Datelike, NaiveDateTime, Timelike, Utc};
use log;
use serde::{Deserialize, Serialize};

use crate::{config, daemon::btrfs::create_butter_snapshot, subvolume::{SnapshotMetadata, HookExecutionInfo}};

use self::name::RandomName;

#[derive(Debug, Default, Clone, Serialize, Deserialize, zvariant::Type)]
pub struct Rule {
    pub path: PathBuf,
    pub is_enabled: bool,
    pub keep_hourly: u32,
    pub keep_daily: u32,
    pub keep_weekly: u32,
    pub keep_monthly: u32,
    pub keep_yearly: u32,
    pub subvolumes: Vec<RuleSubvolume>,
    pub snapshot_on_battery: bool,
    pub prune_on_battery: bool,
    pub smb_server: String,
    pub smb_share: String,
    pub smb_location: String,
    pub smb_username: String,
    pub smb_password: String,
    pub pre_snapshot: String,
    pub post_snapshot: String,
    pub pre_prune: String,
    pub post_prune: String,
}

#[derive(Serialize, Deserialize)]
pub struct RuleJson {
    #[serde(skip_serializing, skip_deserializing)]
    pub path: PathBuf,
    pub is_enabled: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub keep_hourly: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub keep_daily: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub keep_weekly: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub keep_monthly: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub keep_yearly: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subvolumes: Vec<RuleSubvolume>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub snapshot_on_battery: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub prune_on_battery: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub smb_server: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub smb_share: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub smb_location: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub smb_username: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub smb_password: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub pre_snapshot: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub post_snapshot: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub pre_prune: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub post_prune: String,
}

impl From<Rule> for RuleJson {
    fn from(e: Rule) -> Self {
        Self {
            path: e.path,
            is_enabled: e.is_enabled,
            keep_hourly: e.keep_hourly,
            keep_daily: e.keep_daily,
            keep_weekly: e.keep_weekly,
            keep_monthly: e.keep_monthly,
            keep_yearly: e.keep_yearly,
            subvolumes: e.subvolumes,
            snapshot_on_battery: e.snapshot_on_battery,
            prune_on_battery: e.prune_on_battery,
            smb_server: e.smb_server,
            smb_share: e.smb_share,
            smb_location: e.smb_location,
            smb_username: e.smb_username,
            smb_password: e.smb_password,
            pre_snapshot: e.pre_snapshot,
            post_snapshot: e.post_snapshot,
            pre_prune: e.pre_prune,
            post_prune: e.post_prune,
        }
    }
}

impl From<RuleJson> for Rule {
    fn from(e: RuleJson) -> Self {
        Self {
            path: e.path,
            is_enabled: e.is_enabled,
            keep_hourly: e.keep_hourly,
            keep_daily: e.keep_daily,
            keep_weekly: e.keep_weekly,
            keep_monthly: e.keep_monthly,
            keep_yearly: e.keep_yearly,
            subvolumes: e.subvolumes,
            snapshot_on_battery: e.snapshot_on_battery,
            prune_on_battery: e.prune_on_battery,
            smb_server: e.smb_server,
            smb_share: e.smb_share,
            smb_location: e.smb_location,
            smb_username: e.smb_username,
            smb_password: e.smb_password,
            pre_snapshot: e.pre_snapshot,
            post_snapshot: e.post_snapshot,
            pre_prune: e.pre_prune,
            post_prune: e.post_prune,
        }
    }
}

fn is_default<T: Default + PartialEq>(t: &T) -> bool {
    t == &T::default()
}

fn is_power_available() -> bool {
    let mut found_mains_online = false;
    let mut found_battery_not_discharging = false;
    for entry in fs::read_dir("/sys/class/power_supply").unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            let type_path = path.join("type");
            let online_path = path.join("online");
            let status_path = path.join("status");
            if type_path.exists() {
                let mut type_file = fs::File::open(type_path).unwrap();
                let mut type_contents = String::new();
                type_file.read_to_string(&mut type_contents).unwrap();
                if type_contents.trim() == "Mains" {
                    let mut online_file = fs::File::open(online_path).unwrap();
                    let mut online_contents = String::new();
                    online_file.read_to_string(&mut online_contents).unwrap();
                    if online_contents.trim() == "1" {
                        found_mains_online = true;
                        break;
                    }
                } else if type_contents.trim() == "Battery" {
                    let mut status_file = fs::File::open(status_path).unwrap();
                    let mut status_contents = String::new();
                    status_file.read_to_string(&mut status_contents).unwrap();
                    if status_contents.trim() != "Discharging" {
                        found_battery_not_discharging = true;
                        break;
                    }
                }
            }
        }
    }

    return found_mains_online || found_battery_not_discharging
}

fn create_mount_point(mount_point: &str) -> std::result::Result<(), String> {
    if !std::path::Path::new(mount_point).exists() {
        match fs::create_dir_all(mount_point) {
            Ok(_) => Ok(()),
            Err(err) => Err(format!("Failed to create mount point {}: {}", mount_point, err)),
        }
    } else {
        Ok(())
    }
}

fn create_sparsefile(sparsefile: &str, mount_point: &str) -> std::result::Result<(), String> {
    // Get the size of the SMB share
    let smb_share_size = match Command::new("df")
        .args(&["-m", "--output=size", &mount_point])
        .output() {
            Ok(output) => String::from_utf8_lossy(&output.stdout).lines().last().unwrap_or("0").trim().to_string(),
            Err(err) => return Err(format!("Failed to get SMB share size: {}", err)),
        };

    // Create the sparsefile
    if let Err(err) = Command::new("dd")
        .args(&["if=/dev/zero", &format!("of={}", sparsefile), "bs=1M", "count=1", &format!("seek={}", smb_share_size)])
        .status() {
            return Err(format!("Failed to create sparsefile: {}", err));
        }

    // Create the Btrfs filesystem on the sparsefile
    if let Err(err) = Command::new("mkfs.btrfs").arg(sparsefile).status() {
        return Err(format!("Failed to create Btrfs filesystem on sparsefile: {}", err));
    }

    Ok(())
}

fn cleanup_external_backup_resources(smb_mount_point: &str, is_smb_mounted: bool, sparsefile: Option<&str>, loop_device: Option<&str>, sparsefile_mount_point: Option<&str>, is_sparsefile_mounted: Option<bool>) {    
    // Unmount the SMB share and remove the mount point if it was created
    if let Some(mount_point) = sparsefile_mount_point {
        if is_sparsefile_mounted.unwrap_or(false) {
            if let Err(err) = Command::new("umount").arg(&mount_point).status() {
                eprintln!("Failed to unmount sparsefile: {}", err);
                return;
            }
        }
        if std::path::Path::new(&mount_point).exists() {
            if let Err(err) = std::fs::remove_dir(&mount_point) {
                eprintln!("Failed to remove sparsefile mount point: {}", err);
                return;
            }
        }
    }

    // Clean up loop device
    if let Some(device) = loop_device {
        if let Err(err) = Command::new("losetup").arg("--detach").arg(&device).status() {
            eprintln!("Failed to detach loop device: {}", err);
            return;
        }
    }
 
    // Delete the sparsefile if it was passed and if the mount point does not exist
    if let Some(file) = sparsefile {
        if std::path::Path::new(&file).exists() {
            if let Err(err) = std::fs::remove_file(&file) {
                eprintln!("Failed to remove sparsefile: {}", err);
                return;
            }
        }
    }

    // Unmount the SMB share and remove the mount point if it was created
    if is_smb_mounted {
        if let Err(err) = Command::new("umount").arg(&smb_mount_point).status() {
            eprintln!("Failed to unmount SMB share: {}", err);
            return;
        }
    }
    if std::path::Path::new(&smb_mount_point).exists() {
        if let Err(err) = std::fs::remove_dir(&smb_mount_point) {
            eprintln!("Failed to remove SMB mount point: {}", err);
            return;
        }
    }
}

fn prepare_external_backup_resources(smb_server: &str, smb_share: &str, smb_location: &str, smb_username: Option<&str>, smb_password: Option<&str>) {
    // Assign purpose variable
    let purpose = "butter-external-backup";

    // get hostname or else fail
    let hostname = std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_string());
    if hostname == "unknown" {
        eprintln!("Failed to get hostname");
        return;
    }

    // Define the mount point for SMB share
    let smb_mount_point = format!("/mnt/smb-share:purpose={},server={},share={}", purpose, smb_server, smb_share);

    // Define the sparsefile name and path within the SMB share
    let sparsefile_name = format!("{}.sparsefile", hostname);
    let sparsefile_path = format!("{}/{}", smb_location, sparsefile_name);

    // Create mount point if it doesn't exist
    if let Err(err) = create_mount_point(&smb_mount_point) {
        eprintln!("{}", err);
        cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false));
        exit(1);
    }

    let smb_mount_options = match (smb_username, smb_password) {
        (Some(username), Some(password)) => &format!("rw,username={},password={}", username, password),
        _ => "rw,guest",
    };

    // Mount the SMB share and use the smb_mount_options_args
    if let Err(err) = Command::new("mount")
        .args(&["-t", "cifs", "-o", &smb_mount_options, &format!("//{}/{}", smb_server, smb_share), &smb_mount_point])
        .status() {
            eprintln!("Failed to mount SMB share: {}", err);
            cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false));
            exit(1);
    }

    // Define the full path for the sparsefile
    let sparsefile = format!("{}/{}", smb_mount_point, sparsefile_path);

    // Check if the sparsefile exists, if not, create it
    let mut newly_created = false;
    if !std::path::Path::new(&sparsefile).exists() {
        if let Err(err) = create_sparsefile(&sparsefile, &smb_mount_point) {
            eprintln!("{}", err);
            cleanup_external_backup_resources(&smb_mount_point, true, None, None, None, Some(false));
            exit(1);
        } else {
            newly_created = true;
        }
    }

    // Set up loop device
    let loop_device = match Command::new("losetup").arg("--show").arg("--find").arg(&sparsefile).output() {
        Ok(output) => Some(String::from_utf8_lossy(&output.stdout).trim().to_string()),
        Err(err) => {
            eprintln!("Failed to set up loop device: {}", err);
            cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, None, None, Some(false));
            exit(1);
        }
    };

    // Format the loop device if the file was newly created
    if newly_created {
        if let Some(device) = &loop_device {
            if let Err(err) = Command::new("mkfs.btrfs").arg("-f").arg(&device).status() {
                eprintln!("Failed to format loop device as Btrfs: {}", err);
                cleanup_external_backup_resources(&smb_mount_point, true, Some(&sparsefile), Some(&device), None, Some(false));
                exit(1);
            }
        }
    }

    // Define the sparsefile mount point
    let sparsefile_mount_point = format!("/mnt/butter-external-backups:purpose={},sparsefile={}", purpose, sparsefile_name);

    // Create mount point if it doesn't exist
    if let Err(err) = create_mount_point(&sparsefile_mount_point) {
        eprintln!("{}", err);
        cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, loop_device.as_deref(), None, None);
        exit(1);
    }

    // Mount the loop device
    if let Some(device) = &loop_device {
        if let Err(err) = Command::new("mount").arg(&device).arg(&sparsefile_mount_point).status() {
            eprintln!("Failed to mount loop device: {}", err);
            cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, Some(&device), Some(&sparsefile_mount_point), Some(false));
            exit(1);
        }
    }
}

impl Rule {
    pub fn open(path: PathBuf) -> Result<Self> {
        let bytes = fs::read(&path)?;
        let mut data: RuleJson = serde_json::from_slice(&bytes)?;
        data.path = path;
        Ok(data.into())
    }

    pub fn should_prune(&self) -> bool {
        self.keep_hourly != 0
            || self.keep_daily != 0
            || self.keep_weekly != 0
            || self.keep_monthly != 0
            || self.keep_yearly != 0
    }

    pub fn snapshot(&self) {
        for subvol in &self.subvolumes {
            log::info!(
                "creating a snapshot from '{}' in '{}'",
                subvol.path.display(),
                subvol.target_dir.display()
            );
            let ret = subvol.snapshot(self);
            if let Err(e) = ret {
                log::error!(
                    "failed to create a snapshot from '{}': {}",
                    subvol.path.display(),
                    e
                );
            }
        }
    }

    pub fn prune(&self) {
        if !self.should_prune() {
            return;
        }

        for subvol in &self.subvolumes {
            let res = subvol.prune(self);
            if let Err(err) = res {
                eprintln!("failed to prune '{}': {}", subvol.target_dir.display(), err);
            }
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, zvariant::Type)]
pub struct RuleSubvolume {
    pub path: PathBuf,
    pub target_dir: PathBuf,
}

impl RuleSubvolume {
    fn snapshot(&self, rule: &Rule) -> anyhow::Result<()> {
        if !rule.snapshot_on_battery && !is_power_available() {
            log::info!("snapshot skipped because power is not available");
            return Ok(());
        }
        let mut name = RandomName::new();
        for _ in 0..16 {
            let target_path = self.target_dir.join(name.as_str());
            
            // Initialize hook execution info
            let mut pre_hook_info = HookExecutionInfo::default();
            let mut post_hook_info = HookExecutionInfo::default();
            
            // Execute pre-snapshot hook
            if !rule.pre_snapshot.is_empty() {
                // ensure that the pre_snapshot script is only writable by root to prevent tampering
                let pre_snapshot_path = PathBuf::from(&rule.pre_snapshot);
                let pre_snapshot_metadata = fs::metadata(&pre_snapshot_path)?;
                if pre_snapshot_metadata.permissions().mode() & 0o022 != 0 {
                    eprintln!("Pre Snapshot script is writable by non-root users, aborting snapshot");
                    return Err(anyhow::anyhow!("Pre snapshot script is writable by non-root users"));
                }
                
                pre_hook_info.executed = true;
                pre_hook_info.timestamp = Some(Utc::now());
                
                let mut cmd = std::process::Command::new("sh");
                cmd.arg("-c").arg(format!("{} {} {}", rule.pre_snapshot, self.path.display(), target_path.display()));
                let res = cmd.output();
                match res {
                    Ok(output) => {
                        pre_hook_info.exit_code = output.status.code();
                        pre_hook_info.stdout = String::from_utf8_lossy(&output.stdout).to_string();
                        pre_hook_info.stderr = String::from_utf8_lossy(&output.stderr).to_string();
                        
                        if !output.status.success() {
                            let error_code = output.status.code();
                            if let Some(code) = error_code {
                                eprintln!("Pre Snapshot script failed, aborting snapshot, exit code: {}, error: {}", code, pre_hook_info.stderr);
                            } else {
                                eprintln!("Pre Snapshot script failed, aborting snapshot, error: {}", pre_hook_info.stderr);
                            }
                            return Err(anyhow::anyhow!("Pre Snapshot script failed"));
                        }
                    }
                    Err(e) => {
                        pre_hook_info.stderr = format!("Failed to execute: {}", e);
                        eprintln!("failed to run Pre Snapshot script: {}", e);
                        return Err(e.into());
                    }
                }
            }
            
            match create_butter_snapshot(&self.path, &target_path, true) {
                Ok(_) => {
                    // Execute post-snapshot hook
                    if !rule.post_snapshot.is_empty() {
                        // ensure that the post_snapshot script is only writable by root to prevent tampering
                        let post_snapshot_path = PathBuf::from(&rule.post_snapshot);
                        let post_snapshot_metadata = fs::metadata(&post_snapshot_path)?;
                        if post_snapshot_metadata.permissions().mode() & 0o022 != 0 {
                            eprintln!("Post Snapshot script is writable by non-root users, not running Post Snapshot script");
                            return Err(anyhow::anyhow!("Post Snapshot script is writable by non-root users"));
                        }
                        
                        post_hook_info.executed = true;
                        post_hook_info.timestamp = Some(Utc::now());
                        
                        let mut cmd = std::process::Command::new("sh");
                        cmd.arg("-c").arg(format!("{} {} {}", rule.post_snapshot, self.path.display(), target_path.display()));
                        let res = cmd.output();
                        match res {
                            Ok(output) => {
                                post_hook_info.exit_code = output.status.code();
                                post_hook_info.stdout = String::from_utf8_lossy(&output.stdout).to_string();
                                post_hook_info.stderr = String::from_utf8_lossy(&output.stderr).to_string();
                            }
                            Err(e) => {
                                post_hook_info.stderr = format!("Failed to execute: {}", e);
                                eprintln!("failed to run Post Snapshot script: {}", e);
                            }
                        }
                    }
                    
                    // Update the snapshot metadata with hook execution information
                    let metadata_dir = target_path.join(".butter");
                    let metadata_path = metadata_dir.join("info.json");
                    if let Ok(metadata_bytes) = fs::read(&metadata_path) {
                        if let Ok(mut metadata) = serde_json::from_slice::<SnapshotMetadata>(&metadata_bytes) {
                            metadata.pre_snapshot_hook = pre_hook_info;
                            metadata.post_snapshot_hook = post_hook_info;
                            
                            if let Ok(updated_bytes) = serde_json::to_vec_pretty(&metadata) {
                                if let Err(e) = fs::write(&metadata_path, updated_bytes) {
                                    eprintln!("Failed to update snapshot metadata with hook info: {}", e);
                                }
                            }
                        }
                    }
                    
                    return Ok(());
                }
                Err(e) => {
                    if e.kind() == ErrorKind::AlreadyExists {
                        name.inc_len();
                        continue;
                    } else {
                        return Err(e.into());
                    }
                }
            }
        }
        Err(anyhow::anyhow!("name exhausted"))
    }

    fn prune(&self, rule: &Rule) -> anyhow::Result<()> {
        #[derive(Debug, PartialEq, Eq)]
        struct Snapshot {
            created: NaiveDateTime,
            path: PathBuf,
        }
        struct Bucket {
            keep: u32,
            last: i32,
            algo: fn(&NaiveDateTime) -> i32,
        }

        if !rule.prune_on_battery && !is_power_available() {
            log::info!("prune skipped because power is not available");
            return Ok(());
        }

        let source_subvol_path = libbtrfsutil::subvolume_path(&self.path)?;

        let mut snapshots: Vec<Snapshot> = fs::read_dir(&self.target_dir)?
            .filter_map(|entry| {
                let entry = entry.ok()?;
                if entry.file_name().as_bytes()[0] == b'.' {
                    return None;
                }
                let path = entry.path();
                let info = libbtrfsutil::subvolume_info(&path).ok()?;
                if let Some(metadata) = SnapshotMetadata::read(&path) {
                    if metadata.created_from == source_subvol_path {
                        return Some(Snapshot {
                            path,
                            created: DateTime::<Utc>::from(info.created()).naive_local(),
                        });
                    }
                }
                return None;
            })
            .collect();
        snapshots.sort_by_key(|e| cmp::Reverse(e.created));

        let mut buckets = [
            Bucket {
                keep: rule.keep_hourly,
                last: 0,
                algo: |dt| dt.year() * 100000 + dt.ordinal() as i32 * 100 + dt.hour() as i32,
            },
            Bucket {
                keep: rule.keep_daily,
                last: 0,
                algo: |dt| dt.year() * 1000 + dt.ordinal() as i32,
            },
            Bucket {
                keep: rule.keep_weekly,
                last: 0,
                algo: |dt| {
                    let week = dt.iso_week();
                    week.year() * 100 + week.week() as i32
                },
            },
            Bucket {
                keep: rule.keep_monthly,
                last: 0,
                algo: |dt| dt.year() * 100 + dt.month() as i32,
            },
            Bucket {
                keep: rule.keep_yearly,
                last: 0,
                algo: |dt| dt.year(),
            },
        ];

        for snapshot in snapshots {
            let mut should_remove = true;
            for bucket in &mut buckets {
                if bucket.keep > 0 {
                    let val = (bucket.algo)(&snapshot.created);
                    if val != bucket.last {
                        bucket.keep -= 1;
                        bucket.last = val;
                        should_remove = false;
                    }
                }
            }

            if should_remove {
                if !rule.pre_prune.is_empty() {
                    // ensure that the pre_prune script is only writable by root to prevent tampering
                    let pre_prune_path = PathBuf::from(&rule.pre_prune);
                    let pre_prune_metadata = fs::metadata(&pre_prune_path)?;
                    if pre_prune_metadata.permissions().mode() & 0o022 != 0 {
                        eprintln!("Pre Prune script is writable by non-root users, aborting prune");
                        return Err(anyhow::anyhow!("Pre Prune script is writable by non-root users"));
                    }
                    let mut cmd = std::process::Command::new("sh");
                    cmd.arg("-c").arg(format!("{} {}", rule.pre_prune, snapshot.path.display()));
                    let res = cmd.output();
                    match res {
                        Ok(output) => {
                            if !output.status.success() {
                                let error_code = output.status.code();
                                if let Some(code) = error_code {
                                    eprintln!("Pre Prune script failed, aborting prune, exit code: {}, error: {}", code, String::from_utf8_lossy(&output.stderr));
                                } else {
                                    eprintln!("Pre Prune script failed, aborting prune, error: {}", String::from_utf8_lossy(&output.stderr));
                                }
                                return Err(anyhow::anyhow!("Pre Prune script failed"));
                            }
                        }
                        Err(e) => {
                            eprintln!("failed to run Pre Prune script: {}", e);
                            return Err(e.into());
                        }
                    }
                }
                println!("deleting '{}'", snapshot.path.display());
                let res = libbtrfsutil::DeleteSubvolumeOptions::new()
                    .recursive(true)
                    .delete(&snapshot.path);
                if let Err(err) = res {
                    eprintln!("failed to delete '{}': {}", snapshot.path.display(), err);
                } else {
                    if !rule.post_prune.is_empty() {
                        // ensure that the pre_prune script is only writable by root to prevent tampering
                        let post_prune_path = PathBuf::from(&rule.post_prune);
                        let post_prune_metadata = fs::metadata(&post_prune_path)?;
                        if post_prune_metadata.permissions().mode() & 0o022 != 0 {
                            eprintln!("Post Prune script is writable by non-root users, not running Post Prune script");
                            return Err(anyhow::anyhow!("Post Prune script is writable by non-root users"));
                        }
                        let mut cmd = std::process::Command::new("sh");
                        cmd.arg("-c").arg(format!("{} {}", rule.post_prune, snapshot.path.display()));
                        let res = cmd.output();
                        if let Err(e) = res {
                            eprintln!("failed to run Post Prune script: {}", e);
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

pub struct ReadRuleDir(fs::ReadDir);

impl ReadRuleDir {
    pub fn new() -> Result<Self> {
        let conf_dir: PathBuf = PathBuf::from(config::PKGSYSCONFDIR).join("schedules");
        Ok(Self(fs::read_dir(conf_dir)?))
    }
}

impl Iterator for ReadRuleDir {
    type Item = Result<Rule>;

    fn next(&mut self) -> Option<Self::Item> {
        let inner = self.0.next()?;
        match inner {
            Ok(entry) => {
                let path = entry.path();
                Some(Rule::open(path))
            }
            Err(e) => Some(Err(e)),
        }
    }
}
