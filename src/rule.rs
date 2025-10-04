mod name;
mod object;
pub use object::GRule;
use zbus::{zvariant, zvariant::Optional};

use std::{cmp, fs, io::{Result, ErrorKind, Read}, os::unix::prelude::OsStrExt, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::{Command, exit}};

use chrono::{DateTime, Datelike, NaiveDateTime, Timelike, Utc};
use log;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{config, daemon::btrfs::{create_butter_snapshot, update_snapshot_post_hook_metadata}, subvolume::{SnapshotMetadata, HookExecutionInfo}};

use self::name::RandomName;

#[derive(Debug, Clone, Serialize, Deserialize, zvariant::Type)]
pub struct Rule {
    pub uuid: Uuid,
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

impl Default for Rule {
    fn default() -> Self {
        Self {
            uuid: Uuid::new_v4(),
            path: PathBuf::default(),
            is_enabled: bool::default(),
            keep_hourly: u32::default(),
            keep_daily: u32::default(),
            keep_weekly: u32::default(),
            keep_monthly: u32::default(),
            keep_yearly: u32::default(),
            subvolumes: Vec::default(),
            snapshot_on_battery: bool::default(),
            prune_on_battery: bool::default(),
            smb_server: String::default(),
            smb_share: String::default(),
            smb_location: String::default(),
            smb_username: String::default(),
            smb_password: String::default(),
            pre_snapshot: String::default(),
            post_snapshot: String::default(),
            pre_prune: String::default(),
            post_prune: String::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct RuleJson {
    #[serde(skip_serializing, skip_deserializing)]
    pub path: PathBuf,
    #[serde(default = "Uuid::new_v4")]
    pub uuid: Uuid,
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
            uuid: e.uuid,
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
            uuid: e.uuid,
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

fn is_mounted(mount_point: &str) -> bool {
    eprintln!("DEBUG: is_mounted - Checking if {} is mounted", mount_point);
    
    // Read /proc/mounts to check if the mount point is active
    match std::fs::read_to_string("/proc/mounts") {
        Ok(mounts_content) => {
            for line in mounts_content.lines() {
                let fields: Vec<&str> = line.split_whitespace().collect();
                if fields.len() >= 2 {
                    let mounted_path = fields[1];
                    if mounted_path == mount_point {
                        eprintln!("DEBUG: is_mounted - Found active mount at: {}", mount_point);
                        return true;
                    }
                }
            }
            eprintln!("DEBUG: is_mounted - No active mount found at: {}", mount_point);
            false
        }
        Err(err) => {
            eprintln!("DEBUG: is_mounted - Failed to read /proc/mounts: {}", err);
            false
        }
    }
}

fn find_loop_device_for_file(file_path: &str) -> Option<String> {
    eprintln!("DEBUG: find_loop_device_for_file - Checking for existing loop device for: {}", file_path);
    
    // Get the canonical path to handle any symlinks
    let canonical_path = match std::fs::canonicalize(file_path) {
        Ok(path) => path.to_string_lossy().to_string(),
        Err(_) => {
            eprintln!("DEBUG: find_loop_device_for_file - Could not canonicalize path, using original: {}", file_path);
            file_path.to_string()
        }
    };
    
    // Use losetup to find associated loop devices
    match Command::new("losetup").arg("-j").arg(&canonical_path).output() {
        Ok(output) if output.status.success() => {
            let output_str = String::from_utf8_lossy(&output.stdout);
            if !output_str.is_empty() {
                // Parse the output to extract the loop device name
                // Format is typically: /dev/loop0: [device]:inode (file_path)
                for line in output_str.lines() {
                    if let Some(colon_pos) = line.find(':') {
                        let device = line[..colon_pos].trim().to_string();
                        eprintln!("DEBUG: find_loop_device_for_file - Found existing loop device: {}", device);
                        return Some(device);
                    }
                }
            }
            eprintln!("DEBUG: find_loop_device_for_file - No existing loop device found for: {}", file_path);
            None
        }
        Ok(_) | Err(_) => {
            eprintln!("DEBUG: find_loop_device_for_file - losetup command failed or no device found");
            None
        }
    }
}

fn create_mount_point(mount_point: &str) -> std::result::Result<(), String> {
    eprintln!("DEBUG: create_mount_point - Checking if mount point exists: {}", mount_point);
    if !std::path::Path::new(mount_point).exists() {
        eprintln!("DEBUG: create_mount_point - Mount point does not exist, creating directory: {}", mount_point);
        match fs::create_dir_all(mount_point) {
            Ok(_) => {
                eprintln!("DEBUG: create_mount_point - Successfully created mount point: {}", mount_point);
                Ok(())
            },
            Err(err) => {
                eprintln!("DEBUG: create_mount_point - Failed to create mount point {}: {}", mount_point, err);
                Err(format!("Failed to create mount point {}: {}", mount_point, err))
            },
        }
    } else {
        eprintln!("DEBUG: create_mount_point - Mount point already exists: {}", mount_point);
        Ok(())
    }
}

fn create_sparsefile(sparsefile: &str, mount_point: &str) -> std::result::Result<(), String> {
    eprintln!("DEBUG: create_sparsefile - Starting creation of sparsefile: {}", sparsefile);
    eprintln!("DEBUG: create_sparsefile - Mount point for size calculation: {}", mount_point);
    
    // Get the size of the SMB share
    eprintln!("DEBUG: create_sparsefile - Running df command to get SMB share size");
    let smb_share_size = match Command::new("df")
        .args(&["-m", "--output=size", &mount_point])
        .output() {
            Ok(output) => {
                let size_str = String::from_utf8_lossy(&output.stdout).lines().last().unwrap_or("0").trim().to_string();
                eprintln!("DEBUG: create_sparsefile - df command output: {}", String::from_utf8_lossy(&output.stdout));
                eprintln!("DEBUG: create_sparsefile - Parsed SMB share size: {} MB", size_str);
                size_str
            },
            Err(err) => {
                eprintln!("DEBUG: create_sparsefile - df command failed: {}", err);
                return Err(format!("Failed to get SMB share size: {}", err));
            },
        };

    // Create the sparsefile
    eprintln!("DEBUG: create_sparsefile - Creating sparsefile with dd command");
    eprintln!("DEBUG: create_sparsefile - dd args: if=/dev/zero of={} bs=1M count=1 seek={}", sparsefile, smb_share_size);
    let dd_result = Command::new("dd")
        .args(&["if=/dev/zero", &format!("of={}", sparsefile), "bs=1M", "count=1", &format!("seek={}", smb_share_size)])
        .status();
    
    match dd_result {
        Ok(status) if status.success() => {
            eprintln!("DEBUG: create_sparsefile - dd command completed successfully");
        },
        Ok(status) => {
            let code = status.code().unwrap_or(-1);
            eprintln!("DEBUG: create_sparsefile - dd command failed with exit code: {}", code);
            return Err(format!("Failed to create sparsefile with dd, exit code: {}", code));
        },
        Err(err) => {
            eprintln!("DEBUG: create_sparsefile - dd command failed: {}", err);
            return Err(format!("Failed to create sparsefile: {}", err));
        }
    }

    // Create the Btrfs filesystem on the sparsefile
    eprintln!("DEBUG: create_sparsefile - Creating Btrfs filesystem on sparsefile: {}", sparsefile);
    let mkfs_result = Command::new("mkfs.btrfs").arg(sparsefile).status();
    match mkfs_result {
        Ok(status) if status.success() => {
            eprintln!("DEBUG: create_sparsefile - mkfs.btrfs command completed successfully");
        },
        Ok(status) => {
            let code = status.code().unwrap_or(-1);
            eprintln!("DEBUG: create_sparsefile - mkfs.btrfs command failed with exit code: {}", code);
            return Err(format!("Failed to create Btrfs filesystem on sparsefile with exit code: {}", code));
        },
        Err(err) => {
            eprintln!("DEBUG: create_sparsefile - mkfs.btrfs command failed: {}", err);
            return Err(format!("Failed to create Btrfs filesystem on sparsefile: {}", err));
        }
    }

    Ok(())
}

fn cleanup_external_backup_resources(smb_mount_point: &str, is_smb_mounted: bool, sparsefile: Option<&str>, loop_device: Option<&str>, sparsefile_mount_point: Option<&str>, is_sparsefile_mounted: Option<bool>, credentials_file: Option<&str>) {    
    eprintln!("DEBUG: cleanup_external_backup_resources - Starting cleanup");
    eprintln!("DEBUG: cleanup_external_backup_resources - SMB mount point: {}", smb_mount_point);
    eprintln!("DEBUG: cleanup_external_backup_resources - Is SMB mounted: {}", is_smb_mounted);
    eprintln!("DEBUG: cleanup_external_backup_resources - Sparsefile: {:?}", sparsefile);
    eprintln!("DEBUG: cleanup_external_backup_resources - Loop device: {:?}", loop_device);
    eprintln!("DEBUG: cleanup_external_backup_resources - Sparsefile mount point: {:?}", sparsefile_mount_point);
    eprintln!("DEBUG: cleanup_external_backup_resources - Is sparsefile mounted: {:?}", is_sparsefile_mounted);
    eprintln!("DEBUG: cleanup_external_backup_resources - Credentials file: {:?}", credentials_file);

    // Clean up credentials file if it was created
    if let Some(creds_file) = credentials_file {
        eprintln!("DEBUG: cleanup_external_backup_resources - Cleaning up credentials file: {}", creds_file);
        if let Err(err) = std::fs::remove_file(creds_file) {
            eprintln!("DEBUG: cleanup_external_backup_resources - Warning: Failed to remove credentials file: {}", err);
        } else {
            eprintln!("DEBUG: cleanup_external_backup_resources - Successfully removed credentials file");
        }
    }

    // Unmount the SMB share and remove the mount point if it was created
    if let Some(mount_point) = sparsefile_mount_point {
        eprintln!("DEBUG: cleanup_external_backup_resources - Processing sparsefile mount point: {}", mount_point);
        if is_sparsefile_mounted.unwrap_or(false) {
            eprintln!("DEBUG: cleanup_external_backup_resources - Unmounting sparsefile from: {}", mount_point);
            if let Err(err) = Command::new("umount").arg(mount_point).status() {
                eprintln!("DEBUG: cleanup_external_backup_resources - Failed to unmount sparsefile: {}", err);
                eprintln!("Failed to unmount sparsefile: {}", err);
                return;
            }
            eprintln!("DEBUG: cleanup_external_backup_resources - Successfully unmounted sparsefile");
        } else {
            eprintln!("DEBUG: cleanup_external_backup_resources - Sparsefile was not mounted, skipping unmount");
        }
        if std::path::Path::new(&mount_point).exists() {
            eprintln!("DEBUG: cleanup_external_backup_resources - Removing sparsefile mount point directory: {}", mount_point);
            if let Err(err) = std::fs::remove_dir(&mount_point) {
                eprintln!("DEBUG: cleanup_external_backup_resources - Failed to remove sparsefile mount point: {}", err);
                eprintln!("Failed to remove sparsefile mount point: {}", err);
                return;
            }
            eprintln!("DEBUG: cleanup_external_backup_resources - Successfully removed sparsefile mount point");
        } else {
            eprintln!("DEBUG: cleanup_external_backup_resources - Sparsefile mount point directory does not exist");
        }
    } else {
        eprintln!("DEBUG: cleanup_external_backup_resources - No sparsefile mount point to process");
    }

    // Clean up loop device
    if let Some(device) = loop_device {
        eprintln!("DEBUG: cleanup_external_backup_resources - Detaching loop device: {}", device);
        if let Err(err) = Command::new("losetup").arg("--detach").arg(&device).status() {
            eprintln!("DEBUG: cleanup_external_backup_resources - Failed to detach loop device: {}", err);
            eprintln!("Failed to detach loop device: {}", err);
            return;
        }
        eprintln!("DEBUG: cleanup_external_backup_resources - Successfully detached loop device");
    } else {
        eprintln!("DEBUG: cleanup_external_backup_resources - No loop device to detach");
    }
 
    // Delete the sparsefile if it was passed and if the mount point does not exist
    if let Some(file) = sparsefile {
        eprintln!("DEBUG: cleanup_external_backup_resources - Processing sparsefile for deletion: {}", file);
        if std::path::Path::new(&file).exists() {
            eprintln!("DEBUG: cleanup_external_backup_resources - Removing sparsefile: {}", file);
            if let Err(err) = std::fs::remove_file(&file) {
                eprintln!("DEBUG: cleanup_external_backup_resources - Failed to remove sparsefile: {}", err);
                eprintln!("Failed to remove sparsefile: {}", err);
                return;
            }
            eprintln!("DEBUG: cleanup_external_backup_resources - Successfully removed sparsefile");
        } else {
            eprintln!("DEBUG: cleanup_external_backup_resources - Sparsefile does not exist: {}", file);
        }
    } else {
        eprintln!("DEBUG: cleanup_external_backup_resources - No sparsefile to delete");
    }

    // Unmount the SMB share and remove the mount point if it was created
    if is_smb_mounted {
        eprintln!("DEBUG: cleanup_external_backup_resources - Unmounting SMB share from: {}", smb_mount_point);
        if let Err(err) = Command::new("umount").arg(smb_mount_point).status() {
            eprintln!("DEBUG: cleanup_external_backup_resources - Failed to unmount SMB share: {}", err);
            eprintln!("Failed to unmount SMB share: {}", err);
            return;
        }
        eprintln!("DEBUG: cleanup_external_backup_resources - Successfully unmounted SMB share");
    } else {
        eprintln!("DEBUG: cleanup_external_backup_resources - SMB share was not mounted, skipping unmount");
    }
    if std::path::Path::new(&smb_mount_point).exists() {
        eprintln!("DEBUG: cleanup_external_backup_resources - Removing SMB mount point directory: {}", smb_mount_point);
        if let Err(err) = std::fs::remove_dir(&smb_mount_point) {
            eprintln!("DEBUG: cleanup_external_backup_resources - Failed to remove SMB mount point: {}", err);
            eprintln!("Failed to remove SMB mount point: {}", err);
            return;
        }
        eprintln!("DEBUG: cleanup_external_backup_resources - Successfully removed SMB mount point");
    } else {
        eprintln!("DEBUG: cleanup_external_backup_resources - SMB mount point directory does not exist");
    }
    
    eprintln!("DEBUG: cleanup_external_backup_resources - Cleanup completed successfully");
}

struct ExternalBackupResources {
    smb_mount_point: String,
    sparsefile_path: String,
    loop_device: String,
    sparsefile_mount_point: String,
    credentials_file: Option<String>,
}

fn prepare_external_backup_resources(smb_server: &str, smb_share: &str, smb_location: &str, smb_username: Option<&str>, smb_password: Option<&str>) -> std::result::Result<ExternalBackupResources, String> {
    eprintln!("DEBUG: prepare_external_backup_resources - Starting external backup resource preparation");
    eprintln!("DEBUG: prepare_external_backup_resources - SMB server: {}", smb_server);
    eprintln!("DEBUG: prepare_external_backup_resources - SMB share: {}", smb_share);
    eprintln!("DEBUG: prepare_external_backup_resources - SMB location: {}", smb_location);
    eprintln!("DEBUG: prepare_external_backup_resources - SMB username: {:?}", smb_username);
    eprintln!("DEBUG: prepare_external_backup_resources - SMB password provided: {}", smb_password.is_some());

    // Assign purpose variable
    let purpose = "butter-external-backup";
    eprintln!("DEBUG: prepare_external_backup_resources - Purpose: {}", purpose);

    // get hostname or else fail
    eprintln!("DEBUG: prepare_external_backup_resources - Getting hostname from /proc/sys/kernel/hostname");
    let hostname = match std::fs::read_to_string("/proc/sys/kernel/hostname") {
        Ok(hostname) => hostname.trim().to_string(),
        Err(err) => {
            eprintln!("DEBUG: prepare_external_backup_resources - Failed to read hostname: {}", err);
            "unknown".to_string()
        }
    };
    eprintln!("DEBUG: prepare_external_backup_resources - Hostname: {}", hostname);
    if hostname == "unknown" {
        eprintln!("DEBUG: prepare_external_backup_resources - Failed to get hostname, aborting");
        eprintln!("Failed to get hostname");
        return Err("Failed to get hostname".to_string());
    }

    // Define the mount point for SMB share
    let smb_mount_point = format!("/mnt/smb-share_purpose={}_server={}_share={}", purpose, smb_server, smb_share);
    eprintln!("DEBUG: prepare_external_backup_resources - SMB mount point: {}", smb_mount_point);

    // Define the sparsefile name and path within the SMB share
    let sparsefile_name = format!("{}.sparsefile", hostname);
    let sparsefile_path = format!("{}/{}", smb_location, sparsefile_name);
    eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile name: {}", sparsefile_name);
    eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile path within SMB: {}", sparsefile_path);

    // Create mount point if it doesn't exist
    eprintln!("DEBUG: prepare_external_backup_resources - Creating SMB mount point if needed");
    if let Err(err) = create_mount_point(&smb_mount_point) {
        eprintln!("DEBUG: prepare_external_backup_resources - Failed to create SMB mount point: {}", err);
        eprintln!("{}", err);
        cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false), None);
        exit(1);
    }

    eprintln!("DEBUG: prepare_external_backup_resources - Preparing SMB mount options");
    let (smb_mount_options, credentials_file) = match (smb_username, smb_password) {
        (Some(username), Some(password)) => {
            eprintln!("DEBUG: prepare_external_backup_resources - Using username/password authentication");
            
            // Create a temporary credentials file to handle special characters safely
            let credentials_path = format!("/tmp/butter_cifs_creds_{}", std::process::id());
            let credentials_content = format!("username={}\npassword={}\n", username, password);
            
            match std::fs::write(&credentials_path, credentials_content) {
                Ok(_) => {
                    // Set restrictive permissions on credentials file
                    if let Err(err) = std::fs::set_permissions(&credentials_path, std::fs::Permissions::from_mode(0o600)) {
                        eprintln!("DEBUG: prepare_external_backup_resources - Failed to set credentials file permissions: {}", err);
                        let _ = std::fs::remove_file(&credentials_path);
                        cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false), None);
                        return Err(format!("Failed to set credentials file permissions: {}", err));
                    }
                    eprintln!("DEBUG: prepare_external_backup_resources - Created credentials file: {}", credentials_path);
                    (format!("rw,credentials={}", credentials_path), Some(credentials_path))
                },
                Err(err) => {
                    eprintln!("DEBUG: prepare_external_backup_resources - Failed to create credentials file: {}", err);
                    cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false), None);
                    return Err(format!("Failed to create credentials file: {}", err));
                }
            }
        },
        (Some(username), None) => {
            eprintln!("DEBUG: prepare_external_backup_resources - Using username-only authentication");
            
            // Create a temporary credentials file with just username
            let credentials_path = format!("/tmp/butter_cifs_creds_{}", std::process::id());
            let credentials_content = format!("username={}\n", username);
            
            match std::fs::write(&credentials_path, credentials_content) {
                Ok(_) => {
                    // Set restrictive permissions on credentials file
                    if let Err(err) = std::fs::set_permissions(&credentials_path, std::fs::Permissions::from_mode(0o600)) {
                        eprintln!("DEBUG: prepare_external_backup_resources - Failed to set credentials file permissions: {}", err);
                        let _ = std::fs::remove_file(&credentials_path);
                        cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false), None);
                        return Err(format!("Failed to set credentials file permissions: {}", err));
                    }
                    eprintln!("DEBUG: prepare_external_backup_resources - Created credentials file with username only: {}", credentials_path);
                    (format!("rw,credentials={}", credentials_path), Some(credentials_path))
                },
                Err(err) => {
                    eprintln!("DEBUG: prepare_external_backup_resources - Failed to create credentials file: {}", err);
                    cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false), None);
                    return Err(format!("Failed to create credentials file: {}", err));
                }
            }
        },
        (None, Some(_)) => {
            eprintln!("DEBUG: prepare_external_backup_resources - Error: Password provided without username, using guest authentication");
            ("rw,guest".to_string(), None)
        },
        (None, None) => {
            eprintln!("DEBUG: prepare_external_backup_resources - Using guest authentication");
            ("rw,guest".to_string(), None)
        },
    };
    eprintln!("DEBUG: prepare_external_backup_resources - SMB mount options: {}", smb_mount_options);

    // Check if SMB share is already mounted
    let is_smb_already_mounted = is_mounted(&smb_mount_point);
    eprintln!("DEBUG: prepare_external_backup_resources - Is SMB already mounted: {}", is_smb_already_mounted);
    
    if !is_smb_already_mounted {
        // Mount the SMB share with properly quoted arguments
        let smb_share_path = format!("//{}/{}", smb_server, smb_share);
        eprintln!("DEBUG: prepare_external_backup_resources - Mounting SMB share");
        eprintln!("DEBUG: prepare_external_backup_resources - Mount command: mount -t cifs -o '{}' '{}' '{}'", smb_mount_options, smb_share_path, smb_mount_point);
        let mount_result = Command::new("mount")
            .args(&["-t", "cifs", "-o", &smb_mount_options, &smb_share_path, &smb_mount_point])
            .status();
        
        match mount_result {
            Ok(status) if status.success() => {
                eprintln!("DEBUG: prepare_external_backup_resources - SMB share mounted successfully");
            },
            Ok(status) => {
                let code = status.code().unwrap_or(-1);
                eprintln!("DEBUG: prepare_external_backup_resources - SMB mount failed with exit code: {}", code);
                cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false), credentials_file.as_deref());
                return Err(format!("Failed to mount SMB share with exit code: {}", code));
            },
            Err(err) => {
                eprintln!("DEBUG: prepare_external_backup_resources - SMB mount failed: {}", err);
                eprintln!("Failed to mount SMB share: {}", err);
                cleanup_external_backup_resources(&smb_mount_point, false, None, None, None, Some(false), credentials_file.as_deref());
                return Err(format!("Failed to mount SMB share: {}", err));
            }
        }
    } else {
        eprintln!("DEBUG: prepare_external_backup_resources - SMB share is already mounted, skipping mount");
    }

    // Define the full path for the sparsefile
    let sparsefile = format!("{}/{}", smb_mount_point, sparsefile_path);
    eprintln!("DEBUG: prepare_external_backup_resources - Full sparsefile path: {}", sparsefile);

    // Check if the sparsefile exists, if not, create it
    let mut newly_created = false;
    eprintln!("DEBUG: prepare_external_backup_resources - Checking if sparsefile exists");
    if !std::path::Path::new(&sparsefile).exists() {
        eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile does not exist, creating it");
        if let Err(err) = create_sparsefile(&sparsefile, &smb_mount_point) {
            eprintln!("DEBUG: prepare_external_backup_resources - Failed to create sparsefile: {}", err);
            eprintln!("{}", err);
            cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, None, None, None, Some(false), credentials_file.as_deref());
            exit(1);
        } else {
            eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile created successfully");
            newly_created = true;
        }
    } else {
        eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile already exists");
    }

    // Check for existing loop device first
    eprintln!("DEBUG: prepare_external_backup_resources - Checking for existing loop device");
    let loop_device = if let Some(existing_device) = find_loop_device_for_file(&sparsefile) {
        eprintln!("DEBUG: prepare_external_backup_resources - Using existing loop device: {}", existing_device);
        Some(existing_device)
    } else {
        // Set up new loop device
        eprintln!("DEBUG: prepare_external_backup_resources - Setting up new loop device");
        eprintln!("DEBUG: prepare_external_backup_resources - Loop setup command: losetup --show --find {}", sparsefile);
        match Command::new("losetup").arg("--show").arg("--find").arg(&sparsefile).output() {
            Ok(output) if output.status.success() => {
                let device = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if device.is_empty() {
                    eprintln!("DEBUG: prepare_external_backup_resources - Loop device setup returned empty string");
                    cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, if newly_created { Some(&sparsefile) } else { None }, None, None, Some(false), credentials_file.as_deref());
                    return Err("Failed to set up loop device: empty device name returned".to_string());
                }
                eprintln!("DEBUG: prepare_external_backup_resources - Loop device created: {}", device);
                Some(device)
            },
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                eprintln!("DEBUG: prepare_external_backup_resources - Loop device setup failed with exit code: {:?}, stderr: {}", output.status.code(), stderr);
                cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, if newly_created { Some(&sparsefile) } else { None }, None, None, Some(false), credentials_file.as_deref());
                return Err(format!("Failed to set up loop device with exit code: {:?}", output.status.code()));
            },
            Err(err) => {
                eprintln!("DEBUG: prepare_external_backup_resources - Failed to set up loop device: {}", err);
                eprintln!("Failed to set up loop device: {}", err);
                cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, if newly_created { Some(&sparsefile) } else { None }, None, None, Some(false), credentials_file.as_deref());
                return Err(format!("Failed to set up loop device: {}", err));
            }
        }
    };

    // Format the loop device if the file was newly created
    if newly_created {
        eprintln!("DEBUG: prepare_external_backup_resources - Formatting newly created loop device");
        if let Some(device) = &loop_device {
            eprintln!("DEBUG: prepare_external_backup_resources - Format command: mkfs.btrfs -f {}", device);
            let format_result = Command::new("mkfs.btrfs").arg("-f").arg(&device).status();
            match format_result {
                Ok(status) if status.success() => {
                    eprintln!("DEBUG: prepare_external_backup_resources - Loop device formatted successfully");
                },
                Ok(status) => {
                    let code = status.code().unwrap_or(-1);
                    eprintln!("DEBUG: prepare_external_backup_resources - Failed to format loop device with exit code: {}", code);
                    cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, Some(&sparsefile), Some(&device), None, Some(false), credentials_file.as_deref());
                    return Err(format!("Failed to format loop device as Btrfs with exit code: {}", code));
                },
                Err(err) => {
                    eprintln!("DEBUG: prepare_external_backup_resources - Failed to format loop device: {}", err);
                    eprintln!("Failed to format loop device as Btrfs: {}", err);
                    cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, Some(&sparsefile), Some(&device), None, Some(false), credentials_file.as_deref());
                    return Err(format!("Failed to format loop device as Btrfs: {}", err));
                }
            }
        }
    } else {
        eprintln!("DEBUG: prepare_external_backup_resources - Skipping format of existing sparsefile");
    }

    // Define the sparsefile mount point
    let sparsefile_mount_point = format!("/mnt/butter-external-backups_purpose={}_sparsefile={}", purpose, sparsefile_name);
    eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile mount point: {}", sparsefile_mount_point);

    // Create mount point if it doesn't exist
    eprintln!("DEBUG: prepare_external_backup_resources - Creating sparsefile mount point if needed");
    if let Err(err) = create_mount_point(&sparsefile_mount_point) {
        eprintln!("DEBUG: prepare_external_backup_resources - Failed to create sparsefile mount point: {}", err);
        eprintln!("{}", err);
        cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, if newly_created { Some(&sparsefile) } else { None }, loop_device.as_deref(), None, None, credentials_file.as_deref());
        exit(1);
    }

    // Check if sparsefile is already mounted
    let is_sparsefile_already_mounted = is_mounted(&sparsefile_mount_point);
    eprintln!("DEBUG: prepare_external_backup_resources - Is sparsefile already mounted: {}", is_sparsefile_already_mounted);
    
    if !is_sparsefile_already_mounted {
        // Mount the loop device
        eprintln!("DEBUG: prepare_external_backup_resources - Mounting loop device to sparsefile mount point");
        if let Some(device) = &loop_device {
            eprintln!("DEBUG: prepare_external_backup_resources - Mount command: mount {} {}", device, sparsefile_mount_point);
            let mount_result = Command::new("mount").arg(&device).arg(&sparsefile_mount_point).status();
            match mount_result {
                Ok(status) if status.success() => {
                    eprintln!("DEBUG: prepare_external_backup_resources - Loop device mounted successfully");
                },
                Ok(status) => {
                    let code = status.code().unwrap_or(-1);
                    eprintln!("DEBUG: prepare_external_backup_resources - Failed to mount loop device with exit code: {}", code);
                    cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, if newly_created { Some(&sparsefile) } else { None }, loop_device.as_deref(), Some(&sparsefile_mount_point), Some(false), credentials_file.as_deref());
                    return Err(format!("Failed to mount loop device with exit code: {}", code));
                },
                Err(err) => {
                    eprintln!("DEBUG: prepare_external_backup_resources - Failed to mount loop device: {}", err);
                    eprintln!("Failed to mount loop device: {}", err);
                    cleanup_external_backup_resources(&smb_mount_point, is_smb_already_mounted, if newly_created { Some(&sparsefile) } else { None }, loop_device.as_deref(), Some(&sparsefile_mount_point), Some(false), credentials_file.as_deref());
                    return Err(format!("Failed to mount loop device: {}", err));
                }
            }
        }
    } else {
        eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile is already mounted, skipping mount");
    }
    
    eprintln!("DEBUG: prepare_external_backup_resources - External backup resources prepared successfully");
    
    Ok(ExternalBackupResources {
        smb_mount_point,
        sparsefile_path: sparsefile,
        loop_device: loop_device.unwrap_or_default(),
        sparsefile_mount_point,
        credentials_file,
    })
}

