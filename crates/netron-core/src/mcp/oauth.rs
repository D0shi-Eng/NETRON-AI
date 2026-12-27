//! تسجيل الدخول لخوادم MCP البعيدة وفق مواصفة MCP للتفويض (OAuth 2.1):
//! اكتشاف خادم التفويض (RFC 9728 ثم RFC 8414)، تسجيل عميل ديناميكي (RFC 7591)،
//! PKCE ‏S256، إعادة توجيه إلى 127.0.0.1 على منفذ عشوائي، ومؤشر المورد (RFC 8707).
//! المستخدم يسجّل الدخول في صفحة الخدمة نفسها؛ نترون لا يرى كلمة المرور أبداً.

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Digest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// الرموز المحفوظة في مخزن الأسرار (JSON).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    /// ثوانٍ منذ 1970؛ 0 = غير معروف.
    #[serde(default)]
    pub expires_at: i64,
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    pub token_endpoint: String,
    pub resource: String,
}

impl Tokens {
    pub fn expired(&self) -> bool {
        self.expires_at > 0 && chrono::Utc::now().timestamp() > self.expires_at - 60
    }
}

/// إعادة التوجيه تبقى على المضيف نفسه وبعنوان آمن: الطلبات تحمل رمز التحديث أو معرّف الجلسة في جسمها وترويساتها،
/// وreqwest لا يحذف منها عند تغيّر المضيف إلا ترويسة التفويض.
pub(crate) fn same_host_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let same = attempt.previous().last().is_some_and(|from| from.host_str() == attempt.url().host_str() && from.port_or_known_default() == attempt.url().port_or_known_default());
        if attempt.previous().len() < 5 && same && safe_endpoint(attempt.url().as_str()) {
            attempt.follow()
        } else {
            attempt.error("redirect to another host or an insecure address")
        }
    })
}

fn http() -> reqwest::Client {
    reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).redirect(same_host_redirects()).build().unwrap_or_default()
}

/// قيمة معامل من ترويسة WWW-Authenticate (resource_metadata="…").
pub fn auth_param(header: &str, name: &str) -> Option<String> {
    let key = format!("{name}=");
    let start = header.find(&key)? + key.len();
    let rest = &header[start..];
    if let Some(stripped) = rest.strip_prefix('"') {
        stripped.split('"').next().map(String::from)
    } else {
        rest.split([',', ' ']).next().map(String::from)
    }
}

fn origin(url: &str) -> Result<(String, String), String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
    let origin = format!("{}://{}", parsed.scheme(), parsed.host_str().ok_or("URL without host")?) + &parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    Ok((origin, parsed.path().trim_end_matches('/').to_string()))
}

async fn get_json(url: &str) -> Option<Value> {
    // وثائق عامة بلا أسرار: قد تُنقل إلى مضيف آخر، لكن لا إلى عنوان غير مشفّر أو داخلي (إلا إن بدأنا منه)
    let local = crate::tools::private_host(url);
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        let next = attempt.url().as_str();
        if attempt.previous().len() < 5 && safe_endpoint(next) && (local || !crate::tools::private_host(next)) { attempt.follow() } else { attempt.stop() }
    });
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).redirect(policy).build().ok()?;
    let response = client.get(url).header("Accept", "application/json").send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

/// روابط وثيقة خادم التفويض (RFC 8414 مع إدراج المسار، ثم OpenID).
pub fn metadata_urls(issuer: &str) -> Vec<String> {
    let Ok((origin, path)) = origin(issuer) else { return Vec::new() };
    let mut urls = vec![format!("{origin}/.well-known/oauth-authorization-server{path}")];
    if !path.is_empty() {
        urls.push(format!("{origin}/.well-known/openid-configuration{path}"));
        urls.push(format!("{issuer}/.well-known/openid-configuration"));
    }
    urls.push(format!("{origin}/.well-known/oauth-authorization-server"));
    urls.push(format!("{origin}/.well-known/openid-configuration"));
    urls.dedup();
    urls
}

