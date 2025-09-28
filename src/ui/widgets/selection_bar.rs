use gtk::{glib, subclass::prelude::*, prelude::*};
use gettext::gettext;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib::{self};
    use gtk::{CompositeTemplate};

    #[derive(CompositeTemplate, Default)]
    #[template(resource = "/org/zhangyuannie/butter/ui/selection_bar.ui")]
    pub struct SelectionBar {
        #[template_child]
        pub cancel_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub selection_count_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub select_all_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub unselect_all_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub delete_selected_button: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SelectionBar {
        const NAME: &'static str = "SelectionBar";
        type Type = super::SelectionBar;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SelectionBar {}
    impl WidgetImpl for SelectionBar {}
    impl BinImpl for SelectionBar {}
}

glib::wrapper! {
    pub struct SelectionBar(ObjectSubclass<imp::SelectionBar>)
    @extends gtk::Widget, adw::Bin,
    @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for SelectionBar {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionBar {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// Update the selection count display and button states
    pub fn update_selection_count(&self, selected_count: usize, total_count: usize) {
        let imp = self.imp();
        
        let text = match selected_count {
            0 => gettext("No items selected"),
            1 => gettext("1 item selected"),
            n => gettext!("{} items selected", n),
        };
        imp.selection_count_label.set_text(&text);
        
        // Show/hide select all button based on selection state
        let show_select_all = selected_count < total_count;
        imp.select_all_button.set_visible(show_select_all);
        
        // Show/hide unselect all button based on selection state
        let show_unselect_all = selected_count > 0;
        imp.unselect_all_button.set_visible(show_unselect_all);
    }

    /// Update the state of selection mode action buttons
    pub fn update_selection_actions(&self, has_selection: bool) {
        let imp = self.imp();
        imp.delete_selected_button.set_sensitive(has_selection);
    }
}
