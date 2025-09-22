use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib, CompositeTemplate};
use futures_util::StreamExt;

use crate::{rule::{GRule, Rule}, ui::{prelude::*, store::Store}};

use super::{ScheduleRuleEditDialog, ScheduleRuleRow};

mod imp {
    use glib::once_cell::sync::{Lazy, OnceCell};
    use gtk::glib::{ParamSpec, Value};

    use crate::{rule::GRule, ui::prelude::*};

    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(resource = "/org/zhangyuannie/butter/ui/schedule_view.ui")]
    pub struct ScheduleView {
        #[template_child]
        pub rule_list: TemplateChild<gtk::ListBox>,
        pub store: OnceCell<Store>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ScheduleView {
        const NAME: &'static str = "ScheduleView";
        type ParentType = adw::Bin;
        type Type = super::ScheduleView;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_instance_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ScheduleView {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: Lazy<Vec<ParamSpec>> = Lazy::new(|| {
                vec![glib::ParamSpecObject::builder::<Store>("store")
                    .construct_only()
                    .build()]
            });
            PROPERTIES.as_ref()
        }

        fn set_property(&self, _id: usize, value: &Value, pspec: &ParamSpec) {
            match pspec.name() {
                "store" => self.store.set(value.get().unwrap()).unwrap(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            self.rule_list.bind_model(
                Some(self.store.get().unwrap().rule_model()),
                glib::clone!(@weak obj => @default-panic, move |schedule| {
                    let schedule = schedule.downcast_ref::<GRule>().unwrap();
                    let row = ScheduleRuleRow::new(schedule);
                    row.connect_activated(glib::clone!(@weak obj => move |row| {
                        obj.show_edit_dialog(row.imp().rule.get());
                    }));
                    row.switch().connect_state_set(glib::clone!(@weak obj, @weak row => @default-return glib::Propagation::Stop, move |switch, state| {
                        let store = obj.imp().store.get().unwrap();
                        let rule = row.imp().rule.get().unwrap();
                        let mut new_rule = rule.inner().clone();
                        new_rule.is_enabled = state;
                        if let Err(error) = store.update_rule(rule.inner(), &new_rule) {
                            obj.alert(&error.to_string());
                        } else {
                            switch.set_state(state);
                        }
                        glib::Propagation::Stop
                    }));

                    row.connect_run_action(glib::clone!(@weak obj => move |row| {
                        obj.show_run_confirmation(row.imp().rule.get().unwrap());
                    }));

                    row.connect_delete_action(glib::clone!(@weak obj => move |row| {
                        obj.show_delete_confirmation(row.imp().rule.get().unwrap());
                    }));

                    row.upcast()
                }),
            );
        }
    }
    impl WidgetImpl for ScheduleView {}
    impl BinImpl for ScheduleView {}
}

glib::wrapper! {
    pub struct ScheduleView(ObjectSubclass<imp::ScheduleView>)
        @extends gtk::Widget, adw::Bin,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

#[gtk::template_callbacks]
impl ScheduleView {
    pub fn new(store: &Store) -> Self {
        glib::Object::builder().property("store", store).build()
    }

    pub fn show_edit_dialog(&self, schedule: Option<&GRule>) {
        let win = self.root().and_then(|w| w.downcast::<gtk::Window>().ok());
        let dialog = ScheduleRuleEditDialog::new(self.imp().store.get().unwrap(), schedule);
        dialog.set_transient_for(win.as_ref());
        dialog.set_visible(true);
    }

    #[template_callback]
    pub fn on_add_button_clicked(&self) {
        self.show_edit_dialog(None);
    }

    pub fn show_run_confirmation(&self, rule: &GRule) {
        let win = self.root().and_then(|w| w.downcast::<gtk::Window>().ok());
        let dialog = adw::MessageDialog::builder()
            .transient_for(win.as_ref().unwrap())
            .heading("Run Schedule Now")
            .body(&format!("Are you sure you want to run the schedule '{}' immediately?", rule.name()))
            .build();
        
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("run", "Run Now");
        dialog.set_response_appearance("run", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("run"));
        dialog.set_close_response("cancel");

        dialog.connect_response(None, glib::clone!(@weak self as obj, @weak rule => move |_, response| {
            if response == "run" {
                // Use the Store's method which properly handles PolicyKit authentication
                // but listen for completion signals to provide feedback
                let store = obj.imp().store.get().unwrap().clone(); 
                let rule_inner = rule.inner().clone();
                let rule_inner_for_signal = rule_inner.clone();
                
                // Start listening for completion signals first
                glib::spawn_future_local(glib::clone!(@weak obj => async move {
                    // Listen for backup completion signal
                    if let Err(e) = Self::listen_for_backup_completion(&obj, &rule_inner_for_signal).await {
                        eprintln!("Error listening for backup completion: {}", e);
                    }
                }));
                
                // Small delay to let the dialog close, then call the Store method
                glib::timeout_add_local_once(std::time::Duration::from_millis(100), move || {
                    // This should trigger PolicyKit authentication and return quickly now
                    match store.run_rule_now(&rule_inner) {
                        Ok(_) => {
                            obj.alert("Backup started successfully");
                        }
                        Err(error) => {
                            obj.alert(&format!("Failed to start backup: {}", error));
                        }
                    }
                });
            }
        }));

        dialog.set_visible(true);
    }

    pub fn show_delete_confirmation(&self, rule: &GRule) {
        let win = self.root().and_then(|w| w.downcast::<gtk::Window>().ok());
        let dialog = adw::MessageDialog::builder()
            .transient_for(win.as_ref().unwrap())
            .heading("Delete Schedule")
            .body(&format!("Are you sure you want to delete the schedule '{}'? This action cannot be undone.", rule.name()))
            .build();
        
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");

        dialog.connect_response(None, glib::clone!(@weak self as obj, @weak rule => move |_, response| {
            if response == "delete" {
                let store = obj.imp().store.get().unwrap();
                if let Err(error) = store.delete_rule(rule.inner()) {
                    obj.alert(&error.to_string());
                }
            }
        }));

        dialog.set_visible(true);
    }

    async fn listen_for_backup_completion(obj: &ScheduleView, _rule: &Rule) -> anyhow::Result<()> {
        use futures_util::StreamExt;
        
        // Create async D-Bus connection for listening to signals only
        let conn = zbus::Connection::system().await?;
        let butterd = crate::daemon::proxy::Butter1Proxy::new(&conn).await?;
        
        // Subscribe to backup progress signals
        let mut signal_stream = butterd.receive_backup_progress().await?;
        
        // Listen for progress signals with a timeout
        let timeout = std::time::Duration::from_secs(300); // 5 minute timeout
        let deadline = tokio::time::Instant::now() + timeout;
        
        while tokio::time::Instant::now() < deadline {
            tokio::select! {
                signal_opt = signal_stream.next() => {
                    if let Some(signal) = signal_opt {
                        let args = signal.args()?;
                        if args.completed {
                            obj.alert("Backup completed successfully! ✓");
                            return Ok(());
                        }
                        // Could show progress updates here if desired
                    }
                }
                _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {
                    // Continue waiting
                }
            }
        }
        
        // Timeout reached
        obj.alert("Backup timeout - check system logs for status");
        Ok(())
    }
}
