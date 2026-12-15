//! Configuration dialog (ConfigDialog): account, interval, autostart, tests.

use std::fs;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Vec2};

use super::message::{self, MessageSpec, MsgIcon};
use super::{ConfigEvent, ConfigInput, emit};
use crate::config::{self, APP_NAME};

const HELP: &str = "Note: You must use a specific \"App Password\" for Gmail.\n\
1. Go to your Google Account > Security\n\
2. Enable 2-Step Verification if you haven't already\n\
3. Find \"App passwords\"\n\
4. Generate a new one for \"Mail\" > \"Other (Gmail Notifier)\"";

type TestResult = Arc<Mutex<Option<Result<(), String>>>>;

struct ConfigApp {
    username: String,
    password: String,
    interval: String,
    autostart: bool,
    testing: Option<TestResult>,
    modal: Option<MessageSpec>,
    closing: bool,
}

pub fn run(input: ConfigInput) -> eframe::Result {
    let app = ConfigApp {
        username: input.username,
        password: input.password,
        interval: (input.check_interval / 60).to_string(),
        autostart: config::autostart_path().exists(),
        testing: None,
        modal: None,
        closing: false,
    };
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([440.0, 400.0])
        .with_min_inner_size([400.0, 300.0]);
    let options = super::options("Gmail Notifier - Configuration", viewport);
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            super::setup_fonts(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

fn warning(text: &str) -> MessageSpec {
    MessageSpec::ok(MsgIcon::Warning, "Error", text)
}

/// Minutes x 60, at least 60 s; a bad value gives 300 s.
pub fn parse_interval(text: &str) -> u64 {
    match text.trim().parse::<i64>() {
        Ok(min) => min.saturating_mul(60).max(60) as u64,
        Err(_) => 300,
    }
}

fn write_autostart(enabled: bool) {
    let path = config::autostart_path();
    if !enabled {
        let _ = fs::remove_file(&path);
        return;
    }
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let text = format!(
        "[Desktop Entry]\nName=Gmail Notifier\nComment=Gmail Notifier for KDE\nExec={exe}\nIcon={}\n\
Terminal=false\nType=Application\nCategories=Network;Email;\nStartupNotify=true\nX-GNOME-Autostart-enabled=true\n",
        config::icon_path().display()
    );
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(&path, text);
}

impl ConfigApp {
    fn credentials(&self) -> Option<(String, String)> {
        let user = self.username.trim().to_string();
        (!user.is_empty() && !self.password.is_empty()).then(|| (user, self.password.clone()))
    }

    fn save(&mut self) -> Option<ConfigEvent> {
        let Some((username, password)) = self.credentials() else {
            self.modal = Some(warning("You must enter a valid email and password"));
            return None;
        };
        let check_interval = parse_interval(&self.interval);
        if let Err(e) = config::set_password(&username, &password) {
            let text = format!("Could not save password to system keyring: {e}");
            self.modal = Some(MessageSpec::ok(MsgIcon::Critical, "Keyring Error", &text));
            return None;
        }
        write_autostart(self.autostart);
        Some(ConfigEvent::Saved {
            username,
            password,
            check_interval,
        })
    }

    fn test_connection(&mut self, ctx: &egui::Context) {
        let Some((user, pass)) = self.credentials() else {
            self.modal = Some(warning("You must enter a valid email and password"));
            return;
        };
        let result: TestResult = Arc::new(Mutex::new(None));
        self.testing = Some(result.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let outcome = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|rt| rt.block_on(crate::checker::test_connection(&user, &pass)))
                .map_err(|e| format!("Could not connect to Gmail: {e:#}"));
            if let Ok(mut r) = result.lock() {
                *r = Some(outcome);
            }
            ctx.request_repaint();
        });
    }

    fn poll_test(&mut self) {
        let Some(result) = &self.testing else { return };
        let Some(outcome) = result.lock().ok().and_then(|mut r| r.take()) else {
            return;
        };
        self.testing = None;
        self.modal = Some(match outcome {
            Ok(()) => MessageSpec::ok(
                MsgIcon::Information,
                "Connection Successful",
                "The connection with Gmail has been established successfully.",
            ),
            Err(e) => MessageSpec::ok(MsgIcon::Critical, "Connection Error", &e),
        });
    }

    fn form(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let mut action = None;
        egui::Grid::new("account")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                ui.label("Email:");
                ui.add(egui::TextEdit::singleline(&mut self.username).desired_width(f32::INFINITY));
                ui.end_row();
                ui.label("App Password:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.password)
                        .password(true)
                        .desired_width(f32::INFINITY),
                );
                ui.end_row();
            });
        ui.add_space(8.0);
        ui.add(egui::Label::new(HELP).wrap());
        ui.add_space(8.0);
        egui::Grid::new("interval")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                ui.label("Check every (minutes):");
                ui.add(egui::TextEdit::singleline(&mut self.interval).desired_width(f32::INFINITY));
                ui.end_row();
            });
        ui.add_space(4.0);
        ui.checkbox(&mut self.autostart, "Start automatically with the system");
        ui.add_space(8.0);
        let full = Vec2::new(ui.available_width(), 28.0);
        let testing = self.testing.is_some();
        let label = if testing {
            "Testing..."
        } else {
            "Test Connection"
        };
        if ui
            .add_enabled(!testing, egui::Button::new(label).min_size(full))
            .clicked()
        {
            action = Some("test_connection");
        }
        for (label, name) in [
            ("Test Notification", "test_notification"),
            ("Save", "save"),
            ("Cancel", "cancel"),
        ] {
            ui.add_space(4.0);
            if ui.add(egui::Button::new(label).min_size(full)).clicked() {
                action = Some(name);
            }
        }
        action
    }

    fn close(&mut self, ctx: &egui::Context) {
        self.closing = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for ConfigApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_test();
        let action = egui::CentralPanel::default()
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .show(ui, |ui| self.form(ui))
                    .inner
            })
            .inner;
        if let Some(spec) = &self.modal {
            let spec = spec.clone();
            let modal = egui::Modal::new(egui::Id::unique("message")).show(&ctx, |ui| {
                ui.set_max_width(380.0);
                ui.strong(&spec.title);
                ui.add_space(8.0);
                message::body(ui, &spec)
            });
            if modal.inner.is_some() || modal.should_close() {
                self.modal = None;
            }
            return;
        }
        if self.closing {
            return;
        }
        match action {
            Some("test_connection") => self.test_connection(&ctx),
            Some("test_notification") => emit(&ConfigEvent::TestNotification),
            Some("save") => {
                if let Some(event) = self.save() {
                    emit(&event);
                    self.close(&ctx);
                }
            }
            Some("cancel") => self.close(&ctx),
            _ => {}
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close(&ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_interval;

    #[test]
    fn interval_rules() {
        assert_eq!(parse_interval("5"), 300);
        assert_eq!(parse_interval(" 10 "), 600);
        assert_eq!(parse_interval("0"), 60);
        assert_eq!(parse_interval("-3"), 60);
        assert_eq!(parse_interval("abc"), 300);
        assert_eq!(parse_interval(""), 300);
    }
}
