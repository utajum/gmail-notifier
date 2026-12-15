//! Main application: tray, mail state, notifications, snooze, popup and config windows.

use std::collections::HashSet;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use ksni::TrayMethods;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::time::Instant;

use crate::config::{self, Settings};
use crate::email_utils::{self, Email};
use crate::lock::LockFile;
use crate::notify::{self, Action};
use crate::snooze::{SNOOZE_DURATION, Snooze};
use crate::tray::AppTray;
use crate::ui::{ConfigEvent, ConfigInput, MessageSpec, PopupEvent, PopupInput};
use crate::{checker, icon};

const MAX_NOTIFICATIONS: usize = 5;
const NOTIFY_GAP: Duration = Duration::from_millis(300);
const DOUBLE_CLICK: Duration = Duration::from_millis(300);
const RECHECK_AFTER_OPEN: Duration = Duration::from_secs(20);

pub enum Msg {
    Activate { x: i32, y: i32 },
    CheckNow,
    OpenGmail,
    ToggleSnooze,
    SnoozeFromNotification,
    Configure,
    Quit,
    Refresh,
    Checked(Vec<Email>),
    Error(String),
    Popup { generation: u64, event: PopupEvent },
    PopupClosed { generation: u64 },
    DeleteAnswer { ids: Vec<String>, yes: bool },
    Config(ConfigEvent),
    ConfigClosed,
}

struct Popup {
    generation: u64,
    stdin: ChildStdin,
    _child: Child,
}

struct App {
    tx: UnboundedSender<Msg>,
    tray: ksni::Handle<AppTray>,
    settings: Arc<Mutex<Settings>>,
    force: Arc<AtomicBool>,
    checker_started: bool,
    /// Source of truth: one entry per unread mail.
    all_emails: Vec<Email>,
    /// Derived from `all_emails`: one entry per thread.
    current_emails: Vec<Email>,
    notified_thread_ids: HashSet<String>,
    snooze: Snooze,
    is_error: bool,
    popup: Option<Popup>,
    popup_generation: u64,
    config: Option<Child>,
    click_deadline: Option<Instant>,
    click_pos: Option<(i32, i32)>,
}

pub async fn run(settings: Settings, lock: LockFile) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let needs_config =
        settings.username.is_empty() || settings.password.as_deref().unwrap_or_default().is_empty();
    let tray = AppTray {
        tx: tx.clone(),
        base: Arc::new(icon::load_base(icon::SIZE)),
        unread: false,
        error: false,
        snooze: Snooze::default(),
    }
    .assume_sni_available(true)
    .spawn()
    .await
    .context("tray failed to start")?;
    let mut app = App {
        tx,
        tray,
        settings: Arc::new(Mutex::new(settings)),
        force: Arc::new(AtomicBool::new(true)),
        checker_started: false,
        all_emails: Vec::new(),
        current_emails: Vec::new(),
        notified_thread_ids: HashSet::new(),
        snooze: Snooze::default(),
        is_error: false,
        popup: None,
        popup_generation: 0,
        config: None,
        click_deadline: None,
        click_pos: None,
    };
    // The first config dialog comes before the first check.
    if needs_config {
        app.show_config_dialog().await;
    } else {
        app.start_checker();
    }
    loop {
        let deadline = app.click_deadline;
        let msg = tokio::select! {
            m = rx.recv() => m,
            _ = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                app.click_deadline = None;
                app.show_popup(true).await;
                continue;
            }
        };
        let Some(msg) = msg else { break };
        if !app.handle(msg).await {
            break;
        }
    }
    app.popup = None;
    app.config = None;
    lock.release();
    Ok(())
}

