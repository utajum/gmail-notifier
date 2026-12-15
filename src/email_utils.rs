//! Pure functions on the mail list: dedup, group by thread, thread ids, remove.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Email {
    /// IMAP UID.
    pub id: String,
    pub subject: String,
    pub sender: String,
    pub link: String,
    pub timestamp: f64,
    /// Gmail thread id in hex, or empty.
    pub thread_id: String,
    /// Unread mails in the thread. Set by [`group_by_thread`].
    #[serde(default)]
    pub thread_count: usize,
    /// All mail ids of the thread. Set by [`augment_grouped_with_thread_ids`].
    #[serde(default)]
    pub thread_email_ids: Vec<String>,
}

fn newest_first(emails: &mut [Email]) {
    emails.sort_by(|a, b| b.timestamp.total_cmp(&a.timestamp));
}

/// Removes duplicate ids and sorts newest first.
pub fn dedup_emails(emails: Vec<Email>) -> Vec<Email> {
    let mut seen = HashSet::new();
    let mut out: Vec<Email> = emails
        .into_iter()
        .filter(|e| !e.id.is_empty() && seen.insert(e.id.clone()))
        .collect();
    newest_first(&mut out);
    out
}

/// One entry per thread: the newest mail, with `thread_count`. Newest thread first.
pub fn group_by_thread(emails: &[Email]) -> Vec<Email> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut threads: Vec<Vec<&Email>> = Vec::new();
    for e in emails {
        let key = if e.thread_id.is_empty() {
            format!("_no_thread_{}", e.id)
        } else {
            e.thread_id.clone()
        };
        let i = *index.entry(key).or_insert_with(|| {
            threads.push(Vec::new());
            threads.len() - 1
        });
        threads[i].push(e);
    }
    let mut grouped: Vec<Email> = threads
        .into_iter()
        .map(|mut t| {
            t.sort_by(|a, b| b.timestamp.total_cmp(&a.timestamp));
            let mut newest = t[0].clone();
            newest.thread_count = t.len();
            newest
        })
        .collect();
    newest_first(&mut grouped);
    grouped
}

/// All mail ids in the thread of `email_id`, or only `email_id` if it has no thread.
pub fn find_thread_email_ids(emails: &[Email], email_id: &str) -> Vec<String> {
    let thread = emails
        .iter()
        .find(|e| e.id == email_id)
        .map(|e| e.thread_id.as_str());
    match thread {
        Some(t) if !t.is_empty() => emails
            .iter()
            .filter(|e| e.thread_id == t)
            .map(|e| e.id.clone())
            .collect(),
        _ => vec![email_id.to_string()],
    }
}

/// Adds `thread_email_ids` to each grouped mail.
pub fn augment_grouped_with_thread_ids(grouped: &[Email], all: &[Email]) -> Vec<Email> {
    grouped
        .iter()
        .map(|g| {
            let mut e = g.clone();
            e.thread_email_ids = find_thread_email_ids(all, &g.id);
            e
        })
        .collect()
}

pub fn remove_emails_by_ids(emails: &[Email], ids: &[String]) -> Vec<Email> {
    let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
    emails
        .iter()
        .filter(|e| !ids.contains(e.id.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(id: &str, thread: &str, ts: f64) -> Email {
        Email {
            id: id.into(),
            thread_id: thread.into(),
            timestamp: ts,
            subject: format!("s{id}"),
            ..Default::default()
        }
    }

    #[test]
    fn dedup_keeps_first_and_sorts() {
        let out = dedup_emails(vec![
            mail("1", "a", 1.0),
            mail("2", "a", 3.0),
            mail("1", "b", 9.0),
        ]);
        assert_eq!(
            out.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["2", "1"]
        );
        assert_eq!(out[1].thread_id, "a");
    }

    #[test]
    fn groups_by_thread_with_count() {
        let all = vec![
            mail("1", "a", 1.0),
            mail("2", "a", 5.0),
            mail("3", "b", 3.0),
            mail("4", "", 4.0),
        ];
        let g = group_by_thread(&all);
        let view: Vec<(&str, usize)> = g.iter().map(|e| (e.id.as_str(), e.thread_count)).collect();
        assert_eq!(view, [("2", 2), ("4", 1), ("3", 1)]);
    }

    #[test]
    fn mails_without_thread_stay_apart() {
        let g = group_by_thread(&[mail("1", "", 1.0), mail("2", "", 2.0)]);
        assert_eq!(g.len(), 2);
    }

    #[test]
    fn thread_ids_and_augment() {
        let all = vec![mail("1", "a", 1.0), mail("2", "a", 5.0), mail("3", "", 3.0)];
        assert_eq!(find_thread_email_ids(&all, "1"), ["1", "2"]);
        assert_eq!(find_thread_email_ids(&all, "3"), ["3"]);
        assert_eq!(find_thread_email_ids(&all, "9"), ["9"]);
        let aug = augment_grouped_with_thread_ids(&group_by_thread(&all), &all);
        assert_eq!(aug[0].thread_email_ids, ["1", "2"]);
    }

    #[test]
    fn removes_by_ids() {
        let all = vec![mail("1", "a", 1.0), mail("2", "a", 5.0), mail("3", "", 3.0)];
        let left = remove_emails_by_ids(&all, &["1".into(), "2".into()]);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "3");
    }
}