/// List backup snapshots in the sparse file mount point
fn list_backup_snapshots(mount_point: &str) -> std::result::Result<usize, String> {
    let snapshots_dir = format!("{}/snapshots", mount_point);
    
    if !std::path::Path::new(&snapshots_dir).exists() {
        println!("=== No snapshots directory found in backup location ===");
        return Ok(0);
    }
    
    println!("=== Backup snapshots in {} ===", mount_point);
    
    let mut total_snapshots = 0;
    
    // Read the snapshots directory to find subvolume directories
    match std::fs::read_dir(&snapshots_dir) {
        Ok(subvol_entries) => {
            for subvol_entry in subvol_entries {
                match subvol_entry {
                    Ok(subvol_entry) => {
                        let subvol_name = subvol_entry.file_name();
                        let subvol_path = subvol_entry.path();
                        
                        if subvol_path.is_dir() {
                            println!("  📁 Subvolume: {}", subvol_name.to_string_lossy());
                            
                            // List snapshots within this subvolume directory
                            match std::fs::read_dir(&subvol_path) {
                                Ok(snapshot_entries) => {
                                    let mut subvol_snapshot_count = 0;
                                    
                                    for snapshot_entry in snapshot_entries {
                                        match snapshot_entry {
                                            Ok(snapshot_entry) => {
                                                let snapshot_name = snapshot_entry.file_name();
                                                let snapshot_path = snapshot_entry.path();
                                                
                                                if snapshot_path.is_dir() {
                                                    // Check if this is a Btrfs subvolume
                                                    match libbtrfsutil::is_subvolume(&snapshot_path) {
                                                        Ok(true) => {
                                                            // Get subvolume info for creation time
                                                            match libbtrfsutil::subvolume_info(&snapshot_path) {
                                                                Ok(info) => {
                                                                    let created_time: DateTime<Utc> = info.created().into();
                                                                    // Backup snapshots are always set as read-only
                                                                    let is_readonly = " (read-only)";
                                                                    
                                                                    println!("    📸 {} - Created: {}{}",
                                                                        snapshot_name.to_string_lossy(),
                                                                        created_time.format("%Y-%m-%d %H:%M:%S UTC"),
                                                                        is_readonly
                                                                    );
                                                                    subvol_snapshot_count += 1;
                                                                },
                                                                Err(e) => {
                                                                    println!("    📸 {} (info unavailable: {})",
                                                                        snapshot_name.to_string_lossy(), e);
                                                                    subvol_snapshot_count += 1;
                                                                }
                                                            }
                                                        },
                                                        Ok(false) => {
                                                            println!("    📁 {} (directory, not a subvolume)",
                                                                snapshot_name.to_string_lossy());
                                                        },
                                                        Err(e) => {
                                                            println!("    ❓ {} (error checking: {})",
                                                                snapshot_name.to_string_lossy(), e);
                                                        }
                                                    }
                                                }
                                            },
                                            Err(e) => {
                                                eprintln!("DEBUG: Error reading snapshot entry: {}", e);
                                            }
                                        }
                                    }
                                    
                                    println!("    └── {} snapshots in this subvolume", subvol_snapshot_count);
                                    total_snapshots += subvol_snapshot_count;
                                },
                                Err(e) => {
                                    println!("    ❌ Error reading snapshots: {}", e);
                                }
                            }
                        }
                    },
                    Err(e) => {
                        eprintln!("DEBUG: Error reading subvolume entry: {}", e);
                    }
                }
            }
        },
        Err(e) => {
            return Err(format!("Failed to read snapshots directory: {}", e));
        }
    }
    
    Ok(total_snapshots)
}

