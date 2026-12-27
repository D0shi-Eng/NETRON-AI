//! فك ترميز رسائل البريد (RFC 2045/2047) بالحد اللازم للتلخيص: عناوين مرمّزة،
//! base64 وquoted-printable، واختيار الجزء النصي من الرسائل متعددة الأجزاء.

use base64::Engine;

/// يفك «=?UTF-8?B?...?=» و«=?utf-8?Q?...?=» داخل عنوان.
pub fn decode_words(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    let mut last_was_word = false;
    while let Some(start) = rest.find("=?") {
        let (before, tail) = rest.split_at(start);
        // المسافة بين كلمتين مرمّزتين تُحذف (RFC 2047 §6.2)
        if !(last_was_word && before.trim().is_empty()) {
            out.push_str(before);
        }
        let Some(decoded) = decode_one(tail) else {
            out.push_str("=?");
            rest = &tail[2..];
            last_was_word = false;
            continue;
        };
        out.push_str(&decoded.0);
        rest = &tail[decoded.1..];
        last_was_word = true;
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_one(text: &str) -> Option<(String, usize)> {
    let body = &text[2..];
    let q1 = body.find('?')?;
    let encoding = body.get(q1 + 1..q1 + 2)?.to_ascii_uppercase();
    if body.get(q1 + 2..q1 + 3)? != "?" {
        return None;
    }
    let data_start = q1 + 3;
    let end = body[data_start..].find("?=")? + data_start;
    let data = &body[data_start..end];
    let bytes = match encoding.as_str() {
        "B" => base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?,
        "Q" => quoted_printable(&data.replace('_', " ")),
        _ => return None,
    };
    Some((String::from_utf8_lossy(&bytes).to_string(), 2 + end + 2))
}

/// quoted-printable: «=D8=A7» ← بايت، «=» في آخر السطر = سطر ناعم.
pub fn quoted_printable(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            if bytes.get(i + 1) == Some(&b'\r') && bytes.get(i + 2) == Some(&b'\n') {
                i += 3;
                continue;
            }
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
                continue;
            }
            if let Some(hex) = text.get(i + 1..i + 3) {
                if let Ok(value) = u8::from_str_radix(hex, 16) {
                    out.push(value);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// رؤوس مقطع MIME (بأسماء صغيرة) مع دمج الأسطر المطوية.
pub fn parse_headers(raw: &str) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in raw.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_lowercase(), value.trim().to_string()));
        }
    }
    headers
}

pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

fn param(value: &str, name: &str) -> Option<String> {
    value.split(';').skip(1).find_map(|part| {
        let (key, val) = part.split_once('=')?;
        (key.trim().eq_ignore_ascii_case(name)).then(|| val.trim().trim_matches('"').to_string())
    })
}

fn decode_body(body: &str, encoding: &str) -> String {
    let bytes = match encoding.to_ascii_lowercase().as_str() {
        "base64" => {
            let clean: String = body.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')).collect();
            // جسم مقصوص: نفك أطول بادئة صالحة
            let usable = clean.len() - clean.len() % 4;
            base64::engine::general_purpose::STANDARD.decode(&clean[..usable]).unwrap_or_default()
        }
        "quoted-printable" => quoted_printable(body),
        _ => body.as_bytes().to_vec(),
    };
    String::from_utf8_lossy(&bytes).to_string()
}

