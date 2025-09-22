use gtk::{cairo, gdk, glib, prelude::*, subclass::prelude::*};
use std::f64::consts::PI;

mod imp {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    pub struct CircularProgress {
        progress: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CircularProgress {
        const NAME: &'static str = "CircularProgress";
        type Type = super::CircularProgress;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("circular-progress");
        }
    }

    impl ObjectImpl for CircularProgress {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_size_request(24, 24);
        }
    }

    impl WidgetImpl for CircularProgress {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let width = widget.width() as f64;
            let height = widget.height() as f64;
            let size = width.min(height);
            
            if size <= 0.0 {
                return;
            }

            let center_x = width / 2.0;
            let center_y = height / 2.0;
            let radius = (size - 4.0) / 2.0; // Leave some padding
            let stroke_width = size / 12.0; // Adjust stroke width based on size

            let cr = snapshot.append_cairo(&gtk::graphene::Rect::new(
                0.0, 0.0, width as f32, height as f32
            ));

            // Get theme colors - using hardcoded values for now since modern GTK4 methods are complex
            let fg_color = gdk::RGBA::new(0.26, 0.46, 0.89, 1.0); // Blue accent color
            let bg_color = gdk::RGBA::new(0.5, 0.5, 0.5, 0.3); // Light gray background

            // Draw background circle
            cr.set_line_width(stroke_width);
            cr.set_source_rgba(bg_color.red() as f64, bg_color.green() as f64, bg_color.blue() as f64, 0.3);
            cr.arc(center_x, center_y, radius, 0.0, 2.0 * PI);
            cr.stroke().unwrap();

            // Draw progress arc
            let progress = self.progress.get();
            if progress > 0.0 {
                let start_angle = -PI / 2.0; // Start at top
                let end_angle = start_angle + (2.0 * PI * progress);
                
                cr.set_source_rgba(fg_color.red() as f64, fg_color.green() as f64, fg_color.blue() as f64, fg_color.alpha() as f64);
                cr.set_line_cap(cairo::LineCap::Round);
                cr.arc(center_x, center_y, radius, start_angle, end_angle);
                cr.stroke().unwrap();
            }
        }
    }

    impl CircularProgress {
        pub fn set_progress(&self, progress: f64) {
            self.progress.set(progress.clamp(0.0, 1.0));
            self.obj().queue_draw();
        }

        pub fn progress(&self) -> f64 {
            self.progress.get()
        }
    }
}

glib::wrapper! {
    pub struct CircularProgress(ObjectSubclass<imp::CircularProgress>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl CircularProgress {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn set_progress(&self, progress: f64) {
        self.imp().set_progress(progress);
    }

    pub fn progress(&self) -> f64 {
        self.imp().progress()
    }
}

impl Default for CircularProgress {
    fn default() -> Self {
        Self::new()
    }
}