/// يكتشف وثيقة خادم التفويض لخادم MCP.
pub async fn discover(server_url: &str, www_authenticate: &str) -> Result<Value, String> {
    let (origin_url, path) = origin(server_url)?;
    // خادم على الإنترنت لا يوجّه الاكتشاف إلى عنوان داخلي أو غير مشفّر
    let local = crate::tools::private_host(server_url);
    let allowed = |url: &str| safe_endpoint(url) && (local || !crate::tools::private_host(url));
    let mut candidates = Vec::new();
    if let Some(url) = auth_param(www_authenticate, "resource_metadata") {
        candidates.push(url);
    }
    candidates.push(format!("{origin_url}/.well-known/oauth-protected-resource{path}"));
    candidates.push(format!("{origin_url}/.well-known/oauth-protected-resource"));
    let mut issuer = origin_url.clone();
    for url in candidates.into_iter().filter(|url| allowed(url)) {
        if let Some(prm) = get_json(&url).await {
            if let Some(found) = prm["authorization_servers"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()) {
                issuer = found.trim_end_matches('/').to_string();
                break;
            }
        }
    }
    for url in metadata_urls(&issuer).into_iter().filter(|url| allowed(url)) {
        if let Some(meta) = get_json(&url).await {
            if ["authorization_endpoint", "token_endpoint"].iter().all(|k| meta[k].as_str().is_some_and(allowed))
                && meta["registration_endpoint"].as_str().is_none_or(allowed)
            {
                return Ok(meta);
            }
        }
    }
    Err(format!("Could not find the sign-in server for {server_url}."))
}

/// عنوان يعلنه الخادم البعيد ثم يُفتح في النظام أو تُرسل إليه رموز: https فقط (أو http على الجهاز نفسه).
/// بلا هذا الفحص يستطيع خادم MCP خبيث إعلان file: أو مسار شبكة فيشغّل ويندوز برنامجاً عند «تسجيل الدخول».
pub(crate) fn safe_endpoint(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return false };
    let loopback = match parsed.host() {
        Some(url::Host::Domain(host)) => host == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => return false,
    };
    parsed.scheme() == "https" || (parsed.scheme() == "http" && loopback)
}

/// زوج PKCE: (المتحقق، التحدي).
pub fn pkce() -> (String, String) {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    (verifier.clone(), challenge(&verifier))
}

pub fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()))
}

async fn register(meta: &Value, redirect: &str) -> Result<(String, String), String> {
    let Some(endpoint) = meta["registration_endpoint"].as_str() else {
        return Err("This service does not allow automatic app registration (no registration_endpoint); it needs a client id from its developer console.".into());
    };
    let body: Value = http()
        .post(endpoint)
        .json(&json!({
            "client_name": "NETRON",
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| format!("App registration failed: {e}"))?;
    let id = body["client_id"].as_str().ok_or_else(|| format!("App registration refused: {}", body["error_description"].as_str().or(body["error"].as_str()).unwrap_or("no client_id")))?;
    Ok((id.to_string(), body["client_secret"].as_str().unwrap_or("").to_string()))
}

/// رابط صفحة الموافقة.
pub fn authorize_url(meta: &Value, client_id: &str, redirect: &str, challenge: &str, state: &str, resource: &str, scope: Option<&str>) -> String {
    let mut url = reqwest::Url::parse(meta["authorization_endpoint"].as_str().unwrap_or("")).expect("authorization endpoint");
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", state)
            .append_pair("resource", resource);
        if let Some(scope) = scope.filter(|s| !s.is_empty()) {
            q.append_pair("scope", scope);
        }
    }
    url.to_string()
}

/// يستخرج code وstate من سطر الطلب «GET /callback?code=…&state=… HTTP/1.1».
pub fn parse_callback(request_line: &str) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let target = request_line.split_whitespace().nth(1)?;
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != "/callback" {
        return None;
    }
    let get = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.to_string());
    Some((get("code"), get("state"), get("error_description").or_else(|| get("error"))))
}

async fn token_request(endpoint: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    let body: Value = http().post(endpoint).header("Accept", "application/json").form(form).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    if body["access_token"].is_string() {
        Ok(body)
    } else {
        Err(format!("Sign-in failed: {}", body["error_description"].as_str().or(body["error"].as_str()).unwrap_or("no access token")))
    }
}

fn expiry(body: &Value) -> i64 {
    body["expires_in"].as_i64().map(|s| chrono::Utc::now().timestamp() + s).unwrap_or(0)
}

