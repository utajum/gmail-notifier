//! Small IMAP client for Gmail: only the commands this app needs.
//! It uses the `imap-proto` parser, which reads the Gmail thread id (X-GM-THRID).

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use imap_proto::{AttributeValue, MailboxDatum, NameAttribute, Response, Status};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

pub const HOST: &str = "imap.gmail.com";

pub struct FetchedHeader {
    pub uid: u32,
    pub thread_id: Option<u64>,
    pub header: Vec<u8>,
}

pub struct Imap {
    stream: TlsStream<TcpStream>,
    buf: Vec<u8>,
    tag: u32,
}

/// Removes control characters before LOGIN.
pub fn sanitize(s: &str) -> String {
    s.chars().filter(|c| *c as u32 >= 32).collect()
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Imap {
    pub async fn connect() -> Result<Self> {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let tcp = TcpStream::connect((HOST, 993)).await?;
        let stream = TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from(HOST)?, tcp)
            .await?;
        let mut imap = Imap {
            stream,
            buf: Vec::with_capacity(16384),
            tag: 0,
        };
        let ok = imap
            .next(|r| {
                matches!(
                    r,
                    Response::Data {
                        status: Status::Ok,
                        ..
                    }
                )
            })
            .await?;
        if !ok {
            bail!("unexpected IMAP greeting");
        }
        Ok(imap)
    }

    /// Parses the next response, passes it to `f`, and removes it from the buffer.
    async fn next<T>(&mut self, mut f: impl FnMut(&Response) -> T) -> Result<T> {
        loop {
            let parsed = match Response::parse(&self.buf) {
                Ok((rest, resp)) => Some((self.buf.len() - rest.len(), f(&resp))),
                Err(nom::Err::Incomplete(_)) => None,
                Err(_) => {
                    let line = self.buf.split(|&b| b == b'\n').next().unwrap_or_default();
                    bail!(
                        "bad IMAP response: {}",
                        String::from_utf8_lossy(line).trim()
                    );
                }
            };
            match parsed {
                Some((used, out)) => {
                    self.buf.drain(..used);
                    return Ok(out);
                }
                None => {
                    let mut chunk = [0u8; 16384];
                    let n = self.stream.read(&mut chunk).await?;
                    if n == 0 {
                        bail!("connection closed by server");
                    }
                    self.buf.extend_from_slice(&chunk[..n]);
                }
            }
        }
    }

    /// Sends one command. Untagged responses go to `on_data`. NO or BAD is an error.
    async fn run(&mut self, cmd: &str, mut on_data: impl FnMut(&Response)) -> Result<()> {
        self.tag += 1;
        let tag = format!("A{:04}", self.tag);
        self.stream
            .write_all(format!("{tag} {cmd}\r\n").as_bytes())
            .await?;
        self.stream.flush().await?;
        loop {
            let done = self
                .next(|r| match r {
                    Response::Done {
                        tag: t,
                        status,
                        outcome,
                    } if t.0 == tag => Some(match status {
                        Status::Ok => Ok(()),
                        _ => Err(outcome
                            .information
                            .as_deref()
                            .unwrap_or("command failed")
                            .to_string()),
                    }),
                    other => {
                        on_data(other);
                        None
                    }
                })
                .await?;
            if let Some(result) = done {
                return result.map_err(|e| anyhow!(e));
            }
        }
    }

    pub async fn login(&mut self, user: &str, pass: &str) -> Result<()> {
        let cmd = format!(
            "LOGIN {} {}",
            quote(&sanitize(user)),
            quote(&sanitize(pass))
        );
        self.run(&cmd, |_| {}).await
    }

    pub async fn select(&mut self, mailbox: &str) -> Result<()> {
        self.run(&format!("SELECT {}", quote(mailbox)), |_| {})
            .await
    }

    pub async fn uid_search(&mut self, query: &str) -> Result<Vec<u32>> {
        let mut uids = Vec::new();
        self.run(&format!("UID SEARCH {query}"), |r| {
            if let Response::MailboxData(MailboxDatum::Search(v)) = r {
                uids.extend_from_slice(v);
            }
        })
        .await?;
        uids.sort_unstable();
        Ok(uids)
    }

    /// Fetches the Gmail thread id and the From, Subject and Date headers. Does not set \Seen.
    pub async fn uid_fetch_headers(&mut self, uids: &[u32]) -> Result<Vec<FetchedHeader>> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let set: Vec<String> = uids.iter().map(u32::to_string).collect();
        let cmd = format!(
            "UID FETCH {} (X-GM-THRID BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)])",
            set.join(",")
        );
        let mut out: BTreeMap<u32, FetchedHeader> = BTreeMap::new();
        self.run(&cmd, |r| {
            let Response::Fetch(_, attrs) = r else { return };
            let mut uid = 0;
            let mut thread_id = None;
            let mut header = None;
            for a in attrs {
                match a {
                    AttributeValue::Uid(u) => uid = *u,
                    AttributeValue::GmailThrId(t) => thread_id = Some(*t),
                    AttributeValue::BodySection { data: Some(d), .. } => header = Some(d.to_vec()),
                    _ => {}
                }
            }
            if let (true, Some(header)) = (uid != 0, header) {
                out.insert(
                    uid,
                    FetchedHeader {
                        uid,
                        thread_id,
                        header,
                    },
                );
            }
        })
        .await?;
        Ok(out.into_values().collect())
    }

    /// Name of the mailbox with the \Trash special-use flag. Gmail localizes this name.
    pub async fn trash_mailbox(&mut self) -> Result<Option<String>> {
        let mut found = None;
        self.run(r#"LIST "" "*""#, |r| {
            if let Response::MailboxData(MailboxDatum::List(l)) = r
                && l.name_attributes
                    .iter()
                    .any(|a| matches!(a, NameAttribute::Trash))
            {
                found = Some(l.name.to_string());
            }
        })
        .await?;
        Ok(found)
    }

    pub async fn uid_copy(&mut self, uid: u32, mailbox: &str) -> Result<()> {
        self.run(&format!("UID COPY {uid} {}", quote(mailbox)), |_| {})
            .await
    }

    pub async fn uid_store_deleted(&mut self, uid: u32) -> Result<()> {
        self.run(&format!("UID STORE {uid} +FLAGS (\\Deleted)"), |_| {})
            .await
    }

    pub async fn expunge(&mut self) -> Result<()> {
        self.run("EXPUNGE", |_| {}).await
    }

    pub async fn close(&mut self) -> Result<()> {
        self.run("CLOSE", |_| {}).await
    }

    pub async fn logout(mut self) {
        let _ = self.run("LOGOUT", |_| {}).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_sanitizes() {
        assert_eq!(quote(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(sanitize("ab\ncd\t e\u{7f}"), "abcd e\u{7f}");
    }

    #[test]
    fn parses_gmail_fetch() {
        let data = b"* 3 FETCH (X-GM-THRID 1278455344230334865 UID 42 BODY[HEADER.FIELDS (FROM SUBJECT DATE)] {15}\r\nSubject: hi\r\n\r\n)\r\n";
        let (rest, resp) = Response::parse(data).unwrap();
        assert!(rest.is_empty());
        let Response::Fetch(3, attrs) = resp else {
            panic!()
        };
        assert!(attrs.contains(&AttributeValue::Uid(42)));
        assert!(attrs.contains(&AttributeValue::GmailThrId(1278455344230334865)));
    }

    #[test]
    fn incomplete_literal_waits_for_more() {
        let data = b"* 3 FETCH (UID 42 BODY[HEADER.FIELDS (FROM)] {16}\r\nSubj";
        assert!(matches!(
            Response::parse(data),
            Err(nom::Err::Incomplete(_))
        ));
    }
}
