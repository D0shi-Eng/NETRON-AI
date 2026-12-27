//! عميل IMAP4rev1 مصغّر للقراءة فقط (EXAMINE لا يغيّر حالة «مقروء»):
//! تسجيل دخول بكلمة مرور تطبيق، بحث، وجلب الرؤوس وبداية النص.

use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

use super::mime;
use super::Message;

/// أقصى حجم يُجلب من نص كل رسالة (يكفي للتلخيص).
const BODY_BYTES: usize = 12_000;

/// أقصى سطر وأقصى حرفية يقبلهما العميل من الخادم: الحجم يعلنه الخادم فلا يُحجز بلا حد.
const MAX_LINE: u64 = 4 * 1024 * 1024;
const MAX_LITERAL: usize = 1024 * 1024;

pub struct Session<S> {
    stream: BufReader<S>,
    tag: u32,
}

/// رد أمر: الأسطر النصية والحرفيات ({n}) بالترتيب.
#[derive(Debug, Default)]
pub struct Response {
    pub lines: Vec<String>,
    pub literals: Vec<Vec<u8>>,
}

/// اقتباس نص لأمر IMAP. محارف التحكم (CR/LF/NUL) تُستبدل بمسافة حتى لا يُحقن أمر ثانٍ.
pub fn quote(value: &str) -> String {
    let clean: String = value.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    format!("\"{}\"", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

impl<S: AsyncRead + AsyncWrite + Unpin> Session<S> {
    /// يقرأ التحية ويتحقق أن الخادم جاهز.
    pub async fn start(stream: S) -> Result<Self, String> {
        let mut session = Self { stream: BufReader::new(stream), tag: 0 };
        let greeting = session.read_line().await?;
        if !greeting.starts_with("* OK") && !greeting.starts_with("* PREAUTH") {
            return Err(format!("Mail server refused the connection: {}", greeting.trim()));
        }
        Ok(session)
    }

    async fn read_line(&mut self) -> Result<String, String> {
        let mut line = String::new();
        let read = tokio::time::timeout(std::time::Duration::from_secs(30), (&mut self.stream).take(MAX_LINE).read_line(&mut line))
            .await
            .map_err(|_| "Mail server did not answer in time.".to_string())?
            .map_err(|e| e.to_string())?;
        if read == 0 {
            return Err("Mail server closed the connection.".into());
        }
        if read as u64 >= MAX_LINE {
            return Err("Mail server sent a line that is too long.".into());
        }
        Ok(line)
    }

    /// يرسل أمراً ويجمع الرد حتى السطر الموسوم. NO/BAD = خطأ.
    pub async fn command(&mut self, text: &str) -> Result<Response, String> {
        self.tag += 1;
        let tag = format!("n{}", self.tag);
        self.stream.get_mut().write_all(format!("{tag} {text}\r\n").as_bytes()).await.map_err(|e| e.to_string())?;
        self.stream.get_mut().flush().await.map_err(|e| e.to_string())?;
        let mut response = Response::default();
        loop {
            let line = self.read_line().await?;
            if let Some(size) = literal_size(&line) {
                if size > MAX_LITERAL || response.literals.len() >= 16 {
                    return Err("Mail server sent more data than was asked for.".into());
                }
                let mut buffer = vec![0u8; size];
                self.stream.read_exact(&mut buffer).await.map_err(|e| e.to_string())?;
                response.literals.push(buffer);
            }
            if let Some(status) = line.strip_prefix(&format!("{tag} ")) {
                let status = status.trim().to_string();
                if status.starts_with("OK") {
                    response.lines.push(line);
                    return Ok(response);
                }
                // لا نُظهر الأمر نفسه (قد يحوي كلمة المرور)
                return Err(format!("Mail server: {status}"));
            }
            response.lines.push(line);
        }
    }

    pub async fn login(&mut self, user: &str, password: &str) -> Result<(), String> {
        self.command(&format!("LOGIN {} {}", quote(user), quote(password)))
            .await
            .map(|_| ())
            .map_err(|e| format!("Login failed (check the address and app password): {e}"))
    }

    /// آخر `limit` رسائل من الوارد (الأحدث أولاً). `unread_only` = غير المقروءة فقط.
    pub async fn recent(&mut self, limit: usize, unread_only: bool, query: Option<&str>) -> Result<Vec<Message>, String> {
        self.command("EXAMINE INBOX").await?;
        let criteria = match query {
            Some(q) if !q.trim().is_empty() => format!("CHARSET UTF-8 TEXT {}", quote(q.trim())),
            _ if unread_only => "UNSEEN".to_string(),
            _ => "ALL".to_string(),
        };
        let found = self.command(&format!("UID SEARCH {criteria}")).await?;
        let mut uids: Vec<u64> = found
            .lines
            .iter()
            .filter_map(|l| l.strip_prefix("* SEARCH"))
            .flat_map(|rest| rest.split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<u64>>())
            .collect();
        uids.sort_unstable();
        let picked: Vec<u64> = uids.into_iter().rev().take(limit.clamp(1, 25)).collect();
        let mut messages = Vec::new();
        for uid in picked {
            messages.push(self.fetch(uid).await?);
        }
        Ok(messages)
    }

    pub async fn fetch(&mut self, uid: u64) -> Result<Message, String> {
        let reply = self
            .command(&format!(
                "UID FETCH {uid} (UID FLAGS BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE CONTENT-TYPE CONTENT-TRANSFER-ENCODING)] BODY.PEEK[TEXT]<0.{BODY_BYTES}>)"
            ))
            .await?;
        let flags = reply.lines.iter().find(|l| l.contains("FETCH")).cloned().unwrap_or_default();
        let head = reply.literals.first().map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_default();
        let body = reply.literals.get(1).map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_default();
        let headers = mime::parse_headers(&head);
        let text = mime::body_text(
            mime::header(&headers, "content-type").unwrap_or("text/plain"),
            mime::header(&headers, "content-transfer-encoding").unwrap_or("7bit"),
            &body,
        );
        Ok(Message {
            id: uid.to_string(),
            from: mime::decode_words(mime::header(&headers, "from").unwrap_or("")),
            subject: mime::decode_words(mime::header(&headers, "subject").unwrap_or("")),
            date: mime::header(&headers, "date").unwrap_or("").to_string(),
            unread: !flags.contains("\\Seen"),
            text,
        })
    }

    pub async fn logout(&mut self) {
        let _ = self.command("LOGOUT").await;
    }
}

/// «… {123}\r\n» ← 123.
fn literal_size(line: &str) -> Option<usize> {
    let trimmed = line.trim_end();
    let open = trimmed.rfind('{')?;
    trimmed.ends_with('}').then(|| trimmed[open + 1..trimmed.len() - 1].parse().ok()).flatten()
}

/// اتصال TLS على المنفذ 993 بشهادات Mozilla الجذرية.
pub async fn connect(host: &str, port: u16) -> Result<Session<tokio_rustls::client::TlsStream<tokio::net::TcpStream>>, String> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tcp = tokio::time::timeout(std::time::Duration::from_secs(15), tokio::net::TcpStream::connect((host, port)))
        .await
        .map_err(|_| format!("Could not reach {host}:{port} in time."))?
        .map_err(|e| format!("Could not reach {host}:{port}: {e}"))?;
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let tls = tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name, tcp).await.map_err(|e| format!("TLS with {host} failed: {e}"))?;
    Session::start(tls).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_cannot_smuggle_a_second_imap_command() {
        let q = quote("x\r\nZ1 UID STORE 1:* +FLAGS (Deleted)\r\nZ2 EXPUNGE\0");
        assert!(!q.contains('\r') && !q.contains('\n') && !q.contains('\0'), "{q}");
    }

    /// خادم IMAP وهمي يرد بنص مسجّل.
    async fn fake(script: &'static str) -> Session<tokio::io::DuplexStream> {
        let (client, mut server) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let mut reader = BufReader::new(&mut server);
            let _ = reader.get_mut().write_all(b"* OK ready\r\n").await;
            for reply in script.split("@@") {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    break;
                }
                let tag = line.split(' ').next().unwrap_or("").to_string();
                let body = reply.replace("TAG", &tag);
                let _ = reader.get_mut().write_all(body.as_bytes()).await;
            }
        });
        Session::start(client).await.unwrap()
    }

    #[test]
    fn literal_sizes_and_quoting() {
        assert_eq!(literal_size("* 1 FETCH (BODY[TEXT] {42}\r\n"), Some(42));
        assert_eq!(literal_size("* OK done\r\n"), None);
        assert_eq!(quote("p\"a\\ss"), "\"p\\\"a\\\\ss\"");
    }

    #[tokio::test]
    async fn an_oversized_literal_is_refused_before_allocating() {
        let mut session = fake("* 1 FETCH (BODY[TEXT] {99999999999999}\r\n").await;
        let err = session.command("UID FETCH 1 BODY[TEXT]").await.unwrap_err();
        assert!(err.contains("more data"), "{err}");
    }

    #[tokio::test]
    async fn reads_the_newest_unread_message_without_marking_it() {
        let head = "From: =?UTF-8?B?2YXYrdmF2K8=?= <m@x.sa>\r\nSubject: Invoice\r\nDate: Wed, 19 Nov 2026 08:00:00 +0300\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n";
        let body = "Your invoice is ready.\r\n";
        let script: &'static str = Box::leak(
            format!(
                "TAG OK LOGIN\r\n@@* 3 EXISTS\r\nTAG OK [READ-ONLY] EXAMINE\r\n@@* SEARCH 7 9\r\nTAG OK SEARCH\r\n@@* 2 FETCH (UID 9 FLAGS () BODY[HEADER.FIELDS (FROM)] {{{}}}\r\n{} BODY[TEXT]<0> {{{}}}\r\n{})\r\nTAG OK FETCH\r\n",
                head.len(), head, body.len(), body
            )
            .into_boxed_str(),
        );
        let mut session = fake(script).await;
        session.login("m@x.sa", "app-pass").await.unwrap();
        let messages = session.recent(1, true, None).await.unwrap();
        assert_eq!(messages.len(), 1);
        let m = &messages[0];
        assert_eq!((m.id.as_str(), m.subject.as_str(), m.unread), ("9", "Invoice", true));
        assert!(m.from.starts_with("محمد"));
        assert_eq!(m.text, "Your invoice is ready.");
    }

    #[tokio::test]
    async fn rejected_login_is_reported_without_the_password() {
        let mut session = fake("TAG NO [AUTHENTICATIONFAILED] Invalid credentials\r\n").await;
        let err = session.login("m@x.sa", "secret-pass").await.unwrap_err();
        assert!(err.contains("Invalid credentials") && !err.contains("secret-pass"), "{err}");
    }
}
