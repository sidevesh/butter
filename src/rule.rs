mod name;
mod object;
pub use object::GRule;
use zbus::zvariant;

use std::{cmp, fs, io::{Result, ErrorKind, Read}, os::unix::prelude::OsStrExt, os::unix::fs::PermissionsExt, path::PathBuf, process::{Command, exit}};

use chrono::{DateTime, Datelike, NaiveDateTime, Timelike, Utc};
use log;
use serde::{Deserialize, Serialize};

use crate::{config, daemon::btrfs::{create_butter_snapshot, update_snapshot_post_hook_metadata}, subvolume::{SnapshotMetadata, HookExecutionInfo}};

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
            cleanup_external_backup_resources(&smb_mount_point, true, None, None, None, Some(false), credentials_file.as_deref());
            exit(1);
        } else {
            eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile created successfully");
            newly_created = true;
        }
    } else {
        eprintln!("DEBUG: prepare_external_backup_resources - Sparsefile already exists");
    }

    // Set up loop device
    eprintln!("DEBUG: prepare_external_backup_resources - Setting up loop device");
    eprintln!("DEBUG: prepare_external_backup_resources - Loop setup command: losetup --show --find {}", sparsefile);
    let loop_device = match Command::new("losetup").arg("--show").arg("--find").arg(&sparsefile).output() {
        Ok(output) if output.status.success() => {
            let device = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if device.is_empty() {
                eprintln!("DEBUG: prepare_external_backup_resources - Loop device setup returned empty string");
                cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, None, None, Some(false), credentials_file.as_deref());
                return Err("Failed to set up loop device: empty device name returned".to_string());
            }
            eprintln!("DEBUG: prepare_external_backup_resources - Loop device created: {}", device);
            Some(device)
        },
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            eprintln!("DEBUG: prepare_external_backup_resources - Loop device setup failed with exit code: {:?}, stderr: {}", output.status.code(), stderr);
            cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, None, None, Some(false), credentials_file.as_deref());
            return Err(format!("Failed to set up loop device with exit code: {:?}", output.status.code()));
        },
        Err(err) => {
            eprintln!("DEBUG: prepare_external_backup_resources - Failed to set up loop device: {}", err);
            eprintln!("Failed to set up loop device: {}", err);
            cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, None, None, Some(false), credentials_file.as_deref());
            return Err(format!("Failed to set up loop device: {}", err));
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
                    cleanup_external_backup_resources(&smb_mount_point, true, Some(&sparsefile), Some(&device), None, Some(false), credentials_file.as_deref());
                    return Err(format!("Failed to format loop device as Btrfs with exit code: {}", code));
                },
                Err(err) => {
                    eprintln!("DEBUG: prepare_external_backup_resources - Failed to format loop device: {}", err);
                    eprintln!("Failed to format loop device as Btrfs: {}", err);
                    cleanup_external_backup_resources(&smb_mount_point, true, Some(&sparsefile), Some(&device), None, Some(false), credentials_file.as_deref());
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
        cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, loop_device.as_deref(), None, None, credentials_file.as_deref());
        exit(1);
    }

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
                cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, Some(&device), Some(&sparsefile_mount_point), Some(false), credentials_file.as_deref());
                return Err(format!("Failed to mount loop device with exit code: {}", code));
            },
            Err(err) => {
                eprintln!("DEBUG: prepare_external_backup_resources - Failed to mount loop device: {}", err);
                eprintln!("Failed to mount loop device: {}", err);
                cleanup_external_backup_resources(&smb_mount_point, true, if newly_created { Some(&sparsefile) } else { None }, Some(&device), Some(&sparsefile_mount_point), Some(false), credentials_file.as_deref());
                return Err(format!("Failed to mount loop device: {}", err));
            }
        }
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
        eprintln!("DEBUG: snapshot_with_options called with force_run={}", force_run);
        eprintln!("DEBUG: processing {} subvolumes", self.subvolumes.len());
        
        for subvol in &self.subvolumes {
            log::info!(
                "creating a snapshot from '{}' in '{}'",
                subvol.path.display(),
                subvol.target_dir.display()
            );
            eprintln!("DEBUG: processing subvolume {} -> {}", subvol.path.display(), subvol.target_dir.display());
            
            let ret = subvol.snapshot(self, force_run);
            if let Err(e) = ret {
                log::error!(
                    "failed to create a snapshot from '{}': {}",
                    subvol.path.display(),
                    e
                );
                eprintln!("DEBUG: snapshot failed: {}", e);
            } else {
                eprintln!("DEBUG: snapshot succeeded for {}", subvol.path.display());
            }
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
    fn snapshot(&self, rule: &Rule, force_run: bool) -> anyhow::Result<()> {
        eprintln!("DEBUG: RuleSubvolume::snapshot called with force_run={}", force_run);
        eprintln!("DEBUG: rule.snapshot_on_battery={}", rule.snapshot_on_battery);
        eprintln!("DEBUG: is_power_available()={}", is_power_available());
        
        if !force_run && !rule.snapshot_on_battery && !is_power_available() {
            log::info!("snapshot skipped because power is not available");
            eprintln!("DEBUG: snapshot skipped due to power check");
            return Ok(());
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
            
            // Check if SMB fields are configured for external backup
            let should_prepare_external_backup = !rule.smb_server.is_empty() && 
                                                !rule.smb_share.is_empty() && 
                                                !rule.smb_location.is_empty();
            
            let external_backup_resources = if should_prepare_external_backup {
                eprintln!("DEBUG: SMB fields configured, preparing external backup resources");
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
                        eprintln!("DEBUG: External backup resources prepared successfully");
                        Some(resources)
                    },
                    Err(err) => {
                        eprintln!("DEBUG: Failed to prepare external backup resources: {}", err);
                        return Err(anyhow::anyhow!("Failed to prepare external backup resources: {}", err));
                    }
                }
            } else {
                None
            };
            
            eprintln!("DEBUG: about to call create_butter_snapshot with source={}, target={}", self.path.display(), target_path.display());
            match create_butter_snapshot(&self.path, &target_path, true, Some(pre_hook_info.clone())) {
                Ok(_) => {
                    eprintln!("DEBUG: create_butter_snapshot succeeded for {}", target_path.display());
                    
                    // TODO: Implement actual backup send operation
                    // if let Some(ref resources) = external_backup_resources {
                    //     let timestamp = Utc::now().format("%Y%m%d_%H%M%S").to_string();
                    //     let backup_file_name = format!("backup_{}.txt", timestamp);
                    //     let backup_file_path = format!("{}/{}", resources.sparsefile_mount_point, backup_file_name);
                    //     
                    //     eprintln!("DEBUG: Creating backup file: {}", backup_file_path);
                    //     match std::fs::write(&backup_file_path, format!("Backup created at: {}\nSnapshot path: {}\nSource path: {}\n", 
                    //                                                    Utc::now().format("%Y-%m-%d %H:%M:%S UTC"),
                    //                                                    target_path.display(),
                    //                                                    self.path.display())) {
                    //         Ok(_) => {
                    //             eprintln!("DEBUG: Backup file created successfully: {}", backup_file_path);
                    //             
                    //             // List all files in the mount point to see current and previous backups
                    //             eprintln!("DEBUG: Listing all files in backup mount point: {}", resources.sparsefile_mount_point);
                    //             match std::fs::read_dir(&resources.sparsefile_mount_point) {
                    //                 Ok(entries) => {
                    //                     println!("=== Files in backup location {} ===", resources.sparsefile_mount_point);
                    //                     let mut file_count = 0;
                    //                     for entry in entries {
                    //                         match entry {
                    //                             Ok(entry) => {
                    //                                 let file_name = entry.file_name();
                    //                                 let file_path = entry.path();
                    //                                 if let Ok(metadata) = entry.metadata() {
                    //                                     let file_size = metadata.len();
                    //                                     let modified = metadata.modified()
                    //                                         .map(|time| {
                    //                                             let datetime: DateTime<Utc> = time.into();
                    //                                             datetime.format("%Y-%m-%d %H:%M:%S UTC").to_string()
                    //                                         })
                    //                                         .unwrap_or_else(|_| "Unknown".to_string());
                    //                                     
                    //                                     if file_path.is_file() {
                    //                                         println!("  [FILE] {} ({} bytes, modified: {})", file_name.to_string_lossy(), file_size, modified);
                    //                                     } else if file_path.is_dir() {
                    //                                         println!("  [DIR]  {}", file_name.to_string_lossy());
                    //                                     }
                    //                                     file_count += 1;
                    //                                 } else {
                    //                                     println!("  [?]    {} (metadata unavailable)", file_name.to_string_lossy());
                    //                                     file_count += 1;
                    //                                 }
                    //                             },
                    //                             Err(e) => {
                    //                                 eprintln!("DEBUG: Error reading directory entry: {}", e);
                    //                             }
                    //                         }
                    //                     }
                    //                     println!("=== Total {} items in backup location ===", file_count);
                    //                 },
                    //                 Err(e) => {
                    //                     eprintln!("DEBUG: Failed to list files in backup mount point: {}", e);
                    //                     println!("Failed to list files in backup location: {}", e);
                    //                 }
                    //             }
                    //         },
                    //         Err(e) => {
                    //             eprintln!("DEBUG: Failed to create backup file: {}", e);
                    //             println!("Failed to create backup file: {}", e);
                    //         }
                    //     }
                    // }
                    
                    // Clean up external backup resources if they were prepared
                    if let Some(resources) = external_backup_resources {
                        eprintln!("DEBUG: Cleaning up external backup resources after snapshot");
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
                    
                    // Execute post-snapshot hook
                    if !rule.post_snapshot.is_empty() {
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
                    
                    // Update metadata with post-hook execution information if a post-hook was executed
                    if post_hook_info.executed {
                        if let Err(e) = update_snapshot_post_hook_metadata(&target_path, post_hook_info) {
                            eprintln!("Failed to update snapshot metadata with post-hook info: {}", e);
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
