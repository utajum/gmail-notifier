//! Mail check over IMAP: unread inbox mail of the last 3 days, plus delete to Trash.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, bail};
use chrono::{Datelike, Local, TimeDelta};
use mail_parser::MessageParser;
use tokio::sync::mpsc::UnboundedSender;

use crate::app::Msg;
use crate::config::{self, Settings};
use crate::email_utils::Email;
use crate::imap::{FetchedHeader, Imap};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MAX_FETCH: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_TRASH: &str = "[Gmail]/Trash";

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// IMAP date 3 days back, with English month names.
fn since_date() -> String {
    let d = Local::now() - TimeDelta::days(3);
    format!(
        "{:02}-{}-{}",
        d.day(),
        MONTHS[d.month0() as usize],
        d.year()
    )
}

/// Checks every second; runs a check when the interval passed or `force` is set.
pub async fn run(shared: Arc<Mutex<Settings>>, force: Arc<AtomicBool>, tx: UnboundedSender<Msg>) {
    let mut last = shared.lock().map(|s| s.last_check_time).unwrap_or_default();
    loop {
        let current = now();
        let (settings, interval) = match shared.lock() {
            Ok(s) => (s.clone(), s.check_interval as f64),
            Err(_) => return,
        };
        let forced = force.swap(false, Ordering::SeqCst);
        if current - last >= interval || forced {
            match check_emails(&settings).await {
                Ok(Some(emails)) => {
                    let _ = tx.send(Msg::Checked(emails));
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = tx.send(Msg::Error(e));
                }
            }
            if let Ok(mut s) = shared.lock() {
                s.last_check_time = current;
                config::save_settings(&s);
            }
            last = current;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// `Ok(None)`: the server refused the search; no result and no error.
pub async fn check_emails(s: &Settings) -> Result<Option<Vec<Email>>, String> {
    let password = s.password.as_deref().unwrap_or_default();
    if s.username.is_empty() || password.is_empty() {
        return Err("Configuration incomplete. Please configure your Gmail account.".into());
    }
    // Test hook, debug builds only: read the mail list from a JSON file instead of IMAP.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("GMAIL_NOTIFIER_FAKE_EMAILS") {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        return serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| e.to_string());
    }
    let work = fetch_unread(&s.username, password, s.gmail_url());
    match tokio::time::timeout(TIMEOUT, work).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(format!("Error checking emails: {e:#}")),
        Err(_) => Err("Error checking emails: timed out".into()),
    }
}

async fn fetch_unread(user: &str, pass: &str, gmail_url: &str) -> Result<Option<Vec<Email>>> {
    let mut imap = Imap::connect().await?;
    imap.login(user, pass).await?;
    imap.select("INBOX").await?;
    let Ok(uids) = imap
        .uid_search(&format!("(UNSEEN SINCE {})", since_date()))
        .await
    else {
        let _ = imap.close().await;
        imap.logout().await;
        return Ok(None);
    };
    let last = &uids[uids.len().saturating_sub(MAX_FETCH)..];
    let fetched = imap.uid_fetch_headers(last).await?;
    let _ = imap.close().await;
    imap.logout().await;
    let mut emails: Vec<Email> = fetched
        .into_iter()
        .map(|f| to_email(f, gmail_url))
        .collect();
    emails.sort_by(|a, b| b.timestamp.total_cmp(&a.timestamp));
    Ok(Some(emails))
}

fn to_email(f: FetchedHeader, gmail_url: &str) -> Email {
    let msg = MessageParser::default().parse_headers(&f.header);
    let msg = msg.as_ref();
    let subject = msg
        .and_then(|m| m.subject())
        .unwrap_or_default()
        .to_string();
    let sender = msg
        .and_then(|m| m.from())
        .and_then(|l| l.first())
        .map(|m| match (m.name().map(str::trim), m.address()) {
            (Some(n), _) if !n.is_empty() => n.to_string(),
            (_, Some(a)) => a.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default();
    let timestamp = msg
        .and_then(|m| m.date())
        .map_or(0.0, |d| d.to_timestamp() as f64);
    let thread_id = f.thread_id.map(|t| format!("{t:x}")).unwrap_or_default();
    let link = if thread_id.is_empty() {
        gmail_url.to_string()
    } else {
        format!("https://mail.google.com/mail/u/0/#inbox/{thread_id}")
    };
    Email {
        id: f.uid.to_string(),
        subject,
        sender,
        link,
        timestamp,
        thread_id,
        ..Default::default()
    }
}

pub async fn test_connection(user: &str, pass: &str) -> Result<()> {
    let work = async {
        let mut imap = Imap::connect().await?;
        imap.login(user, pass).await?;
        imap.select("INBOX").await?;
        let _ = imap.close().await;
        imap.logout().await;
        Ok(())
    };
    tokio::time::timeout(TIMEOUT, work)
        .await
        .unwrap_or_else(|_| bail!("timed out"))
}

/// Moves mail to the Gmail Trash: UID COPY, UID STORE \Deleted, EXPUNGE.
pub async fn delete_emails(user: &str, pass: &str, ids: &[String]) -> Result<()> {
    let uids: Vec<u32> = ids.iter().filter_map(|i| i.trim().parse().ok()).collect();
    if user.is_empty() || pass.is_empty() || uids.is_empty() {
        return Ok(());
    }
    let work = async {
        let mut imap = Imap::connect().await?;
        imap.login(user, pass).await?;
        imap.select("INBOX").await?;
        let trash = imap
            .trash_mailbox()
            .await
            .ok()
            .flatten()
            .unwrap_or(DEFAULT_TRASH.into());
        let mut failed = 0;
        for uid in uids {
            match imap.uid_copy(uid, &trash).await {
                Ok(()) => imap.uid_store_deleted(uid).await?,
                Err(_) => failed += 1,
            }
        }
        imap.expunge().await?;
        let _ = imap.close().await;
        imap.logout().await;
        if failed > 0 {
            bail!("{failed} mail(s) not moved to {trash}");
        }
        Ok(())
    };
    tokio::time::timeout(TIMEOUT, work)
        .await
        .unwrap_or_else(|_| bail!("timed out"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(text: &str, thread: Option<u64>) -> FetchedHeader {
        FetchedHeader {
            uid: 7,
            thread_id: thread,
            header: text.as_bytes().to_vec(),
        }
    }

    #[test]
    fn builds_email_with_thread_link() {
        let h = "From: =?UTF-8?B?0J/QtdGC0LDRgA==?= <petar@example.mk>\r\nSubject: =?UTF-8?B?0J/RgNC40LzQtdGA?=\r\nDate: Fri, 11 Dec 2026 10:00:00 +0000\r\n\r\n";
        let e = to_email(header(h, Some(0x1abc)), "https://mail.google.com");
        assert_eq!(e.id, "7");
        assert_eq!(e.sender, "\u{41f}\u{435}\u{442}\u{430}\u{440}");
        assert_eq!(e.subject, "\u{41f}\u{440}\u{438}\u{43c}\u{435}\u{440}");
        assert_eq!(e.thread_id, "1abc");
        assert_eq!(e.link, "https://mail.google.com/mail/u/0/#inbox/1abc");
        assert_eq!(e.timestamp, 1_796_983_200.0);
    }

    #[test]
    fn sender_without_name_and_no_thread() {
        let e = to_email(
            header("From: a@x.com\r\n\r\n", None),
            "https://mail.google.com",
        );
        assert_eq!(e.sender, "a@x.com");
        assert_eq!(e.subject, "");
        assert_eq!(e.timestamp, 0.0);
        assert_eq!(e.link, "https://mail.google.com");
    }

    #[test]
    fn since_date_format() {
        let s = since_date();
        let parts: Vec<&str> = s.split('-').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].len(), 2);
        assert!(MONTHS.contains(&parts[1]));
    }
}