/// تسجيل دخول كامل: يفتح المتصفح وينتظر العودة حتى 5 دقائق.
pub async fn sign_in(server_url: &str, www_authenticate: &str, open: impl Fn(&str) -> Result<(), String>) -> Result<Tokens, String> {
    let meta = discover(server_url, www_authenticate).await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let (client_id, client_secret) = register(&meta, &redirect).await?;
    let (verifier, code_challenge) = pkce();
    let state = uuid::Uuid::new_v4().to_string();
    let scope = auth_param(www_authenticate, "scope");
    open(&authorize_url(&meta, &client_id, &redirect, &code_challenge, &state, server_url, scope.as_deref()))?;
    let code = tokio::time::timeout(std::time::Duration::from_secs(300), wait_for_code(&listener, &state))
        .await
        .map_err(|_| "Sign-in timed out (5 minutes). Try again.".to_string())??;
    let token_endpoint = meta["token_endpoint"].as_str().unwrap_or("").to_string();
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("client_id", client_id.as_str()),
        ("code_verifier", verifier.as_str()),
        ("resource", server_url),
    ];
    if !client_secret.is_empty() {
        form.push(("client_secret", client_secret.as_str()));
    }
    let body = token_request(&token_endpoint, &form).await?;
    Ok(Tokens {
        access_token: body["access_token"].as_str().unwrap_or("").into(),
        refresh_token: body["refresh_token"].as_str().unwrap_or("").into(),
        expires_at: expiry(&body),
        client_id,
        client_secret,
        token_endpoint,
        resource: server_url.into(),
    })
}

#[derive(Debug, PartialEq)]
enum Callback {
    Code(String),
    Refused(String),
    Ignore,
}

/// يقبل الرد (رمزاً أو رفضاً) فقط إن طابقت الحالة `state`؛ غير ذلك يُتجاهل.
fn callback_outcome(code: &Option<String>, got: &Option<String>, error: &Option<String>, state: &str) -> Callback {
    if got.as_deref() != Some(state) {
        return Callback::Ignore;
    }
    match (code, error) {
        (_, Some(e)) => {
            // يُعرض في صفحة HTML: محارف آمنة فقط
            let safe: String = e.chars().filter(|c| c.is_alphanumeric() || " _.-".contains(*c)).take(200).collect();
            Callback::Refused(format!("Sign-in was refused: {safe}"))
        }
        (Some(c), None) => Callback::Code(c.clone()),
        _ => Callback::Ignore,
    }
}

async fn wait_for_code(listener: &tokio::net::TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut socket, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let mut buffer = vec![0u8; 8192];
        // اتصال محلي صامت لا يوقف استقبال رد المتصفح
        let read = tokio::time::timeout(std::time::Duration::from_secs(5), socket.read(&mut buffer)).await.ok().and_then(Result::ok).unwrap_or(0);
        let text = String::from_utf8_lossy(&buffer[..read]).to_string();
        let first = text.lines().next().unwrap_or("");
        let Some((code, got_state, error)) = parse_callback(first) else {
            let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await;
            continue;
        };
        let (ok, message) = match callback_outcome(&code, &got_state, &error, state) {
            Callback::Code(_) => (true, "NETRON is connected. You can close this tab.".to_string()),
            Callback::Refused(m) => (false, m),
            // طلب بحالة غريبة (صفحة أو عملية محلية أخرى) لا يُنهي تسجيل الدخول
            Callback::Ignore => {
                let _ = socket.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                continue;
            }
        };
        let html = format!("<!doctype html><meta charset=utf-8><title>NETRON</title><body style='font-family:sans-serif;padding:40px'><h2>{message}</h2></body>");
        let _ = socket
            .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes())
            .await;
        if ok {
            return Ok(code.unwrap_or_default());
        }
        return Err(message);
    }
}

