use std::{collections::HashMap, fs, path::PathBuf};

use anyhow::Context;
use tokio::try_join;
use zbus::{dbus_interface, zvariant::Optional, Connection, DBusError, MessageHeader};
use zbus_polkit::policykit1::{self, CheckAuthorizationFlags, Subject};
use zbus_systemd::systemd1;

use crate::{
    filesystem::{Filesystem, SubvolumeExt},
    rule::{ReadRuleDir, Rule, RuleJson},
    subvolume::Subvolume,
    write_as_json,
};

use crate::daemon::btrfs::{self, send_deletion_progress_signal};

#[derive(DBusError, Debug)]
#[dbus_error(prefix = "org.zhangyuannie.Butter1")]
enum Error {
    #[dbus_error(zbus_error)]
    ZBus(zbus::Error),
    Failed(String),
    AuthFailed(String),
    ClientError(String),
}

impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Error::Failed(e.to_string())
    }
}

pub struct Service<'c> {
    pub conn: Connection,
    pub polkit: policykit1::AuthorityProxy<'c>,
}

impl<'c> Service<'c> {
    async fn check_authorization(
        &self,
        hdr: &MessageHeader<'_>,
        action_id: &str,
    ) -> Result<(), Error> {
        let subject = Subject::new_for_message_header(hdr).map_err(|_| {
            Error::AuthFailed("failed to create subject from message header".to_string())
        })?;
        let auth = self
            .polkit
            .check_authorization(
                &subject,
                action_id,
                &HashMap::new(),
                CheckAuthorizationFlags::AllowUserInteraction.into(),
                "",
            )
            .await?;
        if auth.is_authorized {
            Ok(())
        } else {
            Err(Error::AuthFailed("subject not authorized".to_string()))
        }
    }
}

static FILESYSTEM_AID: &str = "org.zhangyuannie.butter.filesystem";
static SCHEDULE_AID: &str = "org.zhangyuannie.butter.manage-schedule";
static SUBVOLUME_AID: &str = "org.zhangyuannie.butter.manage-subvolume";

