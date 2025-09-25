use gtk::subclass::prelude::*;
use gtk::{glib, prelude::*, CompositeTemplate};
use gettext::gettext;
use chrono::{DateTime, Local};

use crate::subvolume::{GSubvolume, SnapshotMetadata};

mod imp {
    use glib::object::WeakRef;
    use glib::once_cell::sync::OnceCell;
    use gtk::glib::{once_cell::sync::Lazy, ParamSpec, ParamSpecObject, Value};

    use crate::subvolume::GSubvolume;

    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(resource = "/org/zhangyuannie/butter/ui/snapshot_details_window.ui")]
    pub struct SnapshotDetailsWindow {
        #[template_child]
        pub snapshot_path_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub snapshot_created_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub snapshot_source_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub snapshot_uuid_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub snapshot_run_uuid_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub snapshot_schedule_uuid_label: TemplateChild<gtk::Label>,
        
        #[template_child]
        pub pre_hook_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub pre_hook_executed_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub pre_hook_command_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub pre_hook_exit_code_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub pre_hook_timestamp_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub pre_hook_stdout_textview: TemplateChild<gtk::TextView>,
        #[template_child]
        pub pre_hook_stderr_textview: TemplateChild<gtk::TextView>,
        
        #[template_child]
        pub post_hook_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub post_hook_executed_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub post_hook_command_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub post_hook_exit_code_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub post_hook_timestamp_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub post_hook_stdout_textview: TemplateChild<gtk::TextView>,
        #[template_child]
        pub post_hook_stderr_textview: TemplateChild<gtk::TextView>,

        #[template_child]
        pub no_hooks_section: TemplateChild<adw::PreferencesGroup>,

        pub subvolume: OnceCell<WeakRef<GSubvolume>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SnapshotDetailsWindow {
        const NAME: &'static str = "SnapshotDetailsWindow";
        type Type = super::SnapshotDetailsWindow;
        type ParentType = gtk::Window;

        fn class_init(klass: &mut Self::Class) {
            Self::bind_template(klass);
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SnapshotDetailsWindow {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.setup_ui();
        }

        fn properties() -> &'static [ParamSpec] {
            static PROPERTIES: Lazy<Vec<ParamSpec>> = Lazy::new(|| {
                vec![ParamSpecObject::builder::<GSubvolume>("subvolume")
                    .construct_only()
                    .build()]
            });
            PROPERTIES.as_ref()
        }

        fn set_property(&self, _id: usize, value: &Value, pspec: &ParamSpec) {
            match pspec.name() {
                "subvolume" => {
                    let subvolume = value.get::<GSubvolume>().unwrap();
                    self.subvolume
                        .set(subvolume.downgrade())
                        .unwrap();
                }
                _ => unimplemented!(),
            }
        }
    }
    impl WidgetImpl for SnapshotDetailsWindow {}
    impl WindowImpl for SnapshotDetailsWindow {}
}