/// يحوّل HTML إلى نص مقروء تقريبي.
pub fn html_to_text(html: &str) -> String {
    // ASCII فقط: to_lowercase يغيّر طول محارف مثل ‎İ‎ فتختلف الفهارس وينهار القص
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if lower[i..].starts_with("<style") || lower[i..].starts_with("<script") {
            let close = if lower[i..].starts_with("<style") { "</style>" } else { "</script>" };
            i = lower[i..].find(close).map(|p| i + p + close.len()).unwrap_or(bytes.len());
            continue;
        }
        if bytes[i] == b'<' {
            let end = html[i..].find('>').map(|p| i + p + 1).unwrap_or(bytes.len());
            let tag = &lower[i..end];
            if tag.starts_with("<br") || tag.starts_with("<p") || tag.starts_with("</p") || tag.starts_with("<div") || tag.starts_with("<tr") || tag.starts_with("<li") {
                out.push('\n');
            }
            i = end;
            continue;
        }
        let next = html[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
        out.push_str(&html[i..next]);
        i = next;
    }
    let out = out.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'");
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// النص المقروء من جسم رسالة حسب نوعها (يتعامل مع الأجزاء المتداخلة).
pub fn body_text(content_type: &str, encoding: &str, body: &str) -> String {
    let kind = content_type.split(';').next().unwrap_or("text/plain").trim().to_lowercase();
    if kind.starts_with("multipart/") {
        let Some(boundary) = param(content_type, "boundary") else { return String::new() };
        let marker = format!("--{boundary}");
        let mut plain = String::new();
        let mut html = String::new();
        for part in body.split(&marker).skip(1) {
            if part.starts_with("--") {
                break;
            }
            let part = part.trim_start_matches(['\r', '\n']);
            let (head, content) = part.split_once("\r\n\r\n").or_else(|| part.split_once("\n\n")).unwrap_or((part, ""));
            let headers = parse_headers(head);
            let ctype = header(&headers, "content-type").unwrap_or("text/plain");
            let cenc = header(&headers, "content-transfer-encoding").unwrap_or("7bit");
            if header(&headers, "content-disposition").is_some_and(|d| d.to_lowercase().starts_with("attachment")) {
                continue;
            }
            let text = body_text(ctype, cenc, content);
            let lower = ctype.to_lowercase();
            if (lower.starts_with("text/plain") || lower.starts_with("multipart/")) && plain.is_empty() {
                plain = text;
            } else if lower.starts_with("text/html") && html.is_empty() {
                html = text;
            }
        }
        return if plain.trim().is_empty() { html } else { plain };
    }
    let text = decode_body(body, encoding);
    if kind == "text/html" { html_to_text(&text) } else { text.trim().to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_arabic_subject_is_decoded() {
        // «مرحبا» بترميز base64 وUTF-8
        assert_eq!(decode_words("=?UTF-8?B?2YXYsdit2KjYpw==?="), "مرحبا");
        assert_eq!(decode_words("=?utf-8?Q?Caf=C3=A9_menu?= today"), "Café menu today");
        assert_eq!(decode_words("Plain subject"), "Plain subject");
    }

    #[test]
    fn multipart_prefers_plain_text_and_skips_attachments() {
        let body = "--b1\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n2YXYsdit2KjYpw==\r\n--b1\r\nContent-Type: text/html\r\n\r\n<p>Hi</p>\r\n--b1\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=a.pdf\r\n\r\nJVBERi0=\r\n--b1--\r\n";
        assert_eq!(body_text("multipart/alternative; boundary=\"b1\"", "7bit", body), "مرحبا");
    }

    #[test]
    fn hostile_characters_never_crash_the_reader() {
        assert_eq!(html_to_text("<p>İİİé</p><b>x</b>"), "İİİé\nx");
        assert_eq!(html_to_text("<p>\u{212a}</p><p>x</p>"), "\u{212a}\nx");
        assert_eq!(body_text("text/plain", "base64", "SGkhéé"), "Hi!");
        for text in ["=?", "=??", "=?a?B?é?=", "<", "<style>é", "é<script"] {
            let _ = (decode_words(text), html_to_text(text), body_text("multipart/mixed; boundary=é", "base64", text));
        }
    }

    #[test]
    fn html_only_mail_becomes_readable_text() {
        let text = body_text("text/html", "quoted-printable", "<html><style>p{}</style><p>Your invoice =\r\nis ready</p><br>Total: 5&nbsp;SAR</html>");
        assert_eq!(text, "Your invoice is ready\nTotal: 5 SAR");
    }
}
