use std::borrow::Cow;

use gtk::{glib, subclass::prelude::*};

use super::Rule;

mod imp {
    use gtk::{glib, subclass::prelude::*};
    use once_cell::sync::OnceCell;

    use crate::rule::Rule;

    #[derive(Default)]
    pub struct GRule {
        pub inner: OnceCell<Rule>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GRule {
        const NAME: &'static str = "BtrRule";
        type Type = super::GRule;
    }

    impl ObjectImpl for GRule {}
}

glib::wrapper! {
    pub struct GRule(ObjectSubclass<imp::GRule>);
}

impl GRule {
    pub fn new(inner: Rule) -> Self {
        let ret: Self = glib::Object::new();
        ret.imp().inner.set(inner).unwrap();
        ret
    }

    pub fn inner(&self) -> &Rule {
        self.imp().inner.get().unwrap()
    }

    pub fn name(&self) -> Cow<str> {
        self.inner()
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
    }

    pub fn is_enabled(&self) -> bool {
        self.inner().is_enabled
    }

    pub fn description(&self) -> String {
        let rule = self.inner();
        let mut parts = Vec::new();

        // Add retention policy summary
        let mut retention = Vec::new();
        if rule.keep_hourly > 0 {
            retention.push(format!("{} hourly", rule.keep_hourly));
        }
        if rule.keep_daily > 0 {
            retention.push(format!("{} daily", rule.keep_daily));
        }
        if rule.keep_weekly > 0 {
            retention.push(format!("{} weekly", rule.keep_weekly));
        }
        if rule.keep_monthly > 0 {
            retention.push(format!("{} monthly", rule.keep_monthly));
        }
        if rule.keep_yearly > 0 {
            retention.push(format!("{} yearly", rule.keep_yearly));
        }

        if !retention.is_empty() {
            parts.push(format!("Keep: {}", retention.join(", ")));
        }

        // Add subvolume count
        if !rule.subvolumes.is_empty() {
            let count = rule.subvolumes.len();
            parts.push(format!("{} subvolume{}", count, if count == 1 { "" } else { "s" }));
        }

        // Add SMB backup if configured
        if !rule.smb_server.is_empty() {
            parts.push(format!("Network backup to {}", rule.smb_server));
        }

        if parts.is_empty() {
            "Not configured".to_string()
        } else {
            parts.join(" • ")
        }
    }
}
