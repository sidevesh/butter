use adw::subclass::prelude::*;
use chrono::{DateTime, Utc};
use gettext::gettext;
use gtk::{glib, gio};
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

use crate::{
    rule::GRule,
    subvolume::GSubvolume,
    ui::{
        prelude::*,
        store::Store,
        widgets::{AppWindow, SnapshotCreationWindow},
    },
};

// Represents a group of snapshots created in the same run
#[derive(Debug, Clone)]
pub struct SnapshotRun {
    pub run_id: Uuid,
    pub snapshots: Vec<GSubvolume>,
    pub created_at: DateTime<Utc>,
}

// Represents a schedule and all its runs
#[derive(Debug, Clone)]
pub struct ScheduleGroup {
    pub schedule_uuid: Uuid,
    pub schedule_name: String,
    pub runs: Vec<SnapshotRun>,
}

mod imp {
    use adw::subclass::prelude::*;
    use glib::object::WeakRef;
    use glib::once_cell::sync::OnceCell;
    use gtk::{
        glib::{self, once_cell::sync::Lazy, ParamSpec, ParamSpecObject, Value},
        prelude::*,
        CompositeTemplate, gio,
    };
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::path::PathBuf;

    use crate::ui::store::Store;

    #[derive(CompositeTemplate, Default)]
    #[template(resource = "/org/zhangyuannie/butter/ui/grouped_snapshot_view.ui")]
    pub struct GroupedSnapshotView {
        #[template_child]
        pub main_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub scrolled_window: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub content_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub empty_state: TemplateChild<adw::StatusPage>,
        
        pub store: OnceCell<WeakRef<Store>>,
        pub groups: RefCell<Vec<super::ScheduleGroup>>,
        pub selected_snapshots: RefCell<HashSet<PathBuf>>,
        pub actions: gio::SimpleActionGroup,
        pub selection_mode: RefCell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GroupedSnapshotView {
        const NAME: &'static str = "GroupedSnapshotView";
        type ParentType = adw::Bin;
        type Type = super::GroupedSnapshotView;

        fn class_init(klass: &mut Self::Class) {
            Self::bind_template(klass);
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for GroupedSnapshotView {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.setup_empty_state();
            obj.setup_actions();
            obj.setup_auto_refresh();
            obj.refresh_groups();
        }

        fn properties() -> &'static [ParamSpec] {
            static PROPERTIES: Lazy<Vec<ParamSpec>> = Lazy::new(|| {
                vec![ParamSpecObject::builder::<Store>("store")
                    .construct_only()
                    .build()]
            });
            PROPERTIES.as_ref()
        }

        fn set_property(&self, _id: usize, value: &Value, pspec: &ParamSpec) {
            match pspec.name() {
                "store" => self
                    .store
                    .set(value.get::<Store>().unwrap().downgrade())
                    .unwrap(),
                _ => unimplemented!(),
            }
        }
    }
    
    impl WidgetImpl for GroupedSnapshotView {}
    impl BinImpl for GroupedSnapshotView {}

    impl GroupedSnapshotView {
        pub fn store(&self) -> Store {
            self.store.get().unwrap().upgrade().unwrap()
        }
    }
}

glib::wrapper! {
    pub struct GroupedSnapshotView(ObjectSubclass<imp::GroupedSnapshotView>)
        @extends gtk::Widget, adw::Bin,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl GroupedSnapshotView {
    pub fn new(store: &Store) -> Self {
        glib::Object::builder().property("store", store).build()
    }

    fn store(&self) -> Store {
        self.imp().store()
    }

    pub fn selected_snapshots_count(&self) -> usize {
        self.imp().selected_snapshots.borrow().len()
    }

    pub fn has_selection(&self) -> bool {
        !self.imp().selected_snapshots.borrow().is_empty()
    }

    pub fn is_selection_mode(&self) -> bool {
        *self.imp().selection_mode.borrow()
    }

    pub fn total_snapshots_count(&self) -> usize {
        // Count only selectable snapshots (those with parent_uuid)
        let store = self.store();
        let mut count = 0;
        
        for i in 0..store.model().n_items() {
            if let Some(subvolume) = store.model().item(i).and_then(|s| s.downcast::<GSubvolume>().ok()) {
                if subvolume.parent_uuid().is_some() {
                    count += 1;
                }
            }
        }
        
        count
    }

    pub fn delete_selected(&self) {
        self.delete_selected_snapshots();
    }

    pub fn clear_all_selection(&self) {
        self.clear_selection();
    }

    pub fn select_all(&self) {
        self.select_all_snapshots();
    }

    pub fn toggle_selection_mode_action(&self) {
        self.toggle_selection_mode();
    }

    pub fn present_creation_window(&self) {
        let win = SnapshotCreationWindow::new(&self.store());
        let app_win = self.root().and_then(|w| w.downcast::<gtk::Window>().ok());
        win.set_transient_for(app_win.as_ref());
        win.set_modal(true);
        win.present();
    }

    fn setup_empty_state(&self) {
        let imp = self.imp();
        imp.empty_state.set_title(&gettext("No Snapshots"));
        imp.empty_state.set_description(Some(&gettext("Snapshots created by schedules will appear here.")));
        imp.empty_state.set_icon_name(Some("drive-harddisk-symbolic"));
    }

    fn setup_actions(&self) {
        let imp = self.imp();

        // Toggle selection mode action
        let toggle_selection_action = gio::SimpleAction::new("toggle-selection-mode", None);
        toggle_selection_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.toggle_selection_mode();
        }));

