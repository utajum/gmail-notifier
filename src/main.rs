mod app;
mod checker;
mod config;
mod email_utils;
mod icon;
mod imap;
mod lock;
mod notify;
mod snooze;
mod tray;
mod ui;

use lock::LockFile;
use ui::{MessageSpec, MsgIcon};

fn main() {
    // The keyring backend (zbus) builds its own tokio runtime; keep it to one worker.
    unsafe { std::env::set_var("TOKIO_WORKER_THREADS", "1") };
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--ui") {
        std::process::exit(ui::main(args.get(2).map_or("", String::as_str)));
    }
    config::ensure_config_dir();
    let lock = acquire_lock();
    let settings = config::load_settings();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let result = runtime
        .map_err(anyhow::Error::from)
        .and_then(|rt| rt.block_on(app::run(settings, lock)));
    if let Err(e) = result {
        eprintln!("gmail-notifier: {e:#}");
        std::process::exit(1);
    }
}

/// One instance only. Offers "Force Start" for a stale lock.
fn acquire_lock() -> LockFile {
    if let Some(lock) = LockFile::try_lock() {
        return lock;
    }
    let spec = MessageSpec {
        title: config::APP_NAME.into(),
        text: "Another instance of Gmail Notifier seems to be running.".into(),
        informative: "If you are sure it's not running, the lock file might be stale.".into(),
        icon: MsgIcon::Warning,
        buttons: vec!["Force Start".into(), "Exit".into()],
        default: None,
        escape: Some(1),
    };
    if ui::ask_blocking(&spec) != Some(0) {
        std::process::exit(0);
    }
    LockFile::force_remove();
    if let Some(lock) = LockFile::try_lock() {
        return lock;
    }
    ui::ask_blocking(&MessageSpec::ok(
        MsgIcon::Critical,
        "Error",
        "Could not acquire lock even after forcing.",
    ));
    std::process::exit(1);
}