impl App {
    /// Returns false to quit.
    async fn handle(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Activate { x, y } => self.on_tray_activated(x, y),
            Msg::CheckNow => self.check_now(),
            Msg::OpenGmail => self.open_gmail(),
            Msg::ToggleSnooze => {
                let snoozed = self.snooze.toggle();
                self.update_snooze_ui(snoozed).await;
            }
            Msg::SnoozeFromNotification => {
                if !self.snooze.is_snoozed() {
                    self.snooze.snooze();
                    self.update_snooze_ui(true).await;
                }
            }
            Msg::Configure => self.show_config_dialog().await,
            Msg::Quit => return false,
            Msg::Refresh => self.update_tray_icon().await,
            Msg::Checked(emails) => self.on_new_emails(emails).await,
            Msg::Error(e) => self.on_error(&e).await,
            Msg::Popup { generation, event } => {
                if self
                    .popup
                    .as_ref()
                    .is_some_and(|p| p.generation == generation)
                {
                    self.on_popup_event(event).await;
                }
            }
            Msg::PopupClosed { generation } => {
                if self
                    .popup
                    .as_ref()
                    .is_some_and(|p| p.generation == generation)
                {
                    self.popup = None;
                }
            }
            Msg::DeleteAnswer { ids, yes } => {
                if yes {
                    self.delete_email(ids).await;
                } else {
                    self.show_popup(false).await;
                }
            }
            Msg::Config(ConfigEvent::TestNotification) => self.test_notification(),
            Msg::Config(ConfigEvent::Saved {
                username,
                password,
                check_interval,
            }) => {
                if let Ok(mut s) = self.settings.lock() {
                    s.username = username;
                    s.password = Some(password);
                    s.check_interval = check_interval;
                    config::save_settings(&s);
                }
            }
            Msg::ConfigClosed => {
                self.config = None;
                self.start_checker();
            }
        }
        true
    }

    fn start_checker(&mut self) {
        if self.checker_started {
            return;
        }
        self.checker_started = true;
        tokio::spawn(checker::run(
            self.settings.clone(),
            self.force.clone(),
            self.tx.clone(),
        ));
    }

    fn settings(&self) -> Settings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    // ---- Tray icon ----

    async fn update_tray_icon(&self) {
        let (unread, error, snooze) = (!self.all_emails.is_empty(), self.is_error, self.snooze);
        self.tray
            .update(move |t| {
                t.unread = unread;
                t.error = error;
                t.snooze = snooze;
            })
            .await;
    }

    /// Single click waits 300 ms for a second click; a double click opens Gmail.
    fn on_tray_activated(&mut self, x: i32, y: i32) {
        if self.click_deadline.take().is_some() {
            self.open_gmail();
        } else {
            self.click_deadline = Some(Instant::now() + DOUBLE_CLICK);
            self.click_pos = Some((x, y));
        }
    }

    // ---- Mail state ----

    async fn update_email_state(&mut self, emails: Vec<Email>) {
        self.all_emails = email_utils::dedup_emails(emails);
        self.current_emails = email_utils::group_by_thread(&self.all_emails);
        self.update_tray_icon().await;
        self.update_popup().await;
    }

    async fn remove_emails_from_state(&mut self, ids: &[String]) {
        self.all_emails = email_utils::remove_emails_by_ids(&self.all_emails, ids);
        self.current_emails = email_utils::group_by_thread(&self.all_emails);
        self.update_tray_icon().await;
    }

    // ---- Mail actions ----

    /// The user opened the mail: hide it now, check the server again after 20 s.
    async fn mark_email_read_locally(&mut self, id: String) {
        self.remove_emails_from_state(&[id]).await;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RECHECK_AFTER_OPEN).await;
            let _ = tx.send(Msg::CheckNow);
        });
    }

    /// Removes the thread locally, shows the popup again, deletes on the server in the background.
    async fn delete_email(&mut self, ids: Vec<String>) {
        self.remove_emails_from_state(&ids).await;
        self.show_popup(false).await;
        let s = self.settings();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let pass = s.password.unwrap_or_default();
            if let Err(e) = checker::delete_emails(&s.username, &pass, &ids).await {
                let _ = tx.send(Msg::Error(format!("Failed to delete thread: {e:#}")));
            }
        });
    }

    fn check_now(&self) {
        self.force.store(true, Ordering::SeqCst);
    }

    fn open_gmail(&self) {
        notify::open_url(self.settings().gmail_url());
    }

    // ---- Popup ----

    async fn show_popup(&mut self, check_mail: bool) {
        self.popup = None;
        if check_mail {
            self.check_now();
        }
        let input = PopupInput {
            emails: email_utils::augment_grouped_with_thread_ids(
                &self.current_emails,
                &self.all_emails,
            ),
            pos: self.click_pos,
        };
        let Some((mut child, mut stdin)) = spawn_ui("popup") else {
            return;
        };
        if write_json_line(&mut stdin, &input).await.is_err() {
            return;
        }
        self.popup_generation += 1;
        let generation = self.popup_generation;
        if let Some(stdout) = child.stdout.take() {
            let tx = self.tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(event) = serde_json::from_str(&line) {
                        let _ = tx.send(Msg::Popup { generation, event });
                    }
                }
                let _ = tx.send(Msg::PopupClosed { generation });
            });
        }
        self.popup = Some(Popup {
            generation,
            stdin,
            _child: child,
        });
    }

    /// Sends the new list to an open popup.
    async fn update_popup(&mut self) {
        let emails =
            email_utils::augment_grouped_with_thread_ids(&self.current_emails, &self.all_emails);
        if let Some(p) = &mut self.popup {
            let input = PopupInput { emails, pos: None };
            if write_json_line(&mut p.stdin, &input).await.is_err() {
                self.popup = None;
            }
        }
    }

    async fn on_popup_event(&mut self, event: PopupEvent) {
        match event {
            PopupEvent::Clicked { id, link } => {
                self.mark_email_read_locally(id).await;
                if !link.is_empty() {
                    notify::open_url(&link);
                }
            }
            PopupEvent::OpenGmail => self.open_gmail(),
            PopupEvent::Delete { ids } => {
                self.popup = None;
                let spec = MessageSpec {
                    title: "Delete Thread".into(),
                    text: "Are you sure you want to delete this thread?".into(),
                    buttons: vec!["Yes".into(), "No".into()],
                    default: Some(0),
                    escape: Some(1),
                    ..Default::default()
                };
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    let yes = ask(&spec).await == Some(0);
                    let _ = tx.send(Msg::DeleteAnswer { ids, yes });
                });
            }
        }
    }

    // ---- Snooze ----

    async fn update_snooze_ui(&mut self, snoozed: bool) {
        self.update_tray_icon().await;
        if snoozed {
            // Redraw the tray when the snooze ends.
            let tx = self.tx.clone();
            let wait =
                Duration::from_secs(self.snooze.remaining_secs() + 1).min(SNOOZE_DURATION * 2);
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                let _ = tx.send(Msg::Refresh);
            });
        }
    }

    // ---- Notifications ----

    async fn on_new_emails(&mut self, emails: Vec<Email>) {
        self.is_error = false;
        self.update_email_state(emails.clone()).await;
        let server: HashSet<String> = emails
            .iter()
            .filter(|e| !e.thread_id.is_empty())
            .map(|e| e.thread_id.clone())
            .collect();
        self.notified_thread_ids.retain(|t| server.contains(t));
        let new: Vec<Email> = emails
            .into_iter()
            .filter(|e| !e.thread_id.is_empty() && !self.notified_thread_ids.contains(&e.thread_id))
            .collect();
        if new.is_empty() || self.snooze.is_snoozed() {
            return;
        }
        self.send_notifications(&new);
        self.notified_thread_ids
            .extend(new.into_iter().map(|e| e.thread_id));
    }

    /// One notification per thread, at most 5, 300 ms apart; then a summary.
    fn send_notifications(&self, new: &[Email]) {
        let grouped = email_utils::group_by_thread(new);
        let shown = grouped.len().min(MAX_NOTIFICATIONS);
        for (i, e) in grouped.iter().take(shown).enumerate() {
            let subject = if e.thread_count > 1 {
                format!("{} ({} unread)", e.subject, e.thread_count)
            } else {
                e.subject.clone()
            };
            let title = format!("New email from {}", e.sender);
            let link = (!e.link.is_empty()).then(|| e.link.clone());
            self.notify_later(NOTIFY_GAP * i as u32, title, subject, link);
        }
        let extra = grouped.len() - shown;
        if extra > 0 {
            let body = format!(
                "And {extra} more new email{}...",
                if extra > 1 { "s" } else { "" }
            );
            self.notify_later(NOTIFY_GAP * shown as u32, "New Emails".into(), body, None);
        }
    }

    fn notify_later(&self, delay: Duration, title: String, body: String, link: Option<String>) {
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            match notify::system_notification(&title, &body, link.as_deref(), true).await {
                Some(Action::Open) => {
                    notify::open_url(link.as_deref().unwrap_or(notify::DEFAULT_OPEN_URL))
                }
                Some(Action::Snooze) => {
                    let _ = tx.send(Msg::SnoozeFromNotification);
                }
                None => {}
            }
        });
    }

    async fn on_error(&mut self, error: &str) {
        self.is_error = true;
        self.update_tray_icon().await;
        notify::tray_message("Gmail Notifier Error", error, true);
    }

    // ---- Configuration ----

    async fn show_config_dialog(&mut self) {
        if self.config.is_some() {
            return;
        }
        let s = self.settings();
        let input = ConfigInput {
            username: s.username,
            password: s.password.unwrap_or_default(),
            check_interval: s.check_interval,
        };
        let Some((mut child, mut stdin)) = spawn_ui("config") else {
            self.start_checker();
            return;
        };
        if write_json_line(&mut stdin, &input).await.is_err() {
            self.start_checker();
            return;
        }
        drop(stdin);
        let tx = self.tx.clone();
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(event) = serde_json::from_str(&line) {
                        let _ = tx.send(Msg::Config(event));
                    }
                }
                let _ = tx.send(Msg::ConfigClosed);
            });
        }
        self.config = Some(child);
    }

    fn test_notification(&self) {
        let title = "New email from John Doe";
        let body = "Meeting tomorrow at 10am - Project Review";
        tokio::spawn(async move {
            if notify::system_notification(title, body, None, false).await == Some(Action::Open) {
                notify::open_url(notify::DEFAULT_OPEN_URL);
            }
        });
    }
}

/// Starts this program as a window process (`--ui <kind>`).
fn spawn_ui(kind: &str) -> Option<(Child, ChildStdin)> {
    let exe = std::env::current_exe().ok()?;
    let mut child = Command::new(exe)
        .args(["--ui", kind])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let stdin = child.stdin.take()?;
    Some((child, stdin))
}

async fn write_json_line<T: serde::Serialize>(stdin: &mut ChildStdin, value: &T) -> Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    stdin.write_all(&line).await?;
    stdin.flush().await?;
    Ok(())
}

/// Shows a message box window. Returns the index of the clicked button.
pub async fn ask(spec: &MessageSpec) -> Option<usize> {
    let (child, mut stdin) = spawn_ui("message")?;
    write_json_line(&mut stdin, spec).await.ok()?;
    drop(stdin);
    let out = child.wait_with_output().await.ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}