        // Delete selected action
        let delete_selected_action = gio::SimpleAction::new("delete-selected", None);
        delete_selected_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.delete_selected_snapshots();
        }));

        // Clear selection action
        let clear_selection_action = gio::SimpleAction::new("clear-selection", None);
        clear_selection_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.clear_selection();
        }));

        // Select all action
        let select_all_action = gio::SimpleAction::new("select-all", None);
        select_all_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.select_all_snapshots();
        }));

        imp.actions.add_action(&toggle_selection_action);
        imp.actions.add_action(&delete_selected_action);
        imp.actions.add_action(&clear_selection_action);
        imp.actions.add_action(&select_all_action);

        self.insert_action_group("view", Some(&imp.actions));

        // Initially disable delete action
        delete_selected_action.set_enabled(false);
    }

    fn setup_auto_refresh(&self) {
        let store = self.imp().store();
        
        // Listen to changes in the subvolume model
        store.model().connect_items_changed(glib::clone!(@weak self as view => move |_, _, _, _| {
            view.refresh_groups();
        }));
        
        // Listen to changes in the rules model
        store.rules().connect_items_changed(glib::clone!(@weak self as view => move |_, _, _, _| {
            view.refresh_groups();
        }));
    }

    pub fn refresh_groups(&self) {
        let imp = self.imp();
        let store = self.imp().store();
        
        // Save current scroll position before clearing content
        let vadj = imp.scrolled_window.vadjustment();
        let saved_scroll_position = vadj.value();
        
        // Clear existing content
        while let Some(child) = imp.content_box.first_child() {
            imp.content_box.remove(&child);
        }
        
        // Get all snapshots with metadata
        let mut snapshot_groups: HashMap<Uuid, HashMap<Uuid, Vec<GSubvolume>>> = HashMap::new();
        let mut schedule_names: HashMap<Uuid, String> = HashMap::new();
        let mut schedule_subvolume_order: HashMap<Uuid, HashMap<PathBuf, usize>> = HashMap::new();
        
        // Build schedule names map and subvolume order from rules
        for i in 0..store.rules().n_items() {
            if let Some(rule) = store.rules().item(i).and_then(|r| r.downcast::<GRule>().ok()) {
                let schedule_name = rule.inner().path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Unknown Schedule")
                    .to_string();
                schedule_names.insert(rule.inner().uuid, schedule_name);
                
                // Build subvolume order mapping for this schedule
                let mut subvol_order = HashMap::new();
                for (index, rule_subvol) in rule.inner().subvolumes.iter().enumerate() {
                    subvol_order.insert(rule_subvol.path.clone(), index);
                }
                schedule_subvolume_order.insert(rule.inner().uuid, subvol_order);
            }
        }
        
        // Group snapshots by schedule_uuid and run_id, and collect unscheduled snapshots
        let mut unscheduled_snapshots: Vec<GSubvolume> = Vec::new();
        
        for i in 0..store.model().n_items() {
            if let Some(subvolume) = store.model().item(i).and_then(|s| s.downcast::<GSubvolume>().ok()) {
                // Only include actual snapshots (those with a parent_uuid)
                // Skip root subvolumes that aren't snapshots of anything
                if subvolume.parent_uuid().is_none() {
                    continue;
                }
                
                if let Some(metadata) = subvolume.snapshot_metadata() {
                    if let (Some(schedule_uuid), Some(run_id)) = (metadata.schedule_uuid, metadata.run_id) {
                        snapshot_groups
                            .entry(schedule_uuid)
                            .or_insert_with(HashMap::new)
                            .entry(run_id)
                            .or_insert_with(Vec::new)
                            .push(subvolume);
                    } else {
                        // Snapshot has metadata but no schedule info - it's unscheduled
                        unscheduled_snapshots.push(subvolume);
                    }
                } else {
                    // Snapshot has no metadata - it's unscheduled
                    unscheduled_snapshots.push(subvolume);
                }
            }
        }
        
        // Convert to our struct format and sort
        let mut groups: Vec<ScheduleGroup> = snapshot_groups
            .into_iter()
            .map(|(schedule_uuid, runs_map)| {
                let schedule_name = schedule_names
                    .get(&schedule_uuid)
                    .cloned()
                    .unwrap_or_else(|| format!("Schedule {}", schedule_uuid));
                
                let mut runs: Vec<SnapshotRun> = runs_map
                    .into_iter()
                    .map(|(run_id, mut snapshots)| {
                        // Use the earliest creation time among snapshots in this run
                        // Convert glib::DateTime to chrono::DateTime<Utc>
                        let created_at = snapshots
                            .iter()
                            .filter_map(|s| {
                                let glib_dt = s.created();
                                // Convert from glib DateTime to chrono DateTime
                                let unix_time = glib_dt.to_unix();
                                chrono::DateTime::from_timestamp(unix_time, 0)
                            })
                            .min()
                            .unwrap_or_else(Utc::now);
                        
                        // Sort snapshots within this run by the order they appear in the schedule's subvolumes list
                        if let Some(subvol_order) = schedule_subvolume_order.get(&schedule_uuid) {
                            snapshots.sort_by(|a, b| {
                                let a_order = a.parent()
                                    .and_then(|p| {
                                        // Use mount path instead of subvolume path for comparison
                                        let mount_path = p.mount_path()
                                            .map(|mp| mp.to_path_buf())
                                            .unwrap_or_else(|| p.subvol_path().to_path_buf());
                                        subvol_order.get(&mount_path)
                                    })
                                    .unwrap_or(&usize::MAX);
                                let b_order = b.parent()
                                    .and_then(|p| {
                                        // Use mount path instead of subvolume path for comparison
                                        let mount_path = p.mount_path()
                                            .map(|mp| mp.to_path_buf())
                                            .unwrap_or_else(|| p.subvol_path().to_path_buf());
                                        subvol_order.get(&mount_path)
                                    })
                                    .unwrap_or(&usize::MAX);
                                a_order.cmp(b_order)
                            });
                        }
                        
                        SnapshotRun {
                            run_id,
                            snapshots,
                            created_at,
                        }
                    })
                    .collect();
                
                // Sort runs by creation time (newest first)
                runs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
                
                ScheduleGroup {
                    schedule_uuid,
                    schedule_name,
                    runs,
                }
            })
            .collect();
        
        // Sort schedules by name
        groups.sort_by(|a, b| a.schedule_name.cmp(&b.schedule_name));
        
        // Store groups
        imp.groups.replace(groups.clone());
        
        // Show empty state if no groups and no unscheduled snapshots
        if groups.is_empty() && unscheduled_snapshots.is_empty() {
            imp.main_stack.set_visible_child(&*imp.empty_state);
            return;
        }
        
        // Build UI for scheduled groups
        for group in groups {
            let schedule_box = self.create_schedule_group_widget(&group);
            imp.content_box.append(&schedule_box);
        }
        
        // Add unscheduled snapshots section if there are any
        if !unscheduled_snapshots.is_empty() {
            // Sort unscheduled snapshots by creation time (newest first)
            unscheduled_snapshots.sort_by(|a, b| {
                let a_time = a.created().to_unix();
                let b_time = b.created().to_unix();
                b_time.cmp(&a_time)
            });
            
            let unscheduled_section = self.create_unscheduled_section(&unscheduled_snapshots);
            imp.content_box.append(&unscheduled_section);
        }
        
        imp.main_stack.set_visible_child(&*imp.scrolled_window);
        
        // Restore scroll position after the UI is rebuilt
        // Use glib::idle_add_local to ensure the scroll position is set after the UI is fully rendered
        glib::idle_add_local_once(move || {
            vadj.set_value(saved_scroll_position);
        });
    }

    fn toggle_snapshot_selection(&self, snapshot: &GSubvolume) {
        let imp = self.imp();
        if let Some(mount_path) = snapshot.mount_path() {
            let path = mount_path.to_path_buf();
            let mut selected = imp.selected_snapshots.borrow_mut();
            
            if selected.contains(&path) {
                selected.remove(&path);
            } else {
                selected.insert(path);
            }
            
            drop(selected);
            self.update_selection_ui();
        }
    }

    fn is_in_selection_mode(&self) -> bool {
        *self.imp().selection_mode.borrow()
    }

    fn toggle_selection_mode(&self) {
        let imp = self.imp();
        let current_mode = *imp.selection_mode.borrow();
        
        if current_mode {
            // Exit selection mode
            imp.selection_mode.replace(false);
            imp.selected_snapshots.borrow_mut().clear();
            
            // Update selection bar
            if let Some(window) = self.root().and_then(|w| w.downcast::<AppWindow>().ok()) {
                window.exit_selection_mode();
            }
        } else {
            // Enter selection mode
            imp.selection_mode.replace(true);
            
            // Update selection bar
            if let Some(window) = self.root().and_then(|w| w.downcast::<AppWindow>().ok()) {
                window.enter_selection_mode();
            }
        }
        
        self.update_selection_ui();
    }

    pub fn enter_selection_mode(&self) {
        if !self.is_selection_mode() {
            self.toggle_selection_mode();
        }
    }

    pub fn exit_selection_mode(&self) {
        if self.is_selection_mode() {
            self.toggle_selection_mode();
        }
    }

    fn is_snapshot_selected(&self, snapshot: &GSubvolume) -> bool {
        if let Some(mount_path) = snapshot.mount_path() {
            self.imp().selected_snapshots.borrow().contains(&mount_path.to_path_buf())
        } else {
            false
        }
    }

    fn update_selection_ui(&self) {
        self.update_selection_ui_with_refresh(true);
    }

    fn update_selection_ui_with_refresh(&self, should_refresh: bool) {
        let imp = self.imp();
        let selected_count = imp.selected_snapshots.borrow().len();
        
        // Update delete action availability
        if let Some(delete_action) = imp.actions.lookup_action("delete-selected") {
            delete_action.downcast_ref::<gio::SimpleAction>().unwrap().set_enabled(selected_count > 0);
        }
        
        // Update selection bar if in selection mode
        if self.is_selection_mode() {
            if let Some(window) = self.root().and_then(|w| w.downcast::<AppWindow>().ok()) {
                window.update_selection_count(selected_count);
                window.update_selection_actions(selected_count > 0);
            }
        }
        
        // Refresh the UI to update card appearances (only if requested)
        if should_refresh {
            self.refresh_groups();
        }
    }

    fn clear_selection(&self) {
        self.imp().selected_snapshots.borrow_mut().clear();
        self.update_selection_ui();
    }

    fn select_all_snapshots(&self) {
        let imp = self.imp();
        let store = imp.store();
        let mut selected = imp.selected_snapshots.borrow_mut();
        
        // Add all snapshots to selection
        for i in 0..store.model().n_items() {
            if let Some(subvolume) = store.model().item(i).and_then(|s| s.downcast::<GSubvolume>().ok()) {
                if subvolume.parent_uuid().is_some() {
                    if let Some(mount_path) = subvolume.mount_path() {
                        selected.insert(mount_path.to_path_buf());
                    }
                }
            }
        }
        
        drop(selected);
        self.update_selection_ui();
    }

    fn delete_selected_snapshots(&self) {
        let imp = self.imp();
        let selected_paths: Vec<PathBuf> = imp.selected_snapshots.borrow().iter().cloned().collect();
        
        if !selected_paths.is_empty() {
            let store = imp.store();
            if let Err(e) = store.delete_snapshots(&selected_paths) {
                eprintln!("Failed to delete selected snapshots: {}", e);
            } else {
                // Clear selection after successful deletion initiation
                imp.selected_snapshots.borrow_mut().clear();
                
                // Update selection UI without triggering a full refresh
                // The daemon's deletion progress signals will handle the UI refresh when deletion is complete
                self.update_selection_ui_with_refresh(false);
            }
        }
    }
    
    fn create_schedule_group_widget(&self, group: &ScheduleGroup) -> gtk::Widget {
        let main_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        
        // Create the header with line and arrow
        let header_button = gtk::Button::new();
        header_button.add_css_class("flat");
        header_button.set_hexpand(true);
        
        let header_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        header_box.set_margin_top(12);
        header_box.set_margin_bottom(12);
        header_box.set_margin_start(12);
        header_box.set_margin_end(12);
        
        // Title label
        let title_label = gtk::Label::new(Some(&group.schedule_name));
        title_label.set_halign(gtk::Align::Start);
        title_label.add_css_class("title-3");
        
        // Separator line
        let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        separator.set_hexpand(true);
        separator.set_valign(gtk::Align::Center);
        separator.set_margin_start(12);
        separator.set_margin_end(12);
        
        // Arrow icon
        let arrow_icon = gtk::Image::from_icon_name("pan-down-symbolic");
        arrow_icon.set_valign(gtk::Align::Center);
        
        header_box.append(&title_label);
        header_box.append(&separator);
        header_box.append(&arrow_icon);
        
        header_button.set_child(Some(&header_box));
        
        // Content box for runs (initially visible)
        let content_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content_box.set_margin_top(12);
        content_box.set_margin_bottom(24);
        
        // Add runs to content box
        for run in &group.runs {
            let run_widget = self.create_run_widget(run);
            content_box.append(&run_widget);
        }
        
        // Track expanded state
        let expanded = std::rc::Rc::new(std::cell::Cell::new(true));
        
        // Connect click handler for toggle
        let content_box_weak = glib::object::ObjectExt::downgrade(&content_box);
        let arrow_icon_weak = glib::object::ObjectExt::downgrade(&arrow_icon);
        let expanded_clone = expanded.clone();
        header_button.connect_clicked(move |_| {
            if let (Some(content_box), Some(arrow_icon)) = (content_box_weak.upgrade(), arrow_icon_weak.upgrade()) {
                let is_expanded = expanded_clone.get();
                content_box.set_visible(!is_expanded);
                expanded_clone.set(!is_expanded);
                
                // Update arrow direction
                let icon_name = if is_expanded {
                    "pan-end-symbolic"
                } else {
                    "pan-down-symbolic"
                };
                arrow_icon.set_from_icon_name(Some(icon_name));
            }
        });
        
        main_box.append(&header_button);
        main_box.append(&content_box);
        
        main_box.upcast()
    }
    
    fn create_unscheduled_section(&self, snapshots: &[GSubvolume]) -> gtk::Widget {
        let main_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        
        // Create the header with line and arrow
        let header_button = gtk::Button::new();
        header_button.add_css_class("flat");
        header_button.set_hexpand(true);
        
        let header_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        header_box.set_margin_top(12);
        header_box.set_margin_bottom(12);
        header_box.set_margin_start(12);
        header_box.set_margin_end(12);
        
        // Title label
        let title_label = gtk::Label::new(Some(&gettext("Manual Snapshots")));
        title_label.set_halign(gtk::Align::Start);
        title_label.add_css_class("title-3");
        
        // Separator line
        let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        separator.set_hexpand(true);
        separator.set_valign(gtk::Align::Center);
        separator.set_margin_start(12);
        separator.set_margin_end(12);
        
        // Arrow icon
        let arrow_icon = gtk::Image::from_icon_name("pan-down-symbolic");
        arrow_icon.set_valign(gtk::Align::Center);
        
        header_box.append(&title_label);
        header_box.append(&separator);
        header_box.append(&arrow_icon);
        
        header_button.set_child(Some(&header_box));
        
        // Content box for snapshots (initially visible)
        let content_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content_box.set_margin_top(12);
        content_box.set_margin_bottom(24);
        
        // Create snapshots grid
        let snapshots_grid = gtk::FlowBox::new();
        snapshots_grid.set_max_children_per_line(4);
        snapshots_grid.set_min_children_per_line(1);
        snapshots_grid.set_row_spacing(8);
        snapshots_grid.set_column_spacing(8);
        snapshots_grid.set_selection_mode(gtk::SelectionMode::Multiple);
        snapshots_grid.set_homogeneous(false);
        snapshots_grid.set_halign(gtk::Align::Start);
        snapshots_grid.set_margin_start(24);
        snapshots_grid.set_margin_end(12);
        
        for snapshot in snapshots {
            let card = self.create_snapshot_card(snapshot);
            snapshots_grid.append(&card);
        }
        
        content_box.append(&snapshots_grid);
        
        // Track expanded state
        let expanded = std::rc::Rc::new(std::cell::Cell::new(true));
        
        // Connect click handler for toggle
        let content_box_weak = glib::object::ObjectExt::downgrade(&content_box);
        let arrow_icon_weak = glib::object::ObjectExt::downgrade(&arrow_icon);
        let expanded_clone = expanded.clone();
        header_button.connect_clicked(move |_| {
            if let (Some(content_box), Some(arrow_icon)) = (content_box_weak.upgrade(), arrow_icon_weak.upgrade()) {
                let is_expanded = expanded_clone.get();
                content_box.set_visible(!is_expanded);
                expanded_clone.set(!is_expanded);
                
                // Update arrow direction
                let icon_name = if is_expanded {
                    "pan-end-symbolic"
                } else {
                    "pan-down-symbolic"
                };
                arrow_icon.set_from_icon_name(Some(icon_name));
            }
        });
        
        main_box.append(&header_button);
        main_box.append(&content_box);
        
        main_box.upcast()
    }
    
    fn create_run_widget(&self, run: &SnapshotRun) -> gtk::Widget {
        let run_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        run_box.set_margin_start(24);
        run_box.set_margin_end(12);
        run_box.set_margin_bottom(12);
        
        // Run header
        let run_header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        
        let local_time = run.created_at.with_timezone(&chrono::Local);
        let run_time_label = gtk::Label::new(Some(&local_time.format("%B %d, %Y at %I:%M %p").to_string()));
        run_time_label.set_halign(gtk::Align::Start);
        run_time_label.add_css_class("heading");
        
        run_header.append(&run_time_label);
        
        // Snapshots grid
        let snapshots_grid = gtk::FlowBox::new();
        snapshots_grid.set_max_children_per_line(4);
        snapshots_grid.set_min_children_per_line(1);
        snapshots_grid.set_row_spacing(8);
        snapshots_grid.set_column_spacing(8);
        snapshots_grid.set_selection_mode(gtk::SelectionMode::Multiple);
        snapshots_grid.set_homogeneous(false);
        snapshots_grid.set_halign(gtk::Align::Start);
        
        for snapshot in &run.snapshots {
            let card = self.create_snapshot_card(snapshot);
            snapshots_grid.append(&card);
        }
        
        run_box.append(&run_header);
        run_box.append(&snapshots_grid);
        
        run_box.upcast()
    }
    
    fn create_snapshot_card(&self, snapshot: &GSubvolume) -> gtk::Widget {
        let overlay = gtk::Overlay::new();
        
        let card = gtk::Button::new();
        card.add_css_class("card");
        card.set_width_request(300);
        card.set_height_request(50);
        card.set_hexpand(false);
        card.set_halign(gtk::Align::Start);
        
        // Add selection visual feedback
        if self.is_in_selection_mode() && self.is_snapshot_selected(snapshot) {
            card.add_css_class("selected");
        }
        
        let card_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        card_box.set_margin_top(12);
        card_box.set_margin_bottom(12);
        card_box.set_margin_start(12);
        card_box.set_margin_end(12);
        
        // Folder archive icon
        let icon = gtk::Image::from_icon_name("drive-harddisk-symbolic");
        icon.set_pixel_size(32);
        icon.add_css_class("dim-label");
        icon.set_valign(gtk::Align::Center);
        
        // Text content box
        let text_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        text_box.set_hexpand(true);
        text_box.set_valign(gtk::Align::Center);

        // Source path (mount point/directory) with friendly names
        let source_label = if let Some(parent) = snapshot.parent() {
            // Get the mount point from the parent subvolume
            let mount_point = parent.mount_path()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "Unknown directory".to_string());
            
            // Map common user-backed-up paths to friendly names
            let display_name = match mount_point.as_str() {
                "/" => "Root System (/)".to_string(),
                "/home" => "Home Directory (/home)".to_string(),
                path if path.starts_with("/home/") => {
                    format!("User Home ({})", path)
                },
                _ => mount_point,
            };
            
            gtk::Label::new(Some(&display_name))
        } else {
            gtk::Label::new(Some("Unknown directory"))
        };
        source_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        source_label.set_max_width_chars(20);
        source_label.set_halign(gtk::Align::Start);
        source_label.add_css_class("heading");
        
        // Btrfs subvolume name
        let subvol_name = if let Some(parent) = snapshot.parent() {
            parent.name().to_string()
        } else {
            // Fallback: use the snapshot's own name if no parent
            format!("Orphaned: {}", snapshot.name())
        };
        let name_label = gtk::Label::new(Some(&subvol_name));
        name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name_label.set_max_width_chars(25);
        name_label.set_halign(gtk::Align::Start);
        name_label.add_css_class("dim-label");
        name_label.add_css_class("caption");
        
        text_box.append(&source_label);
        text_box.append(&name_label);
        
        card_box.append(&icon);
        card_box.append(&text_box);
        
        card.set_child(Some(&card_box));
        
        // Set card as main child of overlay
        overlay.set_child(Some(&card));
        
        // Add checkbox overlay in top-right corner when in selection mode
        if self.is_in_selection_mode() {
            let checkbox = gtk::CheckButton::new();
            checkbox.set_halign(gtk::Align::End);
            checkbox.set_valign(gtk::Align::Start);
            checkbox.set_margin_top(6);
            checkbox.set_margin_end(6);
            checkbox.add_css_class("selection-checkbox");
            
            // Set checkbox state
            checkbox.set_active(self.is_snapshot_selected(snapshot));
            
            // Connect checkbox toggle
            let snapshot_clone = snapshot.clone();
            checkbox.connect_toggled(glib::clone!(@weak self as view => move |_| {
                view.toggle_snapshot_selection(&snapshot_clone);
            }));
            
            overlay.add_overlay(&checkbox);
        }
        
        // Setup context menu with multi-select support
        self.setup_snapshot_context_menu(&card, snapshot);
        
        // Connect click handlers
        let snapshot_clone = snapshot.clone();
        let snapshot_clone_2 = snapshot.clone();
        
        if self.is_in_selection_mode() {
            // In selection mode, clicking toggles selection
            card.connect_clicked(glib::clone!(@weak self as view => move |_| {
                view.toggle_snapshot_selection(&snapshot_clone);
            }));
        } else {
            // Normal mode - show details or enter selection on long press
            card.connect_clicked(glib::clone!(@weak self as view => move |_| {
                view.show_snapshot_details(&snapshot_clone);
            }));
            
            // Long press enters selection mode
            let long_press_gesture = gtk::GestureLongPress::new();
            long_press_gesture.connect_pressed(glib::clone!(@weak self as view => move |_, _, _| {
                view.enter_selection_mode();
                view.toggle_snapshot_selection(&snapshot_clone_2);
            }));
            card.add_controller(long_press_gesture);
        }
        
        overlay.upcast()
    }
    
    fn setup_snapshot_context_menu(&self, card: &gtk::Button, snapshot: &GSubvolume) {
        let menu_model = gio::Menu::new();
        
        if self.is_in_selection_mode() {
            // Selection mode context menu
            if self.is_snapshot_selected(snapshot) {
                menu_model.append(Some(&gettext("Deselect")), Some("snapshot.deselect"));
            } else {
                menu_model.append(Some(&gettext("Select")), Some("snapshot.select"));
            }
            
            // Batch actions
            let selected_count = self.imp().selected_snapshots.borrow().len();
            if selected_count > 0 {
                menu_model.append_section(None, &{
                    let section = gio::Menu::new();
                    if selected_count == 1 {
                        section.append(Some(&gettext("Delete Selected")), Some("snapshot.delete-selected"));
                    } else {
                        section.append(Some(&format!("Delete {} Snapshots", selected_count)), Some("snapshot.delete-selected"));
                    }
                    section
                });
            }
            
            // Note: Exit selection mode is now handled by the header bar Cancel button
        } else {
            // Normal mode context menu
            menu_model.append_section(None, &{
                let section = gio::Menu::new();
                section.append(Some(&gettext("Browse Snapshot")), Some("snapshot.open"));
                section.append(Some(&gettext("Show Info")), Some("snapshot.show-info"));
                section
            });
            
            menu_model.append_section(None, &{
                let section = gio::Menu::new();
                section.append(Some(&gettext("Select")), Some("snapshot.enter-selection"));
                section.append(Some(&gettext("Delete")), Some("snapshot.delete"));
                section
            });
        }
        
        let context_menu = gtk::PopoverMenu::from_model(Some(&menu_model));
        context_menu.set_parent(card);
        
        // Ensure context menu is properly unparented when card is destroyed
        card.connect_destroy(glib::clone!(@weak context_menu => move |_| {
            context_menu.unparent();
        }));
        
        // Setup actions
        let action_group = gio::SimpleActionGroup::new();
        
        // Select action
        let select_action = gio::SimpleAction::new("select", None);
        let snapshot_clone = snapshot.clone();
        select_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.toggle_snapshot_selection(&snapshot_clone);
        }));
        action_group.add_action(&select_action);

        // Deselect action
        let deselect_action = gio::SimpleAction::new("deselect", None);
        let snapshot_clone = snapshot.clone();
        deselect_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.toggle_snapshot_selection(&snapshot_clone);
        }));
        action_group.add_action(&deselect_action);

        // Enter selection mode action
        let enter_selection_action = gio::SimpleAction::new("enter-selection", None);
        let snapshot_clone = snapshot.clone();
        enter_selection_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.enter_selection_mode();
            view.toggle_snapshot_selection(&snapshot_clone);
        }));
        action_group.add_action(&enter_selection_action);

        // Note: Exit selection mode is now handled by the header bar, not context menu
        
        // Open action
        let open_action = gio::SimpleAction::new("open", None);
        let snapshot_clone = snapshot.clone();
        open_action.connect_activate(move |_, _| {
            if let Some(path) = snapshot_clone.mount_path() {
                println!("gtk_file_launcher_new: {}", path.display());
                gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
                    None::<&gtk::Window>,
                    gio::Cancellable::NONE,
                    |_| {},
                );
            }
        });
        action_group.add_action(&open_action);
        
        // Show info action
        let show_info_action = gio::SimpleAction::new("show-info", None);
        let snapshot_clone = snapshot.clone();
        show_info_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.show_snapshot_details(&snapshot_clone);
        }));
        action_group.add_action(&show_info_action);
        
        // Delete action (single snapshot)
        let delete_action = gio::SimpleAction::new("delete", None);
        let snapshot_clone = snapshot.clone();
        delete_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.delete_snapshot(&snapshot_clone);
        }));
        action_group.add_action(&delete_action);

        // Delete selected action (batch delete)
        let delete_selected_action = gio::SimpleAction::new("delete-selected", None);
        delete_selected_action.connect_activate(glib::clone!(@weak self as view => move |_, _| {
            view.delete_selected_snapshots();
        }));
        action_group.add_action(&delete_selected_action);
        
        card.insert_action_group("snapshot", Some(&action_group));
        
        // Setup right-click gesture
        let gesture = gtk::GestureClick::new();
        gesture.set_button(gtk::gdk::BUTTON_SECONDARY);
        gesture.connect_pressed(glib::clone!(@weak context_menu => move |_, _, x, y| {
            let rect = gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1);
            context_menu.set_pointing_to(Some(&rect));
            context_menu.popup();
        }));
        card.add_controller(gesture);
    }
    
    fn show_snapshot_details(&self, subvolume: &GSubvolume) {
        let win = crate::ui::widgets::SnapshotDetailsWindow::new(subvolume);
        let app_win = self.root().and_then(|w| w.downcast::<gtk::Window>().ok());
        win.set_transient_for(app_win.as_ref());
        win.set_modal(true);
        win.present();
    }
    
    fn delete_snapshot(&self, snapshot: &GSubvolume) {
        let store = self.imp().store();
        
        // Get the snapshot mount path (daemon expects mount paths, not subvolume paths)
        if let Some(mount_path) = snapshot.mount_path() {
            let path = mount_path.to_path_buf();
            
            // Delete the snapshot
            if let Err(e) = store.delete_snapshots(&[path]) {
                eprintln!("Failed to delete snapshot: {}", e);
            }
        } else {
            eprintln!("Failed to delete snapshot: no mount path available");
        }
    }
}
