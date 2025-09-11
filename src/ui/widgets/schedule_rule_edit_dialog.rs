use gtk::glib;
use std::path::PathBuf;
use std::str::FromStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::config;
use crate::rule::{GRule, RuleSubvolume};
use crate::ui::prelude::*;
use crate::ui::store::Store;

mod imp {
    use std::cell::RefCell;

    use gettext::gettext;
    use gtk::{
        glib,
        glib::{ParamSpec, Value},
        prelude::*,
        subclass::prelude::*,
        CompositeTemplate,
    };
    use once_cell::sync::{Lazy, OnceCell};

    use crate::{
        rule::{GRule, Rule},
        ui::{store::Store, widgets::FileChooserEntry},
    };

    #[derive(Default, CompositeTemplate)]
    #[template(resource = "/org/zhangyuannie/butter/ui/schedule_rule_edit_dialog.ui")]
    pub struct ScheduleRuleEditDialog {
        #[template_child]
        pub save_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub name_entry: TemplateChild<gtk::Entry>,
        #[template_child]
        pub hourly_cell: TemplateChild<gtk::Adjustment>,
        #[template_child]
        pub daily_cell: TemplateChild<gtk::Adjustment>,
        #[template_child]
        pub weekly_cell: TemplateChild<gtk::Adjustment>,
        #[template_child]
        pub monthly_cell: TemplateChild<gtk::Adjustment>,
        #[template_child]
        pub yearly_cell: TemplateChild<gtk::Adjustment>,
        #[template_child]
        pub pre_snapshot_entry: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub post_snapshot_entry: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub pre_prune_entry: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub post_prune_entry: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub snapshot_on_battery_switch: TemplateChild<gtk::Switch>,
        #[template_child]
        pub prune_on_battery_switch: TemplateChild<gtk::Switch>,
        #[template_child]
        pub smb_server: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub smb_share: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub smb_location: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub smb_username: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub smb_password: TemplateChild<adw::PasswordEntryRow>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub header_prefix_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub subvolume_list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub add_subvolume_row: TemplateChild<adw::ExpanderRow>,
        #[template_child]
        pub subvol_path_entry: TemplateChild<FileChooserEntry>,
        #[template_child]
        pub target_dir_entry: TemplateChild<FileChooserEntry>,
        pub store: OnceCell<Store>,
        pub original: OnceCell<GRule>,
        pub rule: RefCell<Rule>,
    }