#[dbus_interface(name = "org.zhangyuannie.Butter1")]
impl Service<'static> {
    async fn list_filesystems(
        &self,
        #[zbus(header)] hdr: MessageHeader<'_>,
    ) -> Result<Vec<Filesystem>, Error> {
        self.check_authorization(&hdr, FILESYSTEM_AID).await?;
        let ret = btrfs::read_all_mounted_btrfs_fs().context("failed to read mounted btrfs fs")?;
        Ok(ret)
    }

    async fn list_subvolumes(&self, fs: Filesystem) -> Result<Vec<Subvolume>, Error> {
        Ok(fs.subvolumes()?)
    }

    async fn move_subvolume(
        &self,
        #[zbus(header)] hdr: MessageHeader<'_>,
        src_mnt: PathBuf,
        dst_mnt: PathBuf,
    ) -> Result<(), Error> {
        self.check_authorization(&hdr, SUBVOLUME_AID).await?;
        if src_mnt.is_relative() || dst_mnt.is_relative() {
            return Err(Error::ClientError("path must be absolute".to_string()));
        }
        fs::rename(src_mnt, dst_mnt).context("failed to move subvolume")?;
        Ok(())
    }

    async fn delete_subvolumes(
        &mut self,
        #[zbus(header)] hdr: MessageHeader<'_>,
        mnts: Vec<PathBuf>,
    ) -> Result<(), Error> {
        self.check_authorization(&hdr, SUBVOLUME_AID).await?;
        
        // Validation first
        for mnt in &mnts {
            if mnt.is_relative() {
                return Err(Error::ClientError("path must be absolute".to_string()));
            }
        }
        
        // Spawn deletion task asynchronously with progress reporting
        let connection = std::sync::Arc::new(self.conn.clone());
        let mnts_clone = mnts.clone();
        tokio::task::spawn_blocking(move || {
            let total_items = mnts_clone.len() as u32;
            
            for (index, mnt) in mnts_clone.iter().enumerate() {
                let current_item = (index + 1) as u32;
                let snapshot_path = mnt.to_string_lossy().to_string();
                
                // Send progress update before deletion
                let conn = connection.clone();
                let snapshot_path_progress = snapshot_path.clone();
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    let _ = rt.block_on(async {
                        send_deletion_progress_signal(
                            &conn,
                            &snapshot_path_progress,
                            current_item,
                            total_items,
                            false,
                            true, // assume success initially
                            "",
                        ).await
                    });
                }
                
                // Perform the actual deletion
                let result = libbtrfsutil::DeleteSubvolumeOptions::new()
                    .recursive(true)
                    .delete(mnt);
                
                let (success, error_msg) = match result {
                    Ok(_) => (true, "".to_string()),
                    Err(e) => {
                        eprintln!("failed to delete '{}': {}", mnt.display(), e);
                        (false, format!("failed to delete '{}': {}", mnt.display(), e))
                    }
                };
                
                // Send progress update after deletion attempt
                let conn = connection.clone();
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    let _ = rt.block_on(async {
                        send_deletion_progress_signal(
                            &conn,
                            &snapshot_path,
                            current_item,
                            total_items,
                            current_item == total_items, // completed when we're on the last item
                            success,
                            &error_msg,
                        ).await
                    });
                }
            }
        });
        
        Ok(())
    }

    async fn create_snapshot(
        &mut self,
        #[zbus(header)] hdr: MessageHeader<'_>,
        src_mnt: PathBuf,
        dst_mnt: PathBuf,
        readonly: bool,
    ) -> Result<Subvolume, Error> {
        self.check_authorization(&hdr, SUBVOLUME_AID).await?;
        if src_mnt.is_relative() || dst_mnt.is_relative() {
            return Err(Error::ClientError("path must be absolute".to_string()));
        }
        if let Some(dest_parent) = dst_mnt.parent() {
            fs::create_dir_all(dest_parent).context("failed to create target parent")?;
        }

        btrfs::create_butter_snapshot(&src_mnt, &dst_mnt, readonly, None, None, None)
            .context("failed to create snapshot")?;

        let info = libbtrfsutil::subvolume_info(&dst_mnt).context("failed to get snapshot info")?;

        let subvol_path =
            libbtrfsutil::subvolume_path(&dst_mnt).context("failed to get subvolume path")?;

        Ok(Subvolume {
            subvol_path,
            mount_path: Optional::from(Some(dst_mnt)),
            is_mountpoint: false,
            uuid: info.uuid(),
            id: info.id(),
            created_unix_secs: info.otime(),
            snapshot_source_uuid: Optional::from(info.parent_uuid()),
        })
    }

    async fn enable_schedule(&self, #[zbus(header)] hdr: MessageHeader<'_>) -> Result<(), Error> {
        self.check_authorization(&hdr, SCHEDULE_AID).await?;
        let systemd = systemd1::ManagerProxy::new(&self.conn).await?;

        systemd
            .enable_unit_files(
                vec![
                    "butter-schedule-snapshot.timer".to_string(),
                    "butter-schedule-prune.timer".to_string(),
                ],
                false,
                true,
            )
            .await?;

        try_join!(
            systemd.start_unit(
                "butter-schedule-snapshot.timer".to_string(),
                "replace".to_string(),
            ),
            systemd.start_unit(
                "butter-schedule-prune.timer".to_string(),
                "replace".to_string(),
            )
        )?;

        Ok(())
    }

    async fn disable_schedule(&self, #[zbus(header)] hdr: MessageHeader<'_>) -> Result<(), Error> {
        self.check_authorization(&hdr, SCHEDULE_AID).await?;
        let systemd = systemd1::ManagerProxy::new(&self.conn).await?;

        systemd
            .disable_unit_files(
                vec![
                    "butter-schedule-snapshot.timer".to_string(),
                    "butter-schedule-prune.timer".to_string(),
                ],
                false,
            )
            .await?;

        try_join!(
            systemd.stop_unit(
                "butter-schedule-snapshot.timer".to_string(),
                "replace".to_string(),
            ),
            systemd.stop_unit(
                "butter-schedule-prune.timer".to_string(),
                "replace".to_string(),
            )
        )?;

        Ok(())
    }

    async fn schedule_state(&self) -> Result<&str, Error> {
        let systemd = systemd1::ManagerProxy::new(&self.conn).await?;

        let p = match systemd
            .get_unit("butter-schedule-snapshot.timer".to_string())
            .await
        {
            Ok(p) => p,
            Err(_) => {
                systemd
                    .load_unit("butter-schedule-snapshot.timer".to_string())
                    .await?
            }
        };

        let unit = systemd1::UnitProxy::new(&self.conn, p).await?;
        let state = unit.active_state().await?;
        if state == "active" || state == "reloading" {
            Ok("active")
        } else {
            Ok("inactive")
        }
    }

    async fn list_rules(&self) -> Result<Vec<Rule>, Error> {
        Ok(ReadRuleDir::new()
            .context("Failed to read config directory")?
            .map_while(|e| e.ok())
            .collect())
    }

    async fn update_rule(
        &self,
        #[zbus(header)] hdr: MessageHeader<'_>,
        prev: Rule,
        next: Rule,
    ) -> Result<(), Error> {
        self.check_authorization(&hdr, SCHEDULE_AID).await?;
        let next = RuleJson::from(next);
        write_as_json(&prev.path, &next).context("failed to write")?;
        if prev.path != next.path {
            fs::rename(prev.path, next.path).context("failed to rename")?;
        }
        Ok(())
    }

    async fn delete_rule(
        &self,
        #[zbus(header)] hdr: MessageHeader<'_>,
        rule: Rule,
    ) -> Result<(), Error> {
        self.check_authorization(&hdr, SCHEDULE_AID).await?;
        Ok(fs::remove_file(&rule.path).context("failed to remove")?)
    }

    async fn create_rule(
        &self,
        #[zbus(header)] hdr: MessageHeader<'_>,
        rule: Rule,
    ) -> Result<(), Error> {
        self.check_authorization(&hdr, SCHEDULE_AID).await?;
        let rule = RuleJson::from(rule);
        write_as_json(&rule.path, &rule).context("failed to write")?;
        Ok(())
    }

    async fn run_rule_now(
        &self,
        #[zbus(header)] hdr: MessageHeader<'_>,
        rule: Rule,
    ) -> Result<(), Error> {
        // First, perform PolicyKit authentication synchronously
        self.check_authorization(&hdr, SCHEDULE_AID).await?;
        
        // Debug logging
        eprintln!("DEBUG: run_rule_now called for rule: {}", rule.path.display());
        eprintln!("DEBUG: rule has {} subvolumes", rule.subvolumes.len());
        eprintln!("DEBUG: Authorization successful, starting backup in background");
        
        // Now spawn the backup operation as a background blocking task
        let connection = Some(std::sync::Arc::new(self.conn.clone()));
        let rule_clone = rule.clone();
        tokio::task::spawn_blocking(move || {
            eprintln!("DEBUG: Background backup task started");
            // Execute the rule's snapshot directly with force_run=true to skip power checks
            rule_clone.snapshot_with_connection(true, connection);
            eprintln!("DEBUG: Background backup task completed");
        });
        
        // Return immediately after authentication - the backup runs in background
        eprintln!("DEBUG: run_rule_now returning immediately, backup running in background");
        Ok(())
    }

    /// Signal emitted during backup progress
    #[dbus_interface(signal)]
    async fn backup_progress(
        ctxt: &zbus::SignalContext<'_>,
        rule_uuid: &str,
        run_id: &str,
        current_subvolume_index: u32,
        total_subvolumes: u32,
        current_subvolume: &str,
        current_phase_index: u32,
        total_phases: u32,
        current_phase: &str,
        bytes_transferred: Optional<u64>, // None for non-transfer phases
        total_bytes: Optional<u64>, // None for indeterminate progress
        transfer_rate_mb: Optional<f64>, // None for non-transfer phases
        completed: bool,
    ) -> zbus::Result<()>;

    /// Signal emitted during snapshot deletion progress
    #[dbus_interface(signal)]
    async fn deletion_progress(
        ctxt: &zbus::SignalContext<'_>,
        snapshot_path: &str,
        current_item: u32,
        total_items: u32,
        completed: bool,
        success: bool,
        error_message: &str,
    ) -> zbus::Result<()>;
}