glib::wrapper! {
    pub struct SnapshotDetailsWindow(ObjectSubclass<imp::SnapshotDetailsWindow>)
        @extends gtk::Window, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget,
                    gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl SnapshotDetailsWindow {
    pub fn new(subvolume: &GSubvolume) -> Self {
        glib::Object::builder()
            .property("subvolume", subvolume)
            .build()
    }

    fn subvolume(&self) -> GSubvolume {
        self.imp().subvolume.get().unwrap().upgrade().unwrap()
    }

    fn setup_ui(&self) {
        let imp = self.imp();
        let subvolume = self.subvolume();

        // Set basic snapshot information
        imp.snapshot_path_label.set_text(&subvolume.subvol_path().to_string_lossy());
        
        let unix_time = subvolume.created().to_unix();
        if let Some(dt) = DateTime::from_timestamp(unix_time, 0) {
            let local_time = dt.with_timezone(&Local);
            imp.snapshot_created_label.set_text(&local_time.format("%b %d, %Y at %I:%M %p").to_string());
        } else {
            imp.snapshot_created_label.set_text("Unknown");
        }
        
        if let Some(parent) = subvolume.parent() {
            imp.snapshot_source_label.set_text(&parent.subvol_path().to_string_lossy());
        } else {
            imp.snapshot_source_label.set_text(&gettext("Unknown"));
        }
        
        imp.snapshot_uuid_label.set_text(&subvolume.uuid().to_string());

        // Set run UUID and schedule UUID if available
        if let Some(metadata) = subvolume.snapshot_metadata() {
            if let Some(run_uuid) = metadata.run_id {
                imp.snapshot_run_uuid_label.set_text(&run_uuid.to_string());
            } else {
                imp.snapshot_run_uuid_label.set_text(&gettext("Not available"));
            }
            
            if let Some(schedule_uuid) = metadata.schedule_uuid {
                imp.snapshot_schedule_uuid_label.set_text(&schedule_uuid.to_string());
            } else {
                imp.snapshot_schedule_uuid_label.set_text(&gettext("Not available"));
            }
        } else {
            imp.snapshot_run_uuid_label.set_text(&gettext("Not available"));
            imp.snapshot_schedule_uuid_label.set_text(&gettext("Not available"));
        }

        // Get and display hook information
        if let Some(metadata) = subvolume.snapshot_metadata() {
            let has_hooks = self.setup_hook_info(&metadata);
            if has_hooks {
                imp.no_hooks_section.set_visible(false);
            } else {
                imp.pre_hook_section.set_visible(false);
                imp.post_hook_section.set_visible(false);
                imp.no_hooks_section.set_visible(true);
            }
        } else {
            imp.pre_hook_section.set_visible(false);
            imp.post_hook_section.set_visible(false);
            imp.no_hooks_section.set_visible(true);
        }
    }

    fn setup_hook_info(&self, metadata: &SnapshotMetadata) -> bool {
        let imp = self.imp();
        let mut has_hooks = false;

        // Setup pre-hook information
        let pre_hook = &metadata.pre_snapshot_hook;
        if pre_hook.executed {
            has_hooks = true;
            imp.pre_hook_section.set_visible(true);
            imp.pre_hook_executed_label.set_text(&gettext("Yes"));
            
            // Set the command that was executed
            if !pre_hook.command.is_empty() {
                imp.pre_hook_command_label.set_text(&pre_hook.command);
            } else {
                imp.pre_hook_command_label.set_text(&gettext("Unknown"));
            }
            
            if let Some(exit_code) = pre_hook.exit_code {
                imp.pre_hook_exit_code_label.set_text(&exit_code.to_string());
                if exit_code == 0 {
                    imp.pre_hook_exit_code_label.add_css_class("success");
                } else {
                    imp.pre_hook_exit_code_label.add_css_class("error");
                }
            } else {
                imp.pre_hook_exit_code_label.set_text(&gettext("Unknown"));
            }
            
            if let Some(timestamp) = pre_hook.timestamp {
                let local_time = timestamp.with_timezone(&Local);
                imp.pre_hook_timestamp_label.set_text(&local_time.format("%b %d, %Y at %I:%M %p").to_string());
            } else {
                imp.pre_hook_timestamp_label.set_text(&gettext("Unknown"));
            }
            
            let stdout_buffer = imp.pre_hook_stdout_textview.buffer();
            stdout_buffer.set_text(&pre_hook.stdout);
            
            let stderr_buffer = imp.pre_hook_stderr_textview.buffer();
            stderr_buffer.set_text(&pre_hook.stderr);
        } else {
            imp.pre_hook_section.set_visible(false);
        }

        // Setup post-hook information
        let post_hook = &metadata.post_snapshot_hook;
        if post_hook.executed {
            has_hooks = true;
            imp.post_hook_section.set_visible(true);
            imp.post_hook_executed_label.set_text(&gettext("Yes"));
            
            // Set the command that was executed
            if !post_hook.command.is_empty() {
                imp.post_hook_command_label.set_text(&post_hook.command);
            } else {
                imp.post_hook_command_label.set_text(&gettext("Unknown"));
            }
            
            if let Some(exit_code) = post_hook.exit_code {
                imp.post_hook_exit_code_label.set_text(&exit_code.to_string());
                if exit_code == 0 {
                    imp.post_hook_exit_code_label.add_css_class("success");
                } else {
                    imp.post_hook_exit_code_label.add_css_class("error");
                }
            } else {
                imp.post_hook_exit_code_label.set_text(&gettext("Unknown"));
            }
            
            if let Some(timestamp) = post_hook.timestamp {
                let local_time = timestamp.with_timezone(&Local);
                imp.post_hook_timestamp_label.set_text(&local_time.format("%b %d, %Y at %I:%M %p").to_string());
            } else {
                imp.post_hook_timestamp_label.set_text(&gettext("Unknown"));
            }
            
            let stdout_buffer = imp.post_hook_stdout_textview.buffer();
            stdout_buffer.set_text(&post_hook.stdout);
            
            let stderr_buffer = imp.post_hook_stderr_textview.buffer();
            stderr_buffer.set_text(&post_hook.stderr);
        } else {
            imp.post_hook_section.set_visible(false);
        }

        has_hooks
    }
}
