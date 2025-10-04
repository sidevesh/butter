use gtk::{glib, subclass::prelude::*};

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib::{self, once_cell::sync::Lazy};
    use gtk::{prelude::*, CompositeTemplate};
    use std::cell::RefCell;
    use crate::ui::widgets::CircularProgress;

    #[allow(non_snake_case, non_upper_case_globals)]
    mod Property {
        pub const TitleStart: usize = 1;
        pub const TitleEnd: usize = 2;
    }

    #[derive(CompositeTemplate)]
    #[template(resource = "/org/zhangyuannie/butter/ui/app_header_bar.ui")]
    pub struct AppHeaderBar {
        #[template_child]
        pub view_switcher_title: TemplateChild<adw::ViewSwitcherTitle>,
        #[template_child]
        pub fs_dropdown: TemplateChild<gtk::DropDown>,
        #[template_child]
        pub start_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub end_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub switch: TemplateChild<gtk::Switch>,
        #[template_child]
        pub progress_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub progress_icon_container: TemplateChild<gtk::Box>,
        #[template_child]
        pub progress_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub progress_bar: TemplateChild<gtk::ProgressBar>,
        #[template_child]
        pub progress_percentage: TemplateChild<gtk::Label>,
        #[template_child]
        pub current_phase_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub phase_history_list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub completion_status_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub completion_time_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub schedule_name_label: TemplateChild<gtk::Label>,
        pub progress_animation_id: RefCell<Option<glib::SourceId>>,
        pub progress_icon: RefCell<Option<CircularProgress>>,
        pub check_icon: RefCell<Option<gtk::Image>>,
        pub dbus_connection: RefCell<Option<zbus::Connection>>,
        pub backup_in_progress: RefCell<bool>,
        pub backup_completed: RefCell<bool>,
        pub backup_completion_time: RefCell<Option<String>>,
        pub progress_button_shown: RefCell<bool>,
        pub current_deletion_toast: RefCell<Option<adw::Toast>>,
        pub current_success_toast: RefCell<Option<adw::Toast>>,
        pub current_backup_started_toast: RefCell<Option<adw::Toast>>,
        pub current_backup_completed_toast: RefCell<Option<adw::Toast>>,
        pub current_phase: RefCell<String>,
        pub phase_history: RefCell<Vec<(String, String)>>, // (timestamp, phase)
        pub current_run_id: RefCell<Option<String>>,
    }

    impl Default for AppHeaderBar {
        fn default() -> Self {
            Self {
                view_switcher_title: TemplateChild::default(),
                fs_dropdown: TemplateChild::default(),
                start_stack: TemplateChild::default(),
                end_stack: TemplateChild::default(),
                switch: TemplateChild::default(),
                progress_button: TemplateChild::default(),
                progress_icon_container: TemplateChild::default(),
                progress_stack: TemplateChild::default(),
                progress_bar: TemplateChild::default(),
                progress_percentage: TemplateChild::default(),
                current_phase_label: TemplateChild::default(),
                phase_history_list: TemplateChild::default(),
                completion_status_label: TemplateChild::default(),
                completion_time_label: TemplateChild::default(),
                schedule_name_label: TemplateChild::default(),
                progress_animation_id: RefCell::new(None),
                progress_icon: RefCell::new(None),
                check_icon: RefCell::new(None),
                dbus_connection: RefCell::new(None),
                backup_in_progress: RefCell::new(false),
                backup_completed: RefCell::new(false),
                backup_completion_time: RefCell::new(None),
                progress_button_shown: RefCell::new(false),
                current_deletion_toast: RefCell::new(None),
                current_success_toast: RefCell::new(None),
                current_backup_started_toast: RefCell::new(None),
                current_backup_completed_toast: RefCell::new(None),
                current_phase: RefCell::new(String::new()),
                phase_history: RefCell::new(Vec::new()),
                current_run_id: RefCell::new(None),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AppHeaderBar {
        const NAME: &'static str = "AppHeaderBar";
        type Type = super::AppHeaderBar;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for AppHeaderBar {
        fn constructed(&self) {
            self.parent_constructed();
            self.setup_progress_widgets();
            self.setup_dbus_connection();
        }

        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: Lazy<Vec<glib::ParamSpec>> = Lazy::new(|| {
                let ret = vec![
                    glib::ParamSpecString::builder("title-start").build(),
                    glib::ParamSpecString::builder("title-end").build(),
                ];
                assert_eq!(ret[Property::TitleStart - 1].name(), "title-start");
                assert_eq!(ret[Property::TitleEnd - 1].name(), "title-end");
                ret
            });
            PROPERTIES.as_ref()
        }

        fn property(&self, id: usize, _pspec: &glib::ParamSpec) -> glib::Value {
            match id {
                Property::TitleStart => self.start_stack.visible_child_name().to_value(),
                Property::TitleEnd => self.end_stack.visible_child_name().to_value(),
                _ => unimplemented!(),
            }
        }

        fn set_property(&self, id: usize, value: &glib::Value, _pspec: &glib::ParamSpec) {
            match id {
                Property::TitleStart => self
                    .start_stack
                    .set_visible_child_name(value.get().unwrap()),
                Property::TitleEnd => self.end_stack.set_visible_child_name(value.get().unwrap()),
                _ => unimplemented!(),
            }
        }
    }

    impl AppHeaderBar {
        fn setup_progress_widgets(&self) {
            // Create small circular progress for the button icon
            let progress_icon = CircularProgress::new();
            progress_icon.set_size_request(24, 24);
            progress_icon.add_css_class("circular-progress");
            self.progress_icon_container.append(&progress_icon);
            *self.progress_icon.borrow_mut() = Some(progress_icon);
            
            // Create check icon for completion state
            let check_icon = gtk::Image::from_icon_name("object-select-symbolic");
            check_icon.set_size_request(24, 24);
            check_icon.add_css_class("success");
            check_icon.set_visible(false); // Initially hidden
            self.progress_icon_container.append(&check_icon);
            *self.check_icon.borrow_mut() = Some(check_icon);
            
            // Initially hide the progress button
            self.progress_button.set_visible(false);
            
            // Set the progress stack to show progress initially
            self.progress_stack.set_visible_child_name("progress");
        }

        fn setup_dbus_connection(&self) {
            let progress_icon = self.progress_icon.clone();
            let check_icon = self.check_icon.clone();
            let progress_bar = self.progress_bar.clone();
            let progress_percentage = self.progress_percentage.clone();
            let current_phase_label = self.current_phase_label.clone();
            let phase_history_list = self.phase_history_list.clone();
            let progress_stack = self.progress_stack.clone();
            let completion_status_label = self.completion_status_label.clone();
            let completion_time_label = self.completion_time_label.clone();
            let backup_in_progress = self.backup_in_progress.clone();
            let backup_completed = self.backup_completed.clone();
            let backup_completion_time = self.backup_completion_time.clone();
            let progress_button_shown = self.progress_button_shown.clone();
            let progress_button = self.progress_button.clone();
            let current_backup_started_toast = self.current_backup_started_toast.clone();
            let current_backup_completed_toast = self.current_backup_completed_toast.clone();
            let current_phase = self.current_phase.clone();
            let phase_history = self.phase_history.clone();
            let current_run_id = self.current_run_id.clone();
            
            // Create a channel to send progress data from background thread to main thread
            let (sender, receiver) = std::sync::mpsc::channel::<(String, String, u32, u32, String, u32, u32, String, Option<u64>, Option<u64>, Option<f64>, bool)>();
            
            // Create a channel for deletion progress updates
            let (deletion_sender, deletion_receiver) = std::sync::mpsc::channel::<(String, u32, u32, bool, bool, String)>();
            
            // Get a reference to self for the deletion receiver
            let obj_weak = self.obj().downgrade();
            
            // Spawn a background thread for D-Bus signal listening using blocking connection like Store does
            std::thread::spawn(move || {
                // Create blocking D-Bus connection like Store does
                match zbus::blocking::Connection::system() {
                    Ok(connection) => {
                        // Create blocking proxy
                        match crate::daemon::proxy::Butter1ProxyBlocking::new(&connection) {
                            Ok(butterd) => {
                                // Try to get a signal stream from the blocking proxy
                                match butterd.receive_backup_progress() {
                                    Ok(mut signal_stream) => {
                                        
                                        // Listen for progress signals in blocking mode
                                        loop {
                                            match signal_stream.next() {
                                                Some(signal) => {
                                                    match signal.args() {
                                                        Ok(args) => {
                                                            // Send progress data to main thread with all new parameters
                                                            if let Err(e) = sender.send((
                                                                args.rule_uuid.to_string(),
                                                                args.run_id.to_string(),
                                                                args.current_subvolume_index,
                                                                args.total_subvolumes,
                                                                args.current_subvolume.to_string(),
                                                                args.current_phase_index,
                                                                args.total_phases,
                                                                args.current_phase.to_string(),
                                                                args.bytes_transferred.into(), // Convert Optional<u64> to Option<u64>
                                                                args.total_bytes.into(), // Convert Optional<u64> to Option<u64>
                                                                args.transfer_rate_mb.into(), // Convert Optional<f64> to Option<f64>
                                                                args.completed
                                                            )) {
                                                                eprintln!("DEBUG: Failed to send progress data to main thread: {}", e);
                                                                break;
                                                            }
                                                        },
                                                        Err(e) => {
                                                            eprintln!("DEBUG: Failed to parse backup progress signal args: {}", e);
                                                        }
                                                    }
                                                },
                                                None => {
                                                    break;
                                                }
                                            }
                                        }
                                    },
                                    Err(e) => {
                                        eprintln!("DEBUG: Failed to subscribe to backup progress signals: {}", e);
                                    }
                                }
                            },
                            Err(e) => {
                                eprintln!("DEBUG: Failed to create blocking Butter1 proxy: {}", e);
                            }
                        }
                    },
                    Err(e) => {
                        eprintln!("DEBUG: Failed to create blocking D-Bus connection: {}", e);
                    }
                }
            });
            
            // Spawn separate thread for deletion progress signals
            std::thread::spawn(move || {
                eprintln!("DEBUG: Inside deletion signal listening thread");
                
                match zbus::blocking::Connection::system() {
                    Ok(connection) => {
                        match crate::daemon::proxy::Butter1ProxyBlocking::new(&connection) {
                            Ok(butterd) => {
                                match butterd.receive_deletion_progress() {
                                    Ok(mut signal_stream) => {
                                        eprintln!("DEBUG: Subscribed to DeletionProgress signals");
                                        
                                        loop {
                                            match signal_stream.next() {
                                                Some(signal) => {
                                                    match signal.args() {
                                                        Ok(args) => {
                                                            eprintln!("DEBUG: Received deletion progress: path={}, current={}, total={}, completed={}, success={}", 
                                                                args.snapshot_path, args.current_item, args.total_items, args.completed, args.success);
                                                            
                                                            // Send deletion progress data to main thread
                                                            if let Err(e) = deletion_sender.send((
                                                                args.snapshot_path.to_string(), 
                                                                args.current_item, 
                                                                args.total_items, 
                                                                args.completed, 
                                                                args.success,
                                                                args.error_message.to_string()
                                                            )) {
                                                                eprintln!("DEBUG: Failed to send deletion progress data to main thread: {}", e);
                                                                break;
                                                            }
                                                        },
                                                        Err(e) => {
                                                            eprintln!("DEBUG: Failed to parse deletion progress signal args: {}", e);
                                                        }
                                                    }
                                                },
                                                None => {
                                                    eprintln!("DEBUG: Deletion signal stream ended");
                                                    break;
                                                }
                                            }
                                        }
                                    },
                                    Err(e) => {
                                        eprintln!("DEBUG: Failed to subscribe to deletion progress signals: {}", e);
                                    }
                                }
                            },
                            Err(e) => {
                                eprintln!("DEBUG: Failed to create blocking Butter1 proxy for deletion: {}", e);
                            }
                        }
                    },
                    Err(e) => {
                        eprintln!("DEBUG: Failed to create blocking D-Bus connection for deletion: {}", e);
                    }
                }
            });
            
            // Set up receiver on main thread using glib idle callback
            glib::source::idle_add_local(move || {
                // Check for new progress data from background thread
                match receiver.try_recv() {
                    Ok((rule_uuid, run_id, current_subvolume_index, total_subvolumes, current_subvolume, current_phase_index, total_phases, current_phase_str, bytes_transferred, total_bytes, transfer_rate_mb, completed)) => {
                        Self::update_progress_ui(
                            &progress_icon,
                            &check_icon,
                            &progress_bar, 
                            &progress_percentage,
                            &current_phase_label,
                            &phase_history_list,
                            &progress_stack,
                            &completion_status_label,
                            &completion_time_label,
                            &backup_in_progress,
                            &backup_completed,
                            &backup_completion_time,
                            &progress_button_shown,
                            &progress_button,
                            &current_backup_started_toast,
                            &current_backup_completed_toast,
                            &current_phase,
                            &phase_history,
                            &current_run_id,
                            rule_uuid,
                            run_id,
                            current_subvolume_index,
                            total_subvolumes,
                            current_subvolume,
                            current_phase_index,
                            total_phases,
                            current_phase_str,
                            bytes_transferred,
                            total_bytes,
                            transfer_rate_mb,
                            completed
                        );
                        glib::ControlFlow::Continue
                    },
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        // No data available right now, continue polling
                        glib::ControlFlow::Continue
                    },
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        eprintln!("DEBUG: Progress channel disconnected, stopping receiver");
                        glib::ControlFlow::Break
                    }
                }
            });
            
            // Set up deletion progress receiver
            glib::source::idle_add_local(move || {
                match deletion_receiver.try_recv() {
                    Ok((snapshot_path, current_item, total_items, completed, success, error_message)) => {
                        if let Some(obj) = obj_weak.upgrade() {
                            Self::handle_deletion_progress(
                                &obj,
                                &snapshot_path,
                                current_item,
                                total_items,
                                completed,
                                success,
                                &error_message
                            );
                        } else {
                            eprintln!("DEBUG: obj_weak.upgrade() failed - object has been dropped");
                        }
                        glib::ControlFlow::Continue
                    },
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        glib::ControlFlow::Continue
                    },
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        eprintln!("DEBUG: Deletion progress channel disconnected");
                        glib::ControlFlow::Break
                    }
                }
            });
        }
        
        fn update_progress_ui(
            progress_icon: &std::cell::RefCell<Option<CircularProgress>>,
            check_icon: &std::cell::RefCell<Option<gtk::Image>>,
            progress_bar: &gtk::ProgressBar,
            progress_percentage: &gtk::Label,
            current_phase_label: &gtk::Label,
            phase_history_list: &gtk::ListBox,
            progress_stack: &gtk::Stack,
            _completion_status_label: &gtk::Label,
            completion_time_label: &gtk::Label,
            backup_in_progress: &std::cell::RefCell<bool>,
            backup_completed: &std::cell::RefCell<bool>,
            backup_completion_time: &std::cell::RefCell<Option<String>>,
            progress_button_shown: &std::cell::RefCell<bool>,
            progress_button: &gtk::MenuButton,
            current_backup_started_toast: &std::cell::RefCell<Option<adw::Toast>>,
            current_backup_completed_toast: &std::cell::RefCell<Option<adw::Toast>>,
            _current_phase: &std::cell::RefCell<String>,
            phase_history: &std::cell::RefCell<Vec<(String, String)>>,
            current_run_id: &std::cell::RefCell<Option<String>>,
            _rule_uuid: String,
            run_id: String,
            current_subvolume_index: u32,
            total_subvolumes: u32,
            current_subvolume: String,
            current_phase_index: u32,
            total_phases: u32,
            current_phase_str: String,
            bytes_transferred: Option<u64>,
            total_bytes: Option<u64>,
            transfer_rate_mb: Option<f64>,
            completed: bool,
        ) {
            // Update current run ID if it's new
            let mut stored_run_id = current_run_id.borrow_mut();
            let is_new_session = stored_run_id.as_ref() != Some(&run_id);
            if is_new_session {
                *stored_run_id = Some(run_id.clone());
                // Clear phase history for new session
                phase_history.borrow_mut().clear();
                // Remove all existing phase history items from UI
                while let Some(child) = phase_history_list.first_child() {
                    phase_history_list.remove(&child);
                }
            }
            drop(stored_run_id);
            
            // Update current phase display with subvolume and phase progress
            let phase_display = if total_subvolumes > 1 {
                format!("({}/{}) {}: Phase {}/{} - {}", 
                    current_subvolume_index, total_subvolumes, 
                    current_subvolume, 
                    current_phase_index, total_phases, 
                    current_phase_str)
            } else {
                format!("Phase {}/{} - {}", 
                    current_phase_index, total_phases, 
                    current_phase_str)
            };
            current_phase_label.set_text(&phase_display);
            
            // Add to phase history if phase has changed
            let mut phase_history_vec = phase_history.borrow_mut();
            let should_add_to_history = if let Some((_, last_phase)) = phase_history_vec.last() {
                last_phase != &phase_display
            } else {
                true
            };
            
            if should_add_to_history {
                let timestamp = chrono::Local::now().format("%H:%M:%S").to_string();
                phase_history_vec.push((timestamp.clone(), phase_display.clone()));
                
                // Add to UI
                let row = gtk::ListBoxRow::new();
                let box_widget = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                box_widget.set_margin_start(8);
                box_widget.set_margin_end(8);
                box_widget.set_margin_top(4);
                box_widget.set_margin_bottom(4);
                
                let time_label = gtk::Label::new(Some(&timestamp));
                time_label.set_halign(gtk::Align::Start);
                time_label.add_css_class("monospace");
                time_label.add_css_class("dim-label");
                time_label.set_width_chars(8);
                
                let phase_label = gtk::Label::new(Some(&phase_display));
                phase_label.set_halign(gtk::Align::Start);
                phase_label.set_hexpand(true);
                phase_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                
                box_widget.append(&time_label);
                box_widget.append(&phase_label);
                row.set_child(Some(&box_widget));
                
                phase_history_list.append(&row);
                
                // Auto-scroll to bottom
                if let Some(adj) = phase_history_list.parent()
                    .and_then(|p| p.downcast::<gtk::ScrolledWindow>().ok())
                    .map(|sw| sw.vadjustment()) {
                    adj.set_value(adj.upper() - adj.page_size());
                }
            }
            drop(phase_history_vec);
            
            if completed {
                // Backup completed - only show toast if we were actually in progress
                let was_in_progress = *backup_in_progress.borrow();
                let was_completed = *backup_completed.borrow();
                
                // Only show completion toast if we were in progress and not already completed
                if was_in_progress && !was_completed {
                    *backup_in_progress.borrow_mut() = false;
                    *backup_completed.borrow_mut() = true;
                    
                    // Show backup completed toast only once per run_id
                    let current_stored_run_id = current_run_id.borrow().clone();
                    if current_stored_run_id.as_ref() == Some(&run_id) {
                        // Dismiss backup started toast if it exists
                        if let Some(toast) = current_backup_started_toast.borrow_mut().take() {
                            toast.dismiss();
                        }
                        
                        if let Some(app_window) = progress_button.root().and_then(|w| w.downcast::<crate::ui::widgets::AppWindow>().ok()) {
                            let toast = adw::Toast::new("Backup completed successfully");
                            toast.set_timeout(5);
                            
                            // Store the toast reference
                            *current_backup_completed_toast.borrow_mut() = Some(toast.clone());
                            
                            app_window.toast_overlay().add_toast(toast);
                        }
                        
                        // Clear the current run_id to mark session as completed
                        *current_run_id.borrow_mut() = None;
                    }
                    
                    // Refresh the subvolumes when backup is completed
                    if let Some(app_window) = progress_button.root().and_then(|w| w.downcast::<crate::ui::widgets::AppWindow>().ok()) {
                        if let Some(app) = app_window.application().and_then(|a| a.downcast::<crate::ui::application::Application>().ok()) {
                            if let Some(store) = app.imp().store.get() {
                                if let Err(e) = store.refresh_subvolumes() {
                                    eprintln!("Failed to refresh subvolumes after backup completion: {}", e);
                                }
                            }
                        }
                    }
                    
                    // Update completion time
                    let now = chrono::Local::now();
                    let completion_time = now.format("%H:%M").to_string();
                    completion_time_label.set_text(&format!("Completed at {}", completion_time));
                    *backup_completion_time.borrow_mut() = Some(completion_time);
                    
                    // Switch to completion view in popover
                    progress_stack.set_visible_child_name("completed");
                    
                    // Update progress icon to show completion
                    if let Some(ref check_icon_widget) = *check_icon.borrow() {
                        check_icon_widget.set_visible(true);
                    }
                    if let Some(ref progress_icon_widget) = *progress_icon.borrow() {
                        progress_icon_widget.set_visible(false);
                    }
                }
            } else {
                // Backup in progress
                let was_in_progress = *backup_in_progress.borrow();
                let current_stored_run_id = current_run_id.borrow().clone();
                
                // Only show "started" toast once per run_id when we first start
                if !was_in_progress && current_stored_run_id.as_ref() != Some(&run_id) {
                    *backup_in_progress.borrow_mut() = true;
                    
                    if let Some(app_window) = progress_button.root().and_then(|w| w.downcast::<crate::ui::widgets::AppWindow>().ok()) {
                        let toast = adw::Toast::new("Backup started successfully");
                        toast.set_timeout(3);
                        
                        // Store the toast reference
                        *current_backup_started_toast.borrow_mut() = Some(toast.clone());
                        
                        app_window.toast_overlay().add_toast(toast);
                    }
                }
                
                // Always update to active progress state
                *backup_in_progress.borrow_mut() = true;
                *backup_completed.borrow_mut() = false;
                
                // Switch to progress view in popover
                progress_stack.set_visible_child_name("progress");
                
                // Update progress bar and percentage based on total_bytes availability
                if let Some(total) = total_bytes {
                    // Determinate progress for transfer phase
                    if total > 0 {
                        if let Some(transferred) = bytes_transferred {
                            let fraction = transferred as f64 / total as f64;
                            progress_bar.set_fraction(fraction);
                            let mb_transferred = transferred as f64 / (1024.0 * 1024.0);
                            let mb_total = total as f64 / (1024.0 * 1024.0);
                            if let Some(rate) = transfer_rate_mb {
                                progress_percentage.set_text(&format!("{:.1}% ({:.1}/{:.1} MB at {:.1} MB/s)", 
                                    fraction * 100.0, mb_transferred, mb_total, rate));
                            } else {
                                progress_percentage.set_text(&format!("{:.1}% ({:.1}/{:.1} MB)", 
                                    fraction * 100.0, mb_transferred, mb_total));
                            }
                        } else {
                            progress_bar.set_fraction(0.0);
                            let mb_total = total as f64 / (1024.0 * 1024.0);
                            progress_percentage.set_text(&format!("Starting transfer ({:.1} MB)", mb_total));
                        }
                    } else {
                        progress_bar.set_fraction(0.0);
                        progress_percentage.set_text("0%");
                    }
                } else {
                    // Indeterminate progress for non-transfer phases
                    progress_bar.pulse(); // Show pulsing animation
                    if let Some(transferred) = bytes_transferred {
                        let mb_transferred = transferred as f64 / (1024.0 * 1024.0);
                        if let Some(rate) = transfer_rate_mb {
                            if rate > 0.0 {
                                progress_percentage.set_text(&format!("{:.1} MB/s ({:.1} MB)", rate, mb_transferred));
                            } else {
                                progress_percentage.set_text(&format!("{:.1} MB", mb_transferred));
                            }
                        } else {
                            progress_percentage.set_text(&format!("{:.1} MB", mb_transferred));
                        }
                    } else {
                        if let Some(rate) = transfer_rate_mb {
                            if rate > 0.0 {
                                progress_percentage.set_text(&format!("{:.1} MB/s", rate));
                            } else {
                                progress_percentage.set_text("Processing...");
                            }
                        } else {
                            progress_percentage.set_text("Processing...");
                        }
                    }
                }
                
                // Show the progress button if not already visible
                if !*progress_button_shown.borrow() {
                    progress_button.set_visible(true);
                    *progress_button_shown.borrow_mut() = true;
                }
                
                // Update progress icon visibility
                if let Some(ref check_icon_widget) = *check_icon.borrow() {
                    check_icon_widget.set_visible(false);
                }
                if let Some(ref progress_icon_widget) = *progress_icon.borrow() {
                    progress_icon_widget.set_visible(true);
                }
            }
        }
        
        fn handle_deletion_progress(
            obj: &super::AppHeaderBar,
            _snapshot_path: &str,
            current_item: u32,
            total_items: u32,
            completed: bool,
            success: bool,
            error_message: &str,
        ) {
            
            if !success && !error_message.is_empty() {
                eprintln!("DEBUG: Error branch - error: {}", error_message);
                // Dismiss any current progress toast before showing error
                if let Some(toast) = obj.imp().current_deletion_toast.borrow_mut().take() {
                    toast.dismiss();
                }
                
                // Show error toast and track it
                if let Some(app_window) = obj.root().and_then(|w| w.downcast::<crate::ui::widgets::AppWindow>().ok()) {
                    let message = format!("Failed to delete snapshot: {}", error_message);
                    let error_toast = adw::Toast::new(&message);
                    error_toast.set_timeout(5); // 5 seconds timeout
                    
                    // Store reference to error toast (reuse success toast field for simplicity)
                    *obj.imp().current_success_toast.borrow_mut() = Some(error_toast.clone());
                    
                    app_window.toast_overlay().add_toast(error_toast);
                }
            } else if completed {
                eprintln!("DEBUG: Completion branch - current_item={}, total_items={}, success={}", current_item, total_items, success);
                
                // Add delay before dismissing progress toast for all deletions
                // This ensures users can see the progress feedback
                let obj_clone = obj.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                    // Dismiss the progress toast after a brief delay
                    if let Some(toast) = obj_clone.imp().current_deletion_toast.borrow_mut().take() {
                        eprintln!("DEBUG: Dismissing progress toast after delay");
                        toast.dismiss();
                    }
                    
                    // Add another small delay for smooth transition
                    let obj_clone2 = obj_clone.clone();
                    glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                        // Show completion toast
                        if let Some(app_window) = obj_clone2.root().and_then(|w| w.downcast::<crate::ui::widgets::AppWindow>().ok()) {
                            let success_message = if total_items == 1 {
                                "Snapshot deleted successfully".to_string()
                            } else {
                                format!("All {} snapshots deleted successfully", total_items)
                            };
                            let success_toast = adw::Toast::new(&success_message);
                            success_toast.set_timeout(5); // 5 seconds timeout
                            
                            // Store reference to success toast so we can dismiss it if needed
                            *obj_clone2.imp().current_success_toast.borrow_mut() = Some(success_toast.clone());
                            
                            app_window.toast_overlay().add_toast(success_toast);
                        }
                        
                        // Refresh the subvolumes when deletion is completed
                        if let Some(app_window) = obj_clone2.root().and_then(|w| w.downcast::<crate::ui::widgets::AppWindow>().ok()) {
                            if let Some(app) = app_window.application().and_then(|a| a.downcast::<crate::ui::application::Application>().ok()) {
                                if let Some(store) = app.imp().store.get() {
                                    if let Err(e) = store.refresh_subvolumes() {
                                        eprintln!("Failed to refresh subvolumes after deletion completion: {}", e);
                                    }
                                }
                            }
                        }
                    });
                });
            } else {
                eprintln!("DEBUG: In progress branch - current_item={}, total_items={}, completed={}", current_item, total_items, completed);
                
                // Create and track the new progress toast
                if let Some(app_window) = obj.root().and_then(|w| w.downcast::<crate::ui::widgets::AppWindow>().ok()) {
                    let message = if total_items > 1 {
                        format!("Deleting snapshots... ({}/{})", current_item, total_items)
                    } else {
                        "Deleting snapshot...".to_string()
                    };
                    
                    eprintln!("DEBUG: Progress toast message: {}", message);
                    
                    // Only create a new progress toast if we don't have one already
                    // This prevents rapid creation/dismissal for single item deletions
                    if obj.imp().current_deletion_toast.borrow().is_none() {
                        eprintln!("DEBUG: Creating new progress toast");
                        
                        // Dismiss any existing success toast before showing progress toast
                        if let Some(success_toast) = obj.imp().current_success_toast.borrow_mut().take() {
                            eprintln!("DEBUG: Dismissing existing success toast to show new progress toast");
                            success_toast.dismiss();
                        }
                        
                        let toast = adw::Toast::new(&message);
                        toast.set_timeout(10); // Set a reasonable timeout instead of 0
                        
                        // Store reference to the toast so we can dismiss it later
                        *obj.imp().current_deletion_toast.borrow_mut() = Some(toast.clone());
                        
                        app_window.toast_overlay().add_toast(toast);
                        eprintln!("DEBUG: Progress toast created and added to overlay");
                    } else {
                        eprintln!("DEBUG: Updating existing progress toast");
                        // Update the message of existing toast for multi-item progress
                        if let Some(ref toast) = *obj.imp().current_deletion_toast.borrow() {
                            toast.set_title(&message);
                        }
                    }
                } else {
                    eprintln!("DEBUG: Could not find app_window for progress toast");
                }
            }
        }
    }

    impl WidgetImpl for AppHeaderBar {}
    impl BinImpl for AppHeaderBar {}
}

glib::wrapper! {
    pub struct AppHeaderBar(ObjectSubclass<imp::AppHeaderBar>)
    @extends gtk::Widget, adw::Bin,
    @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for AppHeaderBar {
    fn default() -> Self {
        Self::new()
    }
}

impl AppHeaderBar {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn view_switcher_title(&self) -> &adw::ViewSwitcherTitle {
        self.imp().view_switcher_title.as_ref()
    }

    pub fn fs_dropdown(&self) -> &gtk::DropDown {
        self.imp().fs_dropdown.as_ref()
    }

    pub fn switch(&self) -> &gtk::Switch {
        self.imp().switch.as_ref()
    }

    pub fn progress_button(&self) -> &gtk::MenuButton {
        self.imp().progress_button.as_ref()
    }
}