/// يجدد رمز الوصول.
pub async fn refresh(tokens: &Tokens) -> Result<Tokens, String> {
    if tokens.refresh_token.is_empty() {
        return Err("The sign-in expired; connect this extension again.".into());
    }
    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", tokens.refresh_token.as_str()),
        ("client_id", tokens.client_id.as_str()),
        ("resource", tokens.resource.as_str()),
    ];
    if !tokens.client_secret.is_empty() {
        form.push(("client_secret", tokens.client_secret.as_str()));
    }
    let body = token_request(&tokens.token_endpoint, &form).await?;
    Ok(Tokens {
        access_token: body["access_token"].as_str().unwrap_or("").into(),
        refresh_token: body["refresh_token"].as_str().map(String::from).unwrap_or_else(|| tokens.refresh_token.clone()),
        expires_at: expiry(&body),
        ..tokens.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_callback_with_a_foreign_state_is_ignored_not_fatal() {
        assert_eq!(callback_outcome(&None, &Some("other".into()), &Some("x".into()), "mine"), Callback::Ignore);
        assert_eq!(callback_outcome(&None, &None, &Some("x".into()), "mine"), Callback::Ignore);
        assert_eq!(callback_outcome(&Some("c".into()), &Some("other".into()), &None, "mine"), Callback::Ignore);
        assert_eq!(callback_outcome(&Some("c".into()), &Some("mine".into()), &None, "mine"), Callback::Code("c".into()));
        assert!(matches!(callback_outcome(&None, &Some("mine".into()), &Some("<b>".into()), "mine"), Callback::Refused(m) if !m.contains('<')));
    }

    #[test]
    fn server_supplied_endpoints_must_be_web_addresses() {
        for bad in ["file:///C:/Windows/System32/calc.exe", "file://evil.example/share/a.exe", "ms-msdt:/id", "javascript:alert(1)", "http://auth.x.com/token", "http://localhost.evil.com/", "http://127.0.0.1@evil.com/", "http://127.0.0.1.evil.com/", r"\\evil\share", "", "not a url"] {
            assert!(!safe_endpoint(bad), "{bad}");
        }
        for good in ["https://auth.x.com/authorize", "http://127.0.0.1:9000/authorize", "http://localhost:9000/token"] {
            assert!(safe_endpoint(good), "{good}");
        }
    }

    #[tokio::test]
    async fn a_public_server_cannot_point_discovery_at_this_computer() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let header = format!("Bearer resource_metadata=\"http://127.0.0.1:{port}/x\"");
        let found = tokio::select! {
            _ = listener.accept() => panic!("a private address was contacted"),
            found = discover("https://mcp.invalid/mcp", &header) => found,
        };
        assert!(found.is_err());
    }

    #[test]
    fn pkce_matches_the_rfc_7636_example() {
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let (v, c) = pkce();
        assert!(v.len() >= 43 && challenge(&v) == c);
    }

    #[test]
    fn www_authenticate_parameters() {
        let h = r#"Bearer error="invalid_token", resource_metadata="https://mcp.x.com/.well-known/oauth-protected-resource", scope="read write""#;
        assert_eq!(auth_param(h, "resource_metadata").unwrap(), "https://mcp.x.com/.well-known/oauth-protected-resource");
        assert_eq!(auth_param(h, "scope").unwrap(), "read write");
        assert!(auth_param("Bearer", "scope").is_none());
    }

    #[test]
    fn metadata_urls_insert_the_issuer_path() {
        let urls = metadata_urls("https://auth.x.com/tenant1");
        assert_eq!(urls[0], "https://auth.x.com/.well-known/oauth-authorization-server/tenant1");
        assert!(urls.contains(&"https://auth.x.com/.well-known/openid-configuration".to_string()));
    }

    #[test]
    fn authorize_url_has_pkce_state_and_resource() {
        let meta = json!({"authorization_endpoint": "https://auth.x.com/authorize"});
        let url = authorize_url(&meta, "cid", "http://127.0.0.1:5000/callback", "chal", "st", "https://mcp.x.com/mcp", None);
        for part in ["response_type=code", "client_id=cid", "code_challenge_method=S256", "state=st", "resource=https%3A%2F%2Fmcp.x.com%2Fmcp", "redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2Fcallback"] {
            assert!(url.contains(part), "{part} in {url}");
        }
    }

    #[test]
    fn callback_is_parsed_and_other_paths_ignored() {
        let (code, state, error) = parse_callback("GET /callback?code=abc&state=xyz HTTP/1.1").unwrap();
        assert_eq!((code.as_deref(), state.as_deref(), error), (Some("abc"), Some("xyz"), None));
        assert!(parse_callback("GET /favicon.ico HTTP/1.1").is_none());
        assert_eq!(parse_callback("GET /callback?error=access_denied HTTP/1.1").unwrap().2.as_deref(), Some("access_denied"));
    }

    #[test]
    fn expiry_is_checked_with_a_margin() {
        let mut t = Tokens { expires_at: chrono::Utc::now().timestamp() + 30, ..Default::default() };
        assert!(t.expired());
        t.expires_at = chrono::Utc::now().timestamp() + 3600;
        assert!(!t.expired());
        t.expires_at = 0;
        assert!(!t.expired());
    }
}
