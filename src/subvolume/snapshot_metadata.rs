use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use chrono::{DateTime, Utc};

/// Hook execution result information
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct HookExecutionInfo {
    /// Whether the hook was executed
    pub executed: bool,
    /// The actual command that was executed
    #[serde(default)]
    pub command: String,
    /// Exit code of the hook script
    pub exit_code: Option<i32>,
    /// Standard output from the hook script
    pub stdout: String,
    /// Standard error from the hook script
    pub stderr: String,
    /// Timestamp when the hook was executed
    pub timestamp: Option<DateTime<Utc>>,
}

impl Default for HookExecutionInfo {
    fn default() -> Self {
        Self {
            executed: false,
            command: String::new(),
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            timestamp: None,
        }
    }
}

/// Butter specific metadata for snapshot
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SnapshotMetadata {
    /// the path relative to the filesystem root of the subvolume this subvolume is a snapshot of
    pub created_from: PathBuf,
    /// subvolume's UUID
    pub uuid: Uuid,
    /// UUID of the schedule that created this snapshot
    #[serde(default)]
    pub schedule_uuid: Option<Uuid>,
    /// UUID to group snapshots created in the same scheduled run
    #[serde(default)]
    pub run_id: Option<Uuid>,
    /// Pre-snapshot hook execution information
    #[serde(default)]
    pub pre_snapshot_hook: HookExecutionInfo,
    /// Post-snapshot hook execution information
    #[serde(default)]
    pub post_snapshot_hook: HookExecutionInfo,
}

impl SnapshotMetadata {
    pub fn read(subvol_path: &Path) -> Option<SnapshotMetadata> {
        let raw = libbtrfsutil::subvolume_info(subvol_path).ok()?;
        let metadata_path = subvol_path.join(".butter/info.json");
        let metadata_bytes = fs::read(&metadata_path).ok()?;
        let ret: SnapshotMetadata = serde_json::from_slice(&metadata_bytes).ok()?;
        if ret.uuid == raw.uuid() {
            Some(ret)
        } else {
            None
        }
    }
}
