use gtk::glib;
use gtk::subclass::prelude::*;
use gtk::gio;
use gtk::prelude::*;

use crate::rule::GRule;

mod imp {

    use adw::subclass::prelude::*;
    use adw::traits::{PreferencesRowExt, ActionRowExt};
    use gtk::{
        gio,
        glib::{self, ParamSpec, Value},
        prelude::*,
        CompositeTemplate, TemplateChild,
    };
    use once_cell::sync::OnceCell;

    use crate::rule::GRule;

    #[derive(Default, CompositeTemplate, glib::Properties)]
    #[template(resource = "/org/zhangyuannie/butter/ui/schedule_rule_row.ui")]
    #[properties(wrapper_type = super::ScheduleRuleRow)]
    pub struct ScheduleRuleRow {
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub switch: TemplateChild<gtk::Switch>,
        #[property(get, set, construct_only)]
        pub rule: OnceCell<GRule>,
        pub actions: OnceCell<gio::SimpleActionGroup>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ScheduleRuleRow {
        const NAME: &'static str = "ScheduleRuleRow";
        type ParentType = adw::ActionRow;
        type Type = super::ScheduleRuleRow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ScheduleRuleRow {
        fn properties() -> &'static [glib::ParamSpec] {
            Self::derived_properties()
        }

        fn set_property(&self, id: usize, value: &Value, pspec: &ParamSpec) {
            Self::derived_set_property(self, id, value, pspec)
        }

        fn property(&self, id: usize, pspec: &ParamSpec) -> Value {
            Self::derived_property(self, id, pspec)
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_title(obj.rule().name().as_ref());
            obj.set_subtitle(&obj.rule().description());
            self.switch.set_active(obj.rule().is_enabled());
            
            // Set up action group for menu actions
            let actions = gio::SimpleActionGroup::new();
            
            let run_action = gio::SimpleAction::new("run-now", None);
            let delete_action = gio::SimpleAction::new("delete", None);
            
            actions.add_action(&run_action);
            actions.add_action(&delete_action);
            
            self.actions.set(actions.clone()).unwrap();
            obj.insert_action_group("row", Some(&actions));
        }
    }
    impl WidgetImpl for ScheduleRuleRow {}
    impl ListBoxRowImpl for ScheduleRuleRow {}
    impl PreferencesRowImpl for ScheduleRuleRow {}
    impl ActionRowImpl for ScheduleRuleRow {}
}

glib::wrapper! {
    pub struct ScheduleRuleRow(ObjectSubclass<imp::ScheduleRuleRow>)
    @extends adw::ActionRow, adw::PreferencesRow, gtk::ListBoxRow, gtk::Widget,
    @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl ScheduleRuleRow {
    pub fn new(rule: &GRule) -> Self {
        glib::Object::builder().property("rule", rule).build()
    }

    pub fn switch(&self) -> &gtk::Switch {
        &self.imp().switch
    }

    pub fn menu_button(&self) -> &gtk::MenuButton {
        &self.imp().menu_button
    }

    pub fn connect_run_action<F>(&self, f: F)
    where
        F: Fn(&Self) + 'static,
    {
        let action_group = self.imp().actions.get().unwrap();
        let action = action_group
            .lookup_action("run-now")
            .unwrap()
            .downcast::<gio::SimpleAction>()
            .unwrap();

        action.connect_activate(glib::clone!(@weak self as obj => move |_, _| {
            f(&obj);
        }));
    }

    pub fn connect_delete_action<F>(&self, f: F)
    where
        F: Fn(&Self) + 'static,
    {
        let action_group = self.imp().actions.get().unwrap();
        let action = action_group
            .lookup_action("delete")
            .unwrap()
            .downcast::<gio::SimpleAction>()
            .unwrap();

        action.connect_activate(glib::clone!(@weak self as obj => move |_, _| {
            f(&obj);
        }));
    }
}