    impl ScheduleRuleEditDialog {
        pub fn is_new(&self) -> bool {
            self.original.get().is_none()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ScheduleRuleEditDialog {
        const NAME: &'static str = "ScheduleRuleEditDialog";
        type ParentType = gtk::Window;
        type Type = super::ScheduleRuleEditDialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_instance_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ScheduleRuleEditDialog {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: Lazy<Vec<ParamSpec>> = Lazy::new(|| {
                vec![
                    glib::ParamSpecObject::builder::<Store>("store")
                        .construct_only()
                        .build(),
                    glib::ParamSpecObject::builder::<GRule>("original")
                        .construct_only()
                        .build(),
                ]
            });
            PROPERTIES.as_ref()
        }

        fn set_property(&self, _id: usize, value: &Value, pspec: &ParamSpec) {
            match pspec.name() {
                "store" => self.store.set(value.get().unwrap()).unwrap(),

                "original" => {
                    let maybe_rule: Option<GRule> = value.get().unwrap();
                    if let Some(rule) = maybe_rule {
                        self.rule.replace(rule.inner().clone());
                        self.original.set(rule).unwrap();
                        let rule = self.rule.borrow();
                        self.name_entry
                            .set_text(rule.path.file_stem().unwrap().to_string_lossy().as_ref());
                        self.hourly_cell.set_value(rule.keep_hourly as f64);
                        self.daily_cell.set_value(rule.keep_daily as f64);
                        self.weekly_cell.set_value(rule.keep_weekly as f64);
                        self.monthly_cell.set_value(rule.keep_monthly as f64);
                        self.yearly_cell.set_value(rule.keep_yearly as f64);
                        self.pre_snapshot_entry.set_text(rule.pre_snapshot.as_str().as_ref());
                        self.post_snapshot_entry.set_text(rule.post_snapshot.as_str().as_ref());
                        self.pre_prune_entry.set_text(rule.pre_prune.as_str().as_ref());
                        self.post_prune_entry.set_text(rule.post_prune.as_str().as_ref());
                        self.snapshot_on_battery_switch.set_active(rule.snapshot_on_battery);
                        self.prune_on_battery_switch.set_active(rule.prune_on_battery);
                        self.smb_server.set_text(rule.smb_server.as_str().as_ref());
                        self.smb_share.set_text(rule.smb_share.as_str().as_ref());
                        self.smb_location.set_text(rule.smb_location.as_str().as_ref());
                        self.smb_username.set_text(rule.smb_username.as_str().as_ref());
                        self.smb_password.set_text(rule.smb_password.as_str().as_ref());
                    } else {
                        self.hourly_cell.set_value(24.0);
                        self.daily_cell.set_value(30.0);
                        self.monthly_cell.set_value(24.0);
                        self.pre_snapshot_entry.set_text("");
                        self.post_snapshot_entry.set_text("");
                        self.pre_prune_entry.set_text("");
                        self.post_prune_entry.set_text("");
                        self.snapshot_on_battery_switch.set_active(true);
                        self.prune_on_battery_switch.set_active(true);
                        self.smb_server.set_text("");
                        self.smb_share.set_text("");
                        self.smb_location.set_text("");
                        self.smb_username.set_text("");
                        self.smb_password.set_text("");
                    }
                }
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            if self.is_new() {
                self.save_button.set_label(&gettext("Create"));
                obj.set_title(Some(&gettext("New Rule")));
            } else {
                self.save_button.set_label(&gettext("Apply"));
                obj.set_title(Some(&gettext("Edit Rule")));
            }
            obj.reload_subvolume_list();
            obj.setup_validation();
        }
    }
    impl WidgetImpl for ScheduleRuleEditDialog {}
    impl WindowImpl for ScheduleRuleEditDialog {}
}

glib::wrapper! {
    pub struct ScheduleRuleEditDialog(ObjectSubclass<imp::ScheduleRuleEditDialog>)
    @extends gtk::Window, gtk::Widget,
    @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget,
                gtk::Native, gtk::Root, gtk::ShortcutManager;
}

#[gtk::template_callbacks]
impl ScheduleRuleEditDialog {
    pub fn new(store: &Store, rule: Option<&GRule>) -> Self {
        glib::Object::builder()
            .property("store", store)
            .property("original", rule)
            .build()
    }

    fn setup_validation(&self) {
        let imp = self.imp();
        
        // Connect to text change events for real-time validation feedback
        let dialog_weak = self.downgrade();
        
        imp.smb_server.connect_changed(move |_| {
            if let Some(dialog) = dialog_weak.upgrade() {
                dialog.update_save_button_sensitivity();
            }
        });
        
        imp.smb_share.connect_changed(glib::clone!(@weak self as dialog => move |_| {
            dialog.update_save_button_sensitivity();
        }));
        
        imp.smb_location.connect_changed(glib::clone!(@weak self as dialog => move |_| {
            dialog.update_save_button_sensitivity();
        }));
        
        imp.smb_username.connect_changed(glib::clone!(@weak self as dialog => move |_| {
            dialog.update_save_button_sensitivity();
        }));
        
        imp.smb_password.connect_changed(glib::clone!(@weak self as dialog => move |_| {
            dialog.update_save_button_sensitivity();
        }));
        
        imp.name_entry.connect_changed(glib::clone!(@weak self as dialog => move |_| {
            dialog.update_save_button_sensitivity();
        }));
        
        // Initial check
        self.update_save_button_sensitivity();
    }
    
    fn update_save_button_sensitivity(&self) {
        let imp = self.imp();
        let is_valid = self.validate_form().is_none();
        imp.save_button.set_sensitive(is_valid);
        
        // Update visual feedback for individual fields
        self.update_field_validation_styles();
    }
    
    fn update_field_validation_styles(&self) {
        let imp = self.imp();
        
        // Reset all styles first
        imp.smb_server.remove_css_class("error");
        imp.smb_share.remove_css_class("error");
        imp.smb_location.remove_css_class("error");
        imp.smb_username.remove_css_class("error");
        imp.smb_password.remove_css_class("error");
        imp.name_entry.remove_css_class("error");
        
        // Get all SMB field values
        let smb_server = imp.smb_server.text();
        let smb_share = imp.smb_share.text();
        let smb_location = imp.smb_location.text();
        let smb_username = imp.smb_username.text();
        let smb_password = imp.smb_password.text();
        
        let any_smb_filled = !smb_server.is_empty() || !smb_share.is_empty() || 
                            !smb_location.is_empty() || !smb_username.is_empty() || 
                            !smb_password.is_empty();
        
        // Check individual field validations
        if !smb_server.is_empty() && !Self::is_valid_address(&smb_server) {
            imp.smb_server.add_css_class("error");
        }
        
        if !smb_share.is_empty() && !Self::is_valid_smb_share_name(&smb_share) {
            imp.smb_share.add_css_class("error");
        }
        
        if !smb_location.is_empty() && !Self::is_valid_absolute_path(&smb_location) {
            imp.smb_location.add_css_class("error");
        }
        
        // Check required field validation for SMB
        if any_smb_filled && smb_server.is_empty() {
            imp.smb_server.add_css_class("error");
        }
        
        if any_smb_filled && smb_share.is_empty() {
            imp.smb_share.add_css_class("error");
        }
        
        if any_smb_filled && smb_location.is_empty() {
            imp.smb_location.add_css_class("error");
        }
        
        // Username/Password validation
        if smb_username.is_empty() && !smb_password.is_empty() {
            imp.smb_username.add_css_class("error");
            imp.smb_password.add_css_class("error");
        }
        
        let name = imp.name_entry.text();
        if name.is_empty() || name.contains('/') {
            imp.name_entry.add_css_class("error");
        }
    }

    fn reload_subvolume_list(&self) {
        let imp = self.imp();
        if let Some(mut child) = imp.subvolume_list.first_child() {
            while let Some(sibling) = child.next_sibling() {
                imp.subvolume_list.remove(&child);
                child = sibling;
            }
        }
        for (idx, subvol) in imp.rule.borrow().subvolumes.iter().enumerate() {
            let remove_btn = gtk::Button::builder()
                .icon_name("list-remove-symbolic")
                .valign(gtk::Align::Center)
                .css_classes(vec!["flat".to_string(), "circular".to_string()])
                .build();
            remove_btn.connect_clicked(glib::clone!(@weak self as dialog => move |_| {
                dialog.imp().rule.borrow_mut().subvolumes.remove(idx);
                dialog.reload_subvolume_list();
            }));
            let row = adw::ActionRow::builder()
                .title(subvol.path.to_string_lossy())
                .subtitle(subvol.target_dir.to_string_lossy())
                .build();
            row.add_prefix(&remove_btn);
            imp.subvolume_list.insert(&row, idx as i32);
        }
    }

    /// Validate if a string is a valid IP address or hostname
    fn is_valid_address(address: &str) -> bool {
        if address.is_empty() {
            return true; // Allow empty addresses
        }
        
        // Check if it's a valid IP address
        if IpAddr::from_str(address).is_ok() {
            return true;
        }
        
        // Check if it's a valid hostname
        Self::is_valid_hostname(address)
    }
    
    /// Validate if a string is a valid hostname
    fn is_valid_hostname(hostname: &str) -> bool {
        // Hostname should not contain protocol schemes
        if hostname.contains("://") {
            return false;
        }
        
        // Check length constraints
        if hostname.len() > 253 {
            return false;
        }
        
        // Split into labels and validate each
        let labels: Vec<&str> = hostname.split('.').collect();
        
        for label in labels {
            // Each label must be 1-63 characters
            if label.is_empty() || label.len() > 63 {
                return false;
            }
            
            // Must start and end with alphanumeric
            if !label.chars().next().unwrap_or(' ').is_alphanumeric() ||
               !label.chars().last().unwrap_or(' ').is_alphanumeric() {
                return false;
            }
            
            // Can only contain alphanumeric and hyphens
            if !label.chars().all(|c| c.is_alphanumeric() || c == '-') {
                return false;
            }
        }
        
        true
    }
    
    /// Validate if a string is a valid SMB share name
    fn is_valid_smb_share_name(share_name: &str) -> bool {
        if share_name.is_empty() {
            return true; // Allow empty share names
        }
        
        // SMB share names cannot contain certain characters
        let invalid_chars = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
        !share_name.chars().any(|c| invalid_chars.contains(&c))
            && !share_name.starts_with('.')
            && share_name.len() <= 80 // Reasonable length limit
    }
    
    /// Validate if a string is a valid absolute path
    fn is_valid_absolute_path(path: &str) -> bool {
        if path.is_empty() {
            return true; // Allow empty paths
        }
        
        // Must start with '/'
        if !path.starts_with('/') {
            return false;
        }
        
        // Cannot contain double slashes
        if path.contains("//") {
            return false;
        }
        
        // Cannot end with '/' unless it's the root path
        if path.len() > 1 && path.ends_with('/') {
            return false;
        }
        
        // Cannot contain null bytes or other invalid characters
        if path.contains('\0') {
            return false;
        }
        
        // Check for invalid path components
        let components: Vec<&str> = path.split('/').collect();
        for (i, component) in components.iter().enumerate() {
            // First component can be empty for absolute paths (due to leading '/')
            // Other components should not be empty
            if component.is_empty() && i != 0 {
                return false;
            }
            // Don't allow . or .. in absolute paths
            if *component == "." || *component == ".." {
                return false;
            }
        }
        
        true
    }

    /// Return human readable error hint for invalid form.
    fn validate_form(&self) -> Option<&str> {
        let imp = self.imp();
        let name = imp.name_entry.text();
        if name.is_empty() {
            return Some("Name cannot be empty.");
        }
        if name.contains('/') {
            return Some("Name cannot contain '/'.");
        }
        
        // Validate SMB server address
        let smb_server = imp.smb_server.text();
        if !smb_server.is_empty() && !Self::is_valid_address(&smb_server) {
            return Some("SMB server address is invalid. Do not include protocol (like smb://) and use a valid IP address or hostname.");
        }
        
        // Validate SMB share name
        let smb_share = imp.smb_share.text();
        if !smb_share.is_empty() && !Self::is_valid_smb_share_name(&smb_share) {
            return Some("SMB share name is invalid. Share names cannot contain: / \\ : * ? \" < > | and cannot start with a dot.");
        }
        
        // Validate SMB location path
        let smb_location = imp.smb_location.text();
        if !smb_location.is_empty() && !Self::is_valid_absolute_path(&smb_location) {
            return Some("SMB location must be a valid absolute path starting with '/'.");
        }
        
        // Validate SMB configuration completeness
        let smb_username = imp.smb_username.text();
        let smb_password = imp.smb_password.text();
        
        let smb_fields_filled = [
            !smb_server.is_empty(),
            !smb_share.is_empty(),
            !smb_location.is_empty(),
            !smb_username.is_empty(),
            !smb_password.is_empty(),
        ];
        
        let any_smb_filled = smb_fields_filled.iter().any(|&x| x);
        
        // If any SMB field is filled, SMB server is required
        if any_smb_filled && smb_server.is_empty() {
            return Some("SMB server address is required when using network backup.");
        }
        
        // If any SMB field is filled, SMB share is required
        if any_smb_filled && smb_share.is_empty() {
            return Some("SMB share name is required when using network backup.");
        }
        
        // If any SMB field is filled, SMB location is required
        if any_smb_filled && smb_location.is_empty() {
            return Some("SMB location is required when using network backup.");
        }
        
        // Username/Password validation:
        // - Empty username is allowed only if password is also empty
        // - Non-empty username can have empty or non-empty password
        // - Empty username with non-empty password is not allowed
        if smb_username.is_empty() && !smb_password.is_empty() {
            return Some("Username cannot be empty when password is provided.");
        }
        
        return None;
    }

    #[template_callback]
    fn on_save_button_clicked(&self) {
        if let Some(err) = self.validate_form() {
            self.alert(err);
            return;
        }
        let imp = self.imp();
        let store = imp.store.get().unwrap();
        let new_path = PathBuf::from(format!(
            "{}/schedules/{}.json",
            config::PKGSYSCONFDIR,
            imp.name_entry.text()
        ));

        let mut new_rule = imp.rule.borrow_mut();
        new_rule.path = new_path;
        new_rule.keep_hourly = imp.hourly_cell.value() as u32;
        new_rule.keep_daily = imp.daily_cell.value() as u32;
        new_rule.keep_weekly = imp.weekly_cell.value() as u32;
        new_rule.keep_monthly = imp.monthly_cell.value() as u32;
        new_rule.keep_yearly = imp.yearly_cell.value() as u32;
        new_rule.pre_snapshot = imp.pre_snapshot_entry.text().into();
        new_rule.post_snapshot = imp.post_snapshot_entry.text().into();
        new_rule.pre_prune = imp.pre_prune_entry.text().into();
        new_rule.post_prune = imp.post_prune_entry.text().into();
        new_rule.snapshot_on_battery = imp.snapshot_on_battery_switch.is_active();
        new_rule.prune_on_battery = imp.prune_on_battery_switch.is_active();
        new_rule.smb_server = imp.smb_server.text().into();
        new_rule.smb_share = imp.smb_share.text().into();
        new_rule.smb_location = imp.smb_location.text().into();
        new_rule.smb_username = imp.smb_username.text().into();
        new_rule.smb_password = imp.smb_password.text().into();

        let res = if let Some(original) = imp.original.get() {
            store.update_rule(original.inner(), &new_rule)
        } else {
            store.create_rule(&new_rule)
        };
        if let Err(e) = res {
            self.alert(&e.to_string());
        }
        self.close();
    }

    #[template_callback]
    fn on_back_button_clicked(&self) {
        self.imp().stack.set_visible_child_name("main");
        self.imp()
            .header_prefix_stack
            .set_visible_child_name("cancel");
    }

    #[template_callback]
    fn show_subvolumes(&self) {
        self.imp().stack.set_visible_child_name("subvol");
        self.imp()
            .header_prefix_stack
            .set_visible_child_name("back");
    }

    #[template_callback]
    fn show_scripts(&self) {
        self.imp().stack.set_visible_child_name("scripts");
        self.imp()
            .header_prefix_stack
            .set_visible_child_name("back");
    }

    #[template_callback]
    fn show_network_backup(&self) {
        self.imp().stack.set_visible_child_name("network_backup");
        self.imp()
            .header_prefix_stack
            .set_visible_child_name("back");
    }

    #[template_callback]
    fn on_add_subvolume_clicked(&self) {
        let imp = self.imp();
        if imp.subvol_path_entry.text().len() > 0 && imp.target_dir_entry.text().len() > 0 {
            imp.rule.borrow_mut().subvolumes.push(RuleSubvolume {
                path: imp.subvol_path_entry.text().to_string().into(),
                target_dir: imp.target_dir_entry.text().to_string().into(),
            });
            self.reload_subvolume_list();
            imp.subvol_path_entry.set_text("");
            imp.target_dir_entry.set_text("");
            imp.add_subvolume_row.set_expanded(false);
        }
    }
}
