use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gtk::{gio, glib, subclass::prelude::*};
use gtk::prelude::{ListModelExt, Cast};
use gtk::glib::clone::Downgrade;
use uuid::Uuid;

use crate::daemon::proxy::Butter1ProxyBlocking;
use crate::filesystem::{Filesystem, GFilesystem};
use crate::rule::{GRule, Rule};
use crate::subvolume::{GSubvolume, SubvolList};

mod imp {
    use std::cell::RefCell;

    use gtk::{gio, glib, subclass::prelude::*};
    use once_cell::sync::OnceCell;
    use zbus::blocking::Connection;

    use crate::{filesystem::GFilesystem, rule::GRule, subvolume::SubvolList};

    pub struct Store {
        pub conn: OnceCell<Connection>,
        pub model: SubvolList,
        pub filesystems: gio::ListStore,
        pub cur_fs: RefCell<Option<GFilesystem>>,
        pub rules: gio::ListStore,
        pub refresh_timer: RefCell<Option<glib::SourceId>>,
    }

    impl Default for Store {
        fn default() -> Self {
            Self {
                conn: Default::default(),
                model: Default::default(),
                filesystems: gio::ListStore::new::<GFilesystem>(),
                cur_fs: Default::default(),
                rules: gio::ListStore::new::<GRule>(),
                refresh_timer: RefCell::new(None),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Store {
        const NAME: &'static str = "BtrStore";
        type Type = super::Store;
    }

    impl ObjectImpl for Store {
        fn dispose(&self) {
            // Stop the refresh timer when the store is being disposed
            if let Some(timer_id) = self.refresh_timer.take() {
                timer_id.remove();
            }
        }
    }
}

glib::wrapper! {
    pub struct Store(ObjectSubclass<imp::Store>);
}

impl Store {
    pub fn new() -> anyhow::Result<Self> {
        let ret: Self = glib::Object::new();
        ret.imp()
            .conn
            .set(zbus::blocking::Connection::system()?)
            .unwrap();
        ret.refresh_filesystems();
        ret.refresh_subvolumes()?;
        ret.refresh_rules()?;
        ret.start_auto_refresh();
        Ok(ret)
    }

    pub fn model(&self) -> SubvolList {
        self.imp().model.clone()
    }

    fn butterd(&self) -> anyhow::Result<Butter1ProxyBlocking> {
        let butterd = Butter1ProxyBlocking::new(&self.imp().conn.get().unwrap())?;
        Ok(butterd)
    }

    pub fn refresh_subvolumes(&self) -> anyhow::Result<()> {
        if let Some(cur_fs) = self.imp().cur_fs.borrow().as_ref() {
            let new_subvols = self.butterd()?.list_subvolumes(cur_fs.data())?;
            let new_subvols = {
                let mut map: HashMap<Uuid, GSubvolume> = HashMap::with_capacity(new_subvols.len());
                for subvol in new_subvols {
                    map.insert(subvol.uuid, GSubvolume::new(subvol));
                }
                map
            };

            // populate parent now
            for (_, subvol) in &new_subvols {
                if let Some(uuid) = subvol.parent_uuid() {
                    subvol.set_parent(new_subvols.get(&uuid));
                }
            }

            let model = self.model();
            
            // Get current subvolumes to compare
            let current_uuids: std::collections::HashSet<Uuid> = {
                let mut uuids = std::collections::HashSet::new();
                for i in 0..model.n_items() {
                    if let Some(item) = model.item(i) {
                        if let Ok(subvol) = item.downcast::<GSubvolume>() {
                            uuids.insert(subvol.uuid());
                        }
                    }
                }
                uuids
            };
            
            let new_uuids: std::collections::HashSet<Uuid> = new_subvols.keys().cloned().collect();
            
            // Only update if there are actual changes (additions or removals)
            if current_uuids != new_uuids {
                model.clear();
                for (_, subvol) in new_subvols {
                    model.insert(subvol);
                }
            }
        }
        Ok(())
    }

    pub fn refresh_filesystems(&self) {
        let filesystems = self.butterd().unwrap().list_filesystems().unwrap();
        if self.filesystem().is_none() {
            self.set_filesystem(filesystems[0].clone()).unwrap();
        }

        let model = &self.imp().filesystems;
        model.remove_all();
        for fs in filesystems {
            model.append(&GFilesystem::new(fs));
        }
    }

    pub fn filesystems(&self) -> &gio::ListStore {
        &self.imp().filesystems
    }

    pub fn filesystem(&self) -> Option<Uuid> {
        self.imp()
            .cur_fs
            .borrow()
            .as_ref()
            .and_then(|x| Some(x.uuid()))
    }

    pub fn set_filesystem(&self, fs: Filesystem) -> anyhow::Result<()> {
        if let Some(cur_fs) = self.imp().cur_fs.borrow().as_ref() {
            if cur_fs.uuid() == fs.uuid {
                return Ok(());
            }
        }
        self.imp().cur_fs.replace(Some(GFilesystem::new(fs)));
        self.refresh_subvolumes()?;

        Ok(())
    }

    pub fn delete_snapshots(&self, paths: &[PathBuf]) -> anyhow::Result<()> {
        self.butterd()?.delete_subvolumes(paths)?;
        self.refresh_subvolumes()?;
        Ok(())
    }

    pub fn rename_snapshot(&self, before_path: &Path, after_path: &Path) -> anyhow::Result<()> {
        self.butterd()?.move_subvolume(before_path, after_path)?;
        self.refresh_subvolumes()?;
        Ok(())
    }

    pub fn create_snapshot(
        &mut self,
        src: &Path,
        dest: &Path,
        readonly: bool,
    ) -> anyhow::Result<()> {
        self.butterd()?.create_snapshot(&src, &dest, readonly)?;
        self.refresh_subvolumes()?;
        Ok(())
    }

    pub fn is_schedule_enabled(&self) -> bool {
        self.butterd().unwrap().schedule_state().unwrap() == "active"
    }

    pub fn set_is_schedule_enabled(&self, is_enabled: bool) -> anyhow::Result<()> {
        if is_enabled {
            Ok(self.butterd()?.enable_schedule()?)
        } else {
            Ok(self.butterd()?.disable_schedule()?)
        }
    }

    pub fn rule_model(&self) -> &gio::ListStore {
        &self.imp().rules
    }

    pub fn rules(&self) -> &gio::ListStore {
        &self.imp().rules
    }

    pub fn refresh_rules(&self) -> anyhow::Result<()> {
        let mut rules = self.butterd()?.list_rules()?;
        rules.sort_by(|a, b| a.path.cmp(&b.path));
        let model = self.rule_model();
        model.remove_all();
        for rule in rules {
            model.append(&GRule::new(rule));
        }
        Ok(())
    }

    pub fn delete_rule(&self, rule: &Rule) -> anyhow::Result<()> {
        self.butterd()?.delete_rule(rule)?;
        self.refresh_rules()?;
        Ok(())
    }

    pub fn create_rule(&self, rule: &Rule) -> anyhow::Result<()> {
        self.butterd()?.create_rule(rule)?;
        self.refresh_rules()?;
        Ok(())
    }

    pub fn update_rule(&self, prev: &Rule, next: &Rule) -> anyhow::Result<()> {
        self.butterd()?.update_rule(prev, next)?;
        self.refresh_rules()?;
        Ok(())
    }

    pub fn run_rule_now(&self, rule: &Rule) -> anyhow::Result<()> {
        self.butterd()?.run_rule_now(rule)?;
        Ok(())
    }

    pub async fn run_rule_now_async(&self, rule: &Rule) -> anyhow::Result<()> {
        // Create a new async connection for this operation
        let conn = zbus::Connection::system().await?;
        let butterd = crate::daemon::proxy::Butter1Proxy::new(&conn).await?;
        butterd.run_rule_now(rule).await?;
        Ok(())
    }

    /// Start auto-refresh timer that updates subvolumes every second
    pub fn start_auto_refresh(&self) {
        let store_weak = self.downgrade();
        let timer_id = glib::timeout_add_seconds_local(1, move || {
            if let Some(store) = store_weak.upgrade() {
                // Silently refresh subvolumes - don't propagate errors to avoid disrupting the UI
                let _ = store.refresh_subvolumes();
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
        
        // Store the timer ID so we can cancel it later
        self.imp().refresh_timer.replace(Some(timer_id));
    }

    /// Stop the auto-refresh timer
    pub fn stop_auto_refresh(&self) {
        if let Some(timer_id) = self.imp().refresh_timer.take() {
            timer_id.remove();
        }
    }
}