/// Find the most recent previous snapshot for incremental backup
fn find_previous_snapshot(current_snapshot_path: &std::path::Path) -> Option<std::path::PathBuf> {
    // Get the parent directory containing all snapshots
    let snapshots_dir = current_snapshot_path.parent()?;
    
    // Get the current snapshot's creation time for comparison
    let current_info = libbtrfsutil::subvolume_info(current_snapshot_path).ok()?;
    let current_created = current_info.created();
    
    // Find the most recent snapshot that was created before the current one
    let mut most_recent_previous: Option<(std::path::PathBuf, std::time::SystemTime)> = None;
    
    if let Ok(entries) = std::fs::read_dir(snapshots_dir) {
        for entry in entries {
            if let Ok(entry) = entry {
                let path = entry.path();
                
                // Skip the current snapshot itself
                if path == current_snapshot_path {
                    continue;
                }
                
                // Check if this is a Btrfs subvolume
                if let Ok(true) = libbtrfsutil::is_subvolume(&path) {
                    if let Ok(info) = libbtrfsutil::subvolume_info(&path) {
                        let created = info.created();
                        
                        // Only consider snapshots created before the current one
                        if created < current_created {
                            match most_recent_previous {
                                None => {
                                    most_recent_previous = Some((path, created));
                                },
                                Some((_, prev_created)) => {
                                    if created > prev_created {
                                        most_recent_previous = Some((path, created));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    
    most_recent_previous.map(|(path, _)| path)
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
        self.snapshot_with_options(false);
    }

    pub fn snapshot_with_options(&self, force_run: bool) {
        self.snapshot_with_connection(force_run, None);
    }

    pub fn snapshot_with_connection(&self, force_run: bool, connection: Option<std::sync::Arc<zbus::Connection>>) {
        eprintln!("DEBUG: snapshot_with_connection called with force_run={}, has_connection={}", force_run, connection.is_some());
        eprintln!("DEBUG: processing {} subvolumes", self.subvolumes.len());
        
        // Check power availability FIRST, before any progress updates
        if !force_run && !self.snapshot_on_battery && !is_power_available() {
            log::info!("snapshot skipped because power is not available");
            eprintln!("DEBUG: snapshot skipped due to power check");
            return;
        }
        eprintln!("DEBUG: power check passed, proceeding with snapshot");
        
        // Generate a run_id for this scheduled run to group all snapshots created together
        let run_id = Some(Uuid::new_v4());
        eprintln!("DEBUG: generated run_id: {:?}", run_id);
        
        // Calculate total phases dynamically based on configuration
        let has_smb_backup = !self.smb_server.is_empty() && 
                                            !self.smb_share.is_empty() && 
                                            !self.smb_location.is_empty();
        let has_pre_hook = !self.pre_snapshot.is_empty();
        let has_post_hook = !self.post_snapshot.is_empty();
        
        let mut total_phases = 3; // Base phases: start, snapshot, complete
        
        // Add SMB phases if SMB backup is configured
        if has_smb_backup {
            total_phases += 3; // SMB mount + transfer + cleanup phases
        }
        
        // Add hook phases if configured (hooks execute per subvolume)
        if has_pre_hook {
            total_phases += 1; // Pre-hook phase
        }
        if has_post_hook {
            total_phases += 1; // Post-hook phase
        }
        
        eprintln!("DEBUG: Calculated total_phases={} (SMB={}, pre_hook={}, post_hook={})", 
                  total_phases, has_smb_backup, has_pre_hook, has_post_hook);
        
        // Calculate dynamic phase indices sequentially
        let mut phase_index = 1;
        
        // Phase 1: Backup started
        let start_phase = phase_index;
        phase_index += 1;
        
        // Phase 2: Pre-hook (if configured)
        let pre_hook_phase_index = if has_pre_hook { 
            let p = phase_index; 
            phase_index += 1; 
            p 
        } else { 0 };
        
        // Phase 3 (or 2 if no pre-hook): Snapshot creation
        let snapshot_phase_index = phase_index;
        phase_index += 1;
        
        // Phase 4 (or 3): Post-hook (if configured)
        let post_hook_phase_index = if has_post_hook { 
            let p = phase_index; 
            phase_index += 1; 
            p 
        } else { 0 };
        
        // SMB phases (if configured)
        let smb_mount_phase_index = if has_smb_backup { 
            let p = phase_index; 
            phase_index += 1; 
            p 
        } else { 0 };
        
        let transfer_phase_index = if has_smb_backup { 
            let p = phase_index; 
            phase_index += 1; 
            p 
        } else { 0 };
        
        let smb_cleanup_phase_index = if has_smb_backup { 
            let p = phase_index; 
            phase_index += 1; 
            p 
        } else { 0 };
        
        // Final phase: Completion
        let completion_phase_index = phase_index;

        // Send backup started signal
        crate::daemon::btrfs::send_backup_progress_sync(
            connection.clone(),
            Some(self.uuid.to_string()),
            run_id,
            1, // current_subvolume_index - overall start
            self.subvolumes.len() as u32, // total_subvolumes - actual count
            "all",
            start_phase, // current_phase_index - initial phase
            total_phases, // dynamic total_phases
            "Backup started",
            Optional::from(None), // bytes_transferred - not needed for start phase
            Optional::from(None), // indeterminate for initialization
            Optional::from(None), // transfer_rate_mb - not applicable for start phase
            false,
        );
        
        // First phase: Take all snapshots without external backup
        let mut created_snapshots = Vec::new();
        for (index, subvol) in self.subvolumes.iter().enumerate() {
            let subvol_name = subvol.path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("unknown");
                
            // Send progress for snapshot preparation
            crate::daemon::btrfs::send_backup_progress_sync(
                connection.clone(),
                Some(self.uuid.to_string()),
                run_id,
                (index + 1) as u32, // current_subvolume_index (1-based)
                self.subvolumes.len() as u32, // total_subvolumes
                subvol_name,
                snapshot_phase_index, // current_phase_index - snapshot creation phase
                total_phases, // dynamic total_phases
                "Preparing snapshot",
                Optional::from(None), // bytes_transferred - not needed for preparation
                Optional::from(None), // indeterminate for preparation
                Optional::from(None), // transfer_rate_mb - not applicable for preparation
                false,
            );
            
            log::info!(
                "creating a snapshot from '{}' in '{}'",
                subvol.path.display(),
                subvol.target_dir.display()
            );
            eprintln!("DEBUG: processing subvolume {} -> {}", subvol.path.display(), subvol.target_dir.display());
            
            // Send progress for snapshot creation
            crate::daemon::btrfs::send_backup_progress_sync(
                connection.clone(),
                Some(self.uuid.to_string()),
                run_id,
                (index + 1) as u32, // current_subvolume_index (1-based)
                self.subvolumes.len() as u32, // total_subvolumes
                subvol_name,
                snapshot_phase_index, // current_phase_index - snapshot creation phase
                total_phases, // dynamic total_phases
                "Creating snapshot",
                Optional::from(None), // bytes_transferred - not needed for creation
                Optional::from(None), // indeterminate for creation
                Optional::from(None), // transfer_rate_mb - not applicable for creation
                false,
            );
            
            let ret = subvol.snapshot_local_only(self, force_run, connection.clone(), run_id, total_phases, pre_hook_phase_index, post_hook_phase_index);
            match ret {
                Ok(snapshot_path) => {
                    created_snapshots.push(snapshot_path);
                    eprintln!("DEBUG: snapshot succeeded for {}", subvol.path.display());
                    
                    // Send progress for snapshot completed
                    crate::daemon::btrfs::send_backup_progress_sync(
                        connection.clone(),
                        Some(self.uuid.to_string()),
                        run_id,
                        (index + 1) as u32, // current_subvolume_index (1-based)
                        self.subvolumes.len() as u32, // total_subvolumes
                        subvol_name,
                        snapshot_phase_index, // current_phase_index - snapshot creation phase
                        total_phases, // dynamic total_phases
                        "Snapshot created",
                        Optional::from(None), // bytes_transferred - not needed for completion notification
                        Optional::from(None), // indeterminate for completion notification
                        Optional::from(None), // transfer_rate_mb - not applicable for completion
                        false,
                    );
                }
                Err(e) => {
                    log::error!(
                        "failed to create a snapshot from '{}': {}",
                        subvol.path.display(),
                        e
                    );
                    eprintln!("DEBUG: snapshot failed: {}", e);
                }
            }
        }
        
        // Second phase: Handle external backup if configured
        if has_smb_backup && !created_snapshots.is_empty() {
            eprintln!("DEBUG: SMB fields configured, preparing external backup resources for batch operation");
            
            let smb_username = if self.smb_username.is_empty() { None } else { Some(self.smb_username.as_str()) };
            let smb_password = if self.smb_password.is_empty() { None } else { Some(self.smb_password.as_str()) };
            
            // Send progress for mounting SMB
            crate::daemon::btrfs::send_backup_progress_sync(
                connection.clone(),
                Some(self.uuid.to_string()),
                run_id,
                1, // current_subvolume_index - all subvolumes
                1, // total_subvolumes - combined operation
                "all",
                smb_mount_phase_index, // current_phase_index - SMB mounting phase
                total_phases, // dynamic total_phases
                "Mounting SMB share",
                Optional::from(None), // bytes_transferred - not needed for mounting
                Optional::from(None), // indeterminate for mounting
                Optional::from(None), // transfer_rate_mb - not applicable for mounting
                false,
            );
            
            match prepare_external_backup_resources(
                &self.smb_server, 
                &self.smb_share, 
                &self.smb_location, 
                smb_username, 
                smb_password
            ) {
                Ok(resources) => {
                    eprintln!("DEBUG: External backup resources prepared successfully for batch operation");
                    
                    // Send progress for sparsefile mounted
                    crate::daemon::btrfs::send_backup_progress_sync(
                        connection.clone(),
                        Some(self.uuid.to_string()),
                        run_id,
                        1, // current_subvolume_index - starting external backup
                        self.subvolumes.len() as u32, // total_subvolumes - actual count
                        "all",
                        smb_mount_phase_index, // current_phase_index - mounting complete
                        total_phases, // dynamic total_phases
                        "Sparsefile mounted",
                        Optional::from(None), // bytes_transferred - not needed for mounting completion
                        Optional::from(None), // indeterminate for mounting completion
                        Optional::from(None), // transfer_rate_mb - not applicable for mounting completion
                        false,
                    );
                    
                    // Send all created snapshots to external backup
                    for (snapshot_index, snapshot_path) in created_snapshots.iter().enumerate() {
                        let snapshot_name = snapshot_path.file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("unknown");
                            
                        eprintln!("DEBUG: Starting backup send operation for {} to {}", snapshot_path.display(), resources.sparsefile_mount_point);
                        
                        // Send progress for starting snapshot backup
                        crate::daemon::btrfs::send_backup_progress_sync(
                            connection.clone(),
                            Some(self.uuid.to_string()),
                            run_id,
                            (snapshot_index + 1) as u32, // current_subvolume_index for this snapshot
                            created_snapshots.len() as u32, // total_subvolumes being transferred
                            snapshot_name,
                            transfer_phase_index, // current_phase_index - transfer phase
                            total_phases, // dynamic total_phases
                            "Starting backup transfer",
                            Optional::from(None), // bytes_transferred - not available at start
                            Optional::from(None), // indeterminate for transfer start
                            Optional::from(None), // transfer_rate_mb - not available at start
                            false,
                        );
                        
                        // Find the most recent previous snapshot for incremental backup
                        let parent_snapshot_path = find_previous_snapshot(&snapshot_path);
                        
                        match crate::daemon::btrfs::fake_send_snapshot_to_sparsefile(
                            &snapshot_path,
                            parent_snapshot_path.as_deref(),
                            &Path::new(&resources.sparsefile_mount_point),
                            connection.clone(),
                            Some(self.uuid.to_string()),
                            run_id,
                        ) {
                            Ok(_) => {
                                eprintln!("DEBUG: Backup send completed successfully for {}", snapshot_path.display());
                                
                                // Send progress for snapshot backup completed
                                crate::daemon::btrfs::send_backup_progress_sync(
                                    connection.clone(),
                                    Some(self.uuid.to_string()),
                                    run_id,
                                    (snapshot_index + 1) as u32, // current_subvolume_index for this snapshot
                                    created_snapshots.len() as u32, // total_subvolumes being transferred
                                    snapshot_name,
                                    transfer_phase_index, // current_phase_index - transfer phase
                                    total_phases, // dynamic total_phases
                                    "Backup transfer completed",
                                    Optional::from(None), // bytes_transferred - completion notification
                                    Optional::from(None), // completion notification
                                    Optional::from(None), // transfer_rate_mb - not available for completion notification
                                    false,
                                );
                            },
                            Err(e) => {
                                eprintln!("DEBUG: Failed to send backup for {}: {}", snapshot_path.display(), e);
                                log::error!("Failed to send backup for {}: {}", snapshot_path.display(), e);
                            }
                        }
                    }
                    
                    // List all backup snapshots in the mount point
                    eprintln!("DEBUG: Listing backup snapshots in mount point: {}", resources.sparsefile_mount_point);
                    match list_backup_snapshots(&resources.sparsefile_mount_point) {
                        Ok(snapshot_count) => {
                            println!("=== Successfully listed {} backup snapshots ===", snapshot_count);
                        },
                        Err(e) => {
                            eprintln!("DEBUG: Failed to list backup snapshots: {}", e);
                            println!("Failed to list backup snapshots: {}", e);
                        }
                    }
                    
                    // Clean up external backup resources after all snapshots are processed
                    eprintln!("DEBUG: Cleaning up external backup resources after batch operation");
                    
                    // Send progress for SMB cleanup
                    crate::daemon::btrfs::send_backup_progress_sync(
                        connection.clone(),
                        Some(self.uuid.to_string()),
                        run_id,
                        1, // current_subvolume_index - all subvolumes
                        1, // total_subvolumes - combined operation
                        "all",
                        smb_cleanup_phase_index, // current_phase_index - SMB cleanup phase
                        total_phases, // dynamic total_phases
                        "Cleaning up SMB resources",
                        Optional::from(None), // bytes_transferred - not needed for cleanup
                        Optional::from(None), // indeterminate for cleanup
                        Optional::from(None), // transfer_rate_mb - not applicable for cleanup
                        false,
                    );
                    
                    cleanup_external_backup_resources(
                        &resources.smb_mount_point, 
                        true, // SMB was mounted
                        None, // Don't delete the sparsefile as it contains backups
                        Some(&resources.loop_device), 
                        Some(&resources.sparsefile_mount_point), 
                        Some(true), // Sparsefile was mounted
                        resources.credentials_file.as_deref() // Clean up credentials file
                    );
                    eprintln!("DEBUG: External backup resources cleaned up after batch operation");
                    
                    // Send progress for SMB cleanup completed
                    crate::daemon::btrfs::send_backup_progress_sync(
                        connection.clone(),
                        Some(self.uuid.to_string()),
                        run_id,
                        self.subvolumes.len() as u32, // current_subvolume_index - all completed
                        self.subvolumes.len() as u32, // total_subvolumes - actual count
                        "all",
                        smb_cleanup_phase_index, // current_phase_index - SMB cleanup phase
                        total_phases, // dynamic total_phases
                        "SMB cleanup completed",
                        Optional::from(None), // bytes_transferred - not needed for cleanup completion
                        Optional::from(None), // indeterminate for cleanup completion
                        Optional::from(None), // transfer_rate_mb - not applicable for cleanup completion
                        false,
                    );
                }
                Err(err) => {
                    eprintln!("DEBUG: Failed to prepare external backup resources: {}", err);
                    log::error!("Failed to prepare external backup resources: {}", err);
                }
            }
        }
        
        // Send final completion signals
        if has_smb_backup && !created_snapshots.is_empty() {
            // Send final backup completed signal
            crate::daemon::btrfs::send_backup_progress_sync(
                connection.clone(),
                Some(self.uuid.to_string()),
                run_id,
                self.subvolumes.len() as u32, // current_subvolume_index - all completed
                self.subvolumes.len() as u32, // total_subvolumes - actual count
                "all",
                completion_phase_index, // current_phase_index - completion phase
                total_phases, // dynamic total_phases
                "Backup completed successfully",
                Optional::from(None), // bytes_transferred - completion notification
                Optional::from(None), // completion notification
                Optional::from(None), // transfer_rate_mb - not applicable for final completion
                true,
            );
        } else if !created_snapshots.is_empty() {
            // Send completion signal even when no external backup is configured
            crate::daemon::btrfs::send_backup_progress_sync(
                connection.clone(),
                Some(self.uuid.to_string()),
                run_id,
                self.subvolumes.len() as u32, // current_subvolume_index - all completed
                self.subvolumes.len() as u32, // total_subvolumes - actual count
                "all",
                completion_phase_index, // current_phase_index - completion phase
                total_phases, // dynamic total_phases
                "Snapshot creation completed",
                Optional::from(None), // bytes_transferred - completion notification
                Optional::from(None), // completion notification
                Optional::from(None), // transfer_rate_mb - not applicable for local completion
                true,
            );
        }
        
        eprintln!("DEBUG: snapshot_with_options completed");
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
    fn snapshot(&self, rule: &Rule, force_run: bool, connection: Option<std::sync::Arc<zbus::Connection>>, run_id: Option<Uuid>) -> anyhow::Result<()> {
        // For backward compatibility, call snapshot_local_only and handle external backup individually
        let snapshot_path = self.snapshot_local_only(rule, force_run, connection.clone(), run_id, 3, 0, 0)?;
        
        // Handle external backup for single snapshot (legacy behavior)
        let has_smb_backup = !rule.smb_server.is_empty() && 
                                            !rule.smb_share.is_empty() && 
                                            !rule.smb_location.is_empty();
        if has_smb_backup {
            eprintln!("DEBUG: SMB fields configured, preparing external backup resources for single snapshot");
            let smb_username = if rule.smb_username.is_empty() { None } else { Some(rule.smb_username.as_str()) };
            let smb_password = if rule.smb_password.is_empty() { None } else { Some(rule.smb_password.as_str()) };
            
            match prepare_external_backup_resources(
                &rule.smb_server, 
                &rule.smb_share, 
                &rule.smb_location, 
                smb_username, 
                smb_password
            ) {
                Ok(resources) => {
                    eprintln!("DEBUG: External backup resources prepared successfully for single snapshot");
                    
                    // Send snapshot to external backup
                    eprintln!("DEBUG: Starting backup send operation to {}", resources.sparsefile_mount_point);
                    
                    // Find the most recent previous snapshot for incremental backup
                    let parent_snapshot_path = find_previous_snapshot(&snapshot_path);
                    
                    match crate::daemon::btrfs::fake_send_snapshot_to_sparsefile(
                        &snapshot_path,
                        parent_snapshot_path.as_deref(),
                        &Path::new(&resources.sparsefile_mount_point),
                        connection.clone(),
                        Some(rule.uuid.to_string()),
                        run_id,
                    ) {
                        Ok(_) => {
                            eprintln!("DEBUG: Backup send completed successfully");
                            
                            // List all backup snapshots in the mount point
                            eprintln!("DEBUG: Listing backup snapshots in mount point: {}", resources.sparsefile_mount_point);
                            match list_backup_snapshots(&resources.sparsefile_mount_point) {
                                Ok(snapshot_count) => {
                                    println!("=== Successfully listed {} backup snapshots ===", snapshot_count);
                                },
                                Err(e) => {
                                    eprintln!("DEBUG: Failed to list backup snapshots: {}", e);
                                    println!("Failed to list backup snapshots: {}", e);
                                }
                            }
                        },
                        Err(e) => {
                            eprintln!("DEBUG: Failed to send backup: {}", e);
                            return Err(anyhow::anyhow!("Failed to send backup: {}", e));
                        }
                    }
                    
                    // Clean up external backup resources
                    eprintln!("DEBUG: Cleaning up external backup resources after single snapshot");
                    cleanup_external_backup_resources(
                        &resources.smb_mount_point, 
                        true, // SMB was mounted
                        None, // Don't delete the sparsefile as it contains backups
                        Some(&resources.loop_device), 
                        Some(&resources.sparsefile_mount_point), 
                        Some(true), // Sparsefile was mounted
                        resources.credentials_file.as_deref() // Clean up credentials file
                    );
                    eprintln!("DEBUG: External backup resources cleaned up");
                }
                Err(err) => {
                    eprintln!("DEBUG: Failed to prepare external backup resources: {}", err);
                    return Err(anyhow::anyhow!("Failed to prepare external backup resources: {}", err));
                }
            }
        }
        
        Ok(())
    }

    fn snapshot_local_only(&self, rule: &Rule, force_run: bool, connection: Option<std::sync::Arc<zbus::Connection>>, run_id: Option<Uuid>, total_phases: u32, pre_hook_phase_index: u32, post_hook_phase_index: u32) -> anyhow::Result<PathBuf> {
        eprintln!("DEBUG: RuleSubvolume::snapshot_local_only called with force_run={}", force_run);
        eprintln!("DEBUG: rule.snapshot_on_battery={}", rule.snapshot_on_battery);
        eprintln!("DEBUG: is_power_available()={}", is_power_available());
        
        if !force_run && !rule.snapshot_on_battery && !is_power_available() {
            log::info!("snapshot skipped because power is not available");
            eprintln!("DEBUG: snapshot skipped due to power check");
            return Err(anyhow::anyhow!("snapshot skipped due to power check"));
        }
        eprintln!("DEBUG: power check passed, proceeding with snapshot");
        let mut name = RandomName::new();
        for _ in 0..16 {
            let target_path = self.target_dir.join(name.as_str());
            eprintln!("DEBUG: attempting to create snapshot at: {}", target_path.display());
            eprintln!("DEBUG: source path: {}", self.path.display());
            
            // Initialize hook execution info
            let mut pre_hook_info = HookExecutionInfo::default();
            let mut post_hook_info = HookExecutionInfo::default();
            
            // Execute pre-snapshot hook
            if !rule.pre_snapshot.is_empty() {
                // Send progress signal before pre-hook execution
                if let Some(conn) = &connection {
                    crate::daemon::btrfs::send_backup_progress_sync(
                        Some(conn.clone()),
                        Some(rule.uuid.to_string()),
                        run_id,
                        1, // current_subvolume_index - this subvolume
                        1, // total_subvolumes - per subvolume operation  
                        &self.path.file_name().and_then(|name| name.to_str()).unwrap_or("unknown"),
                        pre_hook_phase_index, // current_phase_index - pre-hook phase
                        total_phases, // total_phases from main function
                        "Executing pre-snapshot hook",
                        Optional::from(None), // bytes_transferred - not needed for hook execution
                        Optional::from(None), // indeterminate for hook execution
                        Optional::from(None), // transfer_rate_mb - not applicable for hook execution
                        false,
                    );
                }
                
                // If pre_snapshot is a file path, ensure that the script is only writable by root to prevent tampering
                let pre_snapshot_path = PathBuf::from(&rule.pre_snapshot);
                if pre_snapshot_path.exists() && pre_snapshot_path.is_file() {
                    let pre_snapshot_metadata = fs::metadata(&pre_snapshot_path)?;
                    if pre_snapshot_metadata.permissions().mode() & 0o022 != 0 {
                        eprintln!("Pre Snapshot script is writable by non-root users, aborting snapshot");
                        return Err(anyhow::anyhow!("Pre snapshot script is writable by non-root users"));
                    }
                }
                
                pre_hook_info.executed = true;
                pre_hook_info.timestamp = Some(Utc::now());
                
                let command_str = format!("{} {} {}", rule.pre_snapshot, self.path.display(), target_path.display());
                pre_hook_info.command = command_str.clone();
                
                let mut cmd = std::process::Command::new("sh");
                cmd.arg("-c").arg(command_str);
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
                        
                        // Send progress signal after successful pre-hook execution
                        if let Some(conn) = &connection {
                            crate::daemon::btrfs::send_backup_progress_sync(
                                Some(conn.clone()),
                                Some(rule.uuid.to_string()),
                                run_id,
                                1, // current_subvolume_index - this subvolume
                                1, // total_subvolumes - per subvolume operation
                                &self.path.file_name().and_then(|name| name.to_str()).unwrap_or("unknown"),
                                pre_hook_phase_index, // current_phase_index - pre-hook phase
                                total_phases, // total_phases from main function
                                "Pre-snapshot hook completed",
                                Optional::from(None), // bytes_transferred - not needed for hook completion
                                Optional::from(None), // indeterminate for hook completion
                                Optional::from(None), // transfer_rate_mb - not applicable for hook completion
                                false,
                            );
                        }
                    }
                    Err(e) => {
                        pre_hook_info.stderr = format!("Failed to execute: {}", e);
                        eprintln!("failed to run Pre Snapshot script: {}", e);
                        return Err(e.into());
                    }
                }
            }
            
            eprintln!("DEBUG: about to call create_butter_snapshot with source={}, target={}", self.path.display(), target_path.display());
            match create_butter_snapshot(&self.path, &target_path, true, Some(pre_hook_info.clone()), Some(rule.uuid), run_id) {
                Ok(_) => {
                    eprintln!("DEBUG: create_butter_snapshot succeeded for {}", target_path.display());
                    
                    // Execute post-snapshot hook
                    if !rule.post_snapshot.is_empty() {
                        // Send progress signal before post-hook execution
                        if let Some(conn) = &connection {
                            crate::daemon::btrfs::send_backup_progress_sync(
                                Some(conn.clone()),
                                Some(rule.uuid.to_string()),
                                run_id,
                                1, // current_subvolume_index - this subvolume
                                1, // total_subvolumes - per subvolume operation
                                &self.path.file_name().and_then(|name| name.to_str()).unwrap_or("unknown"),
                                post_hook_phase_index, // current_phase_index - post-hook phase
                                total_phases, // total_phases from main function
                                "Executing post-snapshot hook",
                                Optional::from(None), // bytes_transferred - not needed for hook execution
                                Optional::from(None), // indeterminate for hook execution
                                Optional::from(None), // transfer_rate_mb - not applicable for hook execution
                                false,
                            );
                        }
                        
                        // If post_snapshot is a file path, ensure that the script is only writable by root to prevent tampering
                        let post_snapshot_path = PathBuf::from(&rule.post_snapshot);
                        if post_snapshot_path.exists() && post_snapshot_path.is_file() {
                            let post_snapshot_metadata = fs::metadata(&post_snapshot_path)?;
                            if post_snapshot_metadata.permissions().mode() & 0o022 != 0 {
                                eprintln!("Post Snapshot script is writable by non-root users, not running Post Snapshot script");
                                return Err(anyhow::anyhow!("Post Snapshot script is writable by non-root users"));
                            }
                        }
                        
                        post_hook_info.executed = true;
                        post_hook_info.timestamp = Some(Utc::now());
                        
                        let command_str = format!("{} {} {}", rule.post_snapshot, self.path.display(), target_path.display());
                        post_hook_info.command = command_str.clone();
                        
                        let mut cmd = std::process::Command::new("sh");
                        cmd.arg("-c").arg(command_str);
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
                        
                        // Send progress signal after post-hook execution (success or failure)
                        if let Some(conn) = &connection {
                            crate::daemon::btrfs::send_backup_progress_sync(
                                Some(conn.clone()),
                                Some(rule.uuid.to_string()),
                                run_id,
                                1, // current_subvolume_index - this subvolume
                                1, // total_subvolumes - per subvolume operation
                                &self.path.file_name().and_then(|name| name.to_str()).unwrap_or("unknown"),
                                post_hook_phase_index, // current_phase_index - post-hook phase
                                total_phases, // total_phases from main function
                                "Post-snapshot hook completed",
                                Optional::from(None), // bytes_transferred - not needed for hook completion
                                Optional::from(None), // indeterminate for hook completion
                                Optional::from(None), // transfer_rate_mb - not applicable for hook completion
                                false,
                            );
                        }
                    }
                    
                    // Update metadata with post-hook execution information if a post-hook was executed
                    if post_hook_info.executed {
                        if let Err(e) = update_snapshot_post_hook_metadata(&target_path, post_hook_info) {
                            eprintln!("Failed to update snapshot metadata with post-hook info: {}", e);
                        }
                    }
                    
                    return Ok(target_path);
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
                    // If pre_prune is a file path, ensure that the script is only writable by root to prevent tampering
                    let pre_prune_path = PathBuf::from(&rule.pre_prune);
                    if pre_prune_path.exists() && pre_prune_path.is_file() {
                        let pre_prune_metadata = fs::metadata(&pre_prune_path)?;
                        if pre_prune_metadata.permissions().mode() & 0o022 != 0 {
                            eprintln!("Pre Prune script is writable by non-root users, aborting prune");
                            return Err(anyhow::anyhow!("Pre Prune script is writable by non-root users"));
                        }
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
                        // If post_prune is a file path, ensure that the script is only writable by root to prevent tampering
                        let post_prune_path = PathBuf::from(&rule.post_prune);
                        if post_prune_path.exists() && post_prune_path.is_file() {
                            let post_prune_metadata = fs::metadata(&post_prune_path)?;
                            if post_prune_metadata.permissions().mode() & 0o022 != 0 {
                                eprintln!("Post Prune script is writable by non-root users, not running Post Prune script");
                                return Err(anyhow::anyhow!("Post Prune script is writable by non-root users"));
                            }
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
