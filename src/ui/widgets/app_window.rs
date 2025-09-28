use crate::ui::application::Application;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gio, glib};

use super::{AppHeaderBar, GroupedSnapshotView, ScheduleView, SelectionBar};

mod imp {
    use super::*;
    use adw::subclass::prelude::*;
    use gtk::{gio, glib, CompositeTemplate};

    use crate::config::APP_ID;

    #[derive(CompositeTemplate)]
    #[template(resource = "/org/zhangyuannie/butter/ui/app_window.ui")]
    pub struct AppWindow {
        #[template_child]
        pub toast_overlay: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub content_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub view_stack: TemplateChild<adw::ViewStack>,
        #[template_child]
        pub switcher_bar: TemplateChild<adw::ViewSwitcherBar>,
        #[template_child]
        pub header_bar: TemplateChild<AppHeaderBar>,
        #[template_child]
        pub selection_bar: TemplateChild<SelectionBar>,
        pub settings: gio::Settings,
    }

    impl Default for AppWindow {
        fn default() -> Self {
            Self {
                toast_overlay: TemplateChild::default(),
                content_box: TemplateChild::default(),
                view_stack: TemplateChild::default(),
                switcher_bar: TemplateChild::default(),
                header_bar: TemplateChild::default(),
                selection_bar: TemplateChild::default(),
                settings: gio::Settings::new(APP_ID),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AppWindow {
        const NAME: &'static str = "AppWindow";
        type Type = super::AppWindow;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            Self::bind_template(klass);
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for AppWindow {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.load_window_state();

            let new_action = gio::SimpleAction::new("new", None);

            let win = obj.clone();
            new_action.connect_activate(move |_, _| {
                let imp = win.imp();
                let cur_view = imp.view_stack.visible_child_name().unwrap();
                if cur_view == "snapshot" {
                    let view = win.snapshot_view();
                    view.present_creation_window();
                } else if cur_view == "schedule" {
                    let view = win.schedule_view();
                    view.show_edit_dialog(None);
                }
            });

            obj.add_action(&new_action);

            // Selection mode actions
            let exit_selection_action = gio::SimpleAction::new("exit-selection-mode", None);
            let win_clone = obj.clone();
            exit_selection_action.connect_activate(move |_, _| {
                let view = win_clone.snapshot_view();
                view.exit_selection_mode();
            });
            obj.add_action(&exit_selection_action);

            let select_all_action = gio::SimpleAction::new("select-all", None);
            let win_clone = obj.clone();
            select_all_action.connect_activate(move |_, _| {
                let view = win_clone.snapshot_view();
                view.select_all();
            });
            obj.add_action(&select_all_action);

            let unselect_all_action = gio::SimpleAction::new("unselect-all", None);
            let win_clone = obj.clone();
            unselect_all_action.connect_activate(move |_, _| {
                let view = win_clone.snapshot_view();
                view.clear_all_selection();
            });
            obj.add_action(&unselect_all_action);

            let delete_selected_action = gio::SimpleAction::new("delete-selected", None);
            let win_clone = obj.clone();
            delete_selected_action.connect_activate(move |_, _| {
                let view = win_clone.snapshot_view();
                view.delete_selected();
            });
            obj.add_action(&delete_selected_action);

            let header_bar = self.header_bar.get();
            let selection_bar = self.selection_bar.get();
            let obj_weak = self.obj().downgrade();
            self.view_stack.connect_visible_child_name_notify(
                glib::clone!(@weak header_bar, @weak selection_bar => move |vs| {
                    if let Some(view) = vs.visible_child_name() {
                        match view.as_str() {
                            "snapshot" => {
                                header_bar.set_property("title-start", "add");
                                header_bar.set_property("title-end", "fs");
                                // Check if selection mode is active and restore selection bar if needed
                                if let Some(window) = obj_weak.upgrade() {
                                    let snapshot_view = window.snapshot_view();
                                    if snapshot_view.is_selection_mode() {
                                        selection_bar.set_visible(true);
                                        // Update the selection bar with current selection state
                                        let selected_count = snapshot_view.selected_snapshots_count();
                                        window.update_selection_count(selected_count);
                                        window.update_selection_actions(snapshot_view.has_selection());
                                    }
                                }
                            }
                            "schedule" => {
                                header_bar.set_property("title-start", "add");
                                header_bar.set_property("title-end", "switch");
                                // Always hide selection bar in schedule view
                                selection_bar.set_visible(false);
                            }
                            _ => unimplemented!(),
                        }
                    }
                }),
            );
        }
    }
    impl WidgetImpl for AppWindow {}
    impl WindowImpl for AppWindow {
        fn close_request(&self) -> glib::Propagation {
            let window = self.obj();
            if let Err(err) = window.save_window_state() {
                println!("Failed to save window state, {}", &err);
            }
            
            // Quit the application when the window is closed
            // Since this is likely the only window in the app, we can safely quit
            if let Some(app) = window.application() {
                if let Some(app) = app.downcast_ref::<Application>() {
                    app.quit();
                }
            }
            
            self.parent_close_request()
        }
    }
    impl ApplicationWindowImpl for AppWindow {}
    impl AdwApplicationWindowImpl for AppWindow {}
}

glib::wrapper! {
    pub struct AppWindow(ObjectSubclass<imp::AppWindow>)
        @extends adw::ApplicationWindow,gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl AppWindow {
    pub fn new(app: &Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    pub fn toast_overlay(&self) -> adw::ToastOverlay {
        self.imp().toast_overlay.get()
    }

    pub fn content_box(&self) -> gtk::Box {
        self.imp().content_box.get()
    }

    pub fn view_stack(&self) -> adw::ViewStack {
        self.imp().view_stack.get()
    }

    pub fn snapshot_view(&self) -> GroupedSnapshotView {
        self.view_stack()
            .child_by_name("snapshot")
            .unwrap()
            .downcast()
            .unwrap()
    }

    pub fn schedule_view(&self) -> ScheduleView {
        self.view_stack()
            .child_by_name("schedule")
            .unwrap()
            .downcast()
            .unwrap()
    }

    pub fn switcher_bar(&self) -> adw::ViewSwitcherBar {
        self.imp().switcher_bar.get()
    }

    pub fn header_bar(&self) -> AppHeaderBar {
        self.imp().header_bar.get()
    }

    pub fn selection_bar(&self) -> SelectionBar {
        self.imp().selection_bar.get()
    }

    /// Enter selection mode, showing the selection bar (only if on snapshot view)
    pub fn enter_selection_mode(&self) {
        // Only show selection bar if we're currently on the snapshot view
        if let Some(current_view) = self.view_stack().visible_child_name() {
            if current_view == "snapshot" {
                self.selection_bar().set_visible(true);
                // Get the total count from the snapshot view
                let view = self.snapshot_view();
                let total_count = view.total_snapshots_count();
                self.selection_bar().update_selection_count(0, total_count);
                self.selection_bar().update_selection_actions(false);
            }
        }
    }

    /// Exit selection mode, hiding the selection bar
    pub fn exit_selection_mode(&self) {
        self.selection_bar().set_visible(false);
    }

    /// Update the selection count display in the selection bar (only if on snapshot view)
    pub fn update_selection_count(&self, selected_count: usize) {
        // Only update if we're currently on the snapshot view
        if let Some(current_view) = self.view_stack().visible_child_name() {
            if current_view == "snapshot" {
                let total_count = self.snapshot_view().total_snapshots_count();
                self.selection_bar().update_selection_count(selected_count, total_count);
            }
        }
    }

    /// Update the state of selection mode action buttons (only if on snapshot view)
    pub fn update_selection_actions(&self, has_selection: bool) {
        // Only update if we're currently on the snapshot view
        if let Some(current_view) = self.view_stack().visible_child_name() {
            if current_view == "snapshot" {
                self.selection_bar().update_selection_actions(has_selection);
            }
        }
    }

    fn save_window_state(&self) -> Result<(), glib::BoolError> {
        let imp = self.imp();

        let size = self.default_size();
        imp.settings.set("window-size", &size)?;

        imp.settings
            .set_boolean("window-is-maximized", self.is_maximized())?;

        Ok(())
    }

    fn load_window_state(&self) {
        let imp = self.imp();

        let (width, height) = imp.settings.get("window-size");
        self.set_default_size(width, height);

        let is_maximized = imp.settings.boolean("window-is-maximized");

        if is_maximized {
            self.maximize();
        }
    }
}
