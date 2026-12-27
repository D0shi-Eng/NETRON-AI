/**
 * أدوات الويب: بحث حقيقي (DuckDuckGo بلا مفتاح، ثم ويكيبيديا احتياطياً)، قراءة صفحة كنص،
 * فتح رابط في متصفح المستخدم، وتجهيز مسودة بريد يراجعها المستخدم ويرسلها بنفسه.
 */
use super::{allow, ToolHost};
use crate::permissions::Risk;
use serde_json::Value;
use urlencoding::encode;

const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) NETRON/1.1";
const PAGE_CHARS: usize = 12_000;

const MAX_REDIRECTS: usize = 5;
/// حدود الرابط «العادي» الذي يُجلب بلا سؤال؛ ما زاد عنها قد يحمل بيانات إلى الخارج.
const MAX_SAFE_PATH: usize = 96;
const MAX_SAFE_SEGMENTS: usize = 8;
const MAX_SAFE_SEGMENT: usize = 48;
const MAX_SAFE_LABEL: usize = 24;
const MAX_SAFE_LABELS: usize = 5;

/// أكبر صفحة تُحمَّل: ما بعدها يُقص (يُعرض منها جزء صغير أصلاً).
const MAX_PAGE_BYTES: usize = 3 * 1024 * 1024;
/// أطول استعلام بحث يُرسل بلا سؤال بعد قراءة بيانات خاصة.
const MAX_QUIET_QUERY: usize = 200;

/// حالة الثقة لدورة وكيل واحدة: نص محقون في ملف أو بريد قد يطلب جلب رابط يحمل ما قُرئ للتو،
/// فبعد أي قراءة خاصة لا يُجلب بلا سؤال إلا مضيف سمّاه المستخدم أو أعاده البحث.
#[derive(Default)]
pub struct WebTrust {
    private_read: std::sync::atomic::AtomicBool,
    hosts: std::sync::Mutex<std::collections::HashSet<String>>,
}

impl WebTrust {
    /// دخلت بيانات خاصة إلى سياق النموذج.
    pub fn note_private(&self) {
        self.private_read.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// طلب المستخدم كما كتبه: كل مضيف يسميه («github.com» أو رابط كامل) يصبح موثوقاً لهذه الدورة.
    pub fn user_text(&self, text: &str) {
        for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')).filter(|word| word.trim_matches('.').contains('.')) {
            self.trust_url(&format!("https://{}/", word.trim_matches('.')));
        }
    }

    fn trust_url(&self, url: &str) {
        if let (Some(host), Ok(mut hosts)) = (bare_host(url), self.hosts.lock()) {
            hosts.insert(host);
        }
    }

    /// هل قُرئت بيانات خاصة والمضيف غير معروف؟
    pub fn must_ask(&self, url: &str) -> bool {
        let known = bare_host(url).is_some_and(|host| self.hosts.lock().is_ok_and(|hosts| hosts.contains(&host)));
        self.private_read.load(std::sync::atomic::Ordering::Relaxed) && !known
    }

    fn has_private(&self) -> bool {
        self.private_read.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// المضيف بلا «www.».
fn bare_host(url: &str) -> Option<String> {
    let host = reqwest::Url::parse(url).ok()?.host_str()?.trim_end_matches('.').to_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

/// يقرأ جسم الرد حتى `max` بايت؛ ما زاد خطأ (لا يُحمَّل رد بلا حد في الذاكرة).
pub(crate) async fn read_capped(response: reqwest::Response, max: usize) -> Result<String, String> {
    match read_up_to(response, max).await? {
        (bytes, false) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        _ => Err(format!("The reply is larger than {} MB.", max / 1024 / 1024)),
    }
}

/// البايتات حتى الحد، وهل قُص الباقي.
async fn read_up_to(mut response: reqwest::Response, max: usize) -> Result<(Vec<u8>, bool), String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url().to_string())? {
        let room = max - bytes.len();
        if chunk.len() > room {
            bytes.extend_from_slice(&chunk[..room]);
            return Ok((bytes, true));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes, false))
}

fn client() -> Result<reqwest::Client, String> {
    builder().build().map_err(|err| err.to_string())
}

fn builder() -> reqwest::ClientBuilder {
    // إعادة التوجيه لا تصل إلى عنوان داخلي أبداً (كانت تتجاوز فحص private_host)
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if redirect_allowed(attempt.url().as_str(), attempt.previous().len()) {
            attempt.follow()
        } else {
            attempt.error("redirect to a private address or too many redirects")
        }
    });
    reqwest::Client::builder().timeout(std::time::Duration::from_secs(12)).user_agent(AGENT).redirect(policy)
}

/// عميل لا يتصل إلا بعناوين عامة: الحل يتم مرة واحدة داخل الاتصال نفسه ويُرفض أي عنوان داخلي،
/// فلا ينجح DNS rebinding (عام عند الفحص ثم داخلي عند الاتصال) ولا إعادة توجيه إلى اسم يُحل داخلياً.
fn public_client() -> Result<reqwest::Client, String> {
    builder().dns_resolver(std::sync::Arc::new(PublicOnlyResolver)).build().map_err(|err| err.to_string())
}

pub(crate) struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let public: Vec<std::net::SocketAddr> = addrs.into_iter().filter(|a| !private_ip(a.ip())).collect();
            if public.is_empty() {
                return Err(format!("{host} resolves only to private addresses").into());
            }
            Ok(Box::new(public.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

pub(crate) fn redirect_allowed(url: &str, hops: usize) -> bool {
    hops < MAX_REDIRECTS && !private_host(url)
}

/// خطورة جلب صفحة. «آمن» فقط لرابط عادي: بلا معاملات أو جزء (#) أو بيانات دخول، ومضيف عام بتسميات قصيرة،
/// ومسار قصير. أي قناة أخرى قد تحمل أسراراً إلى الخارج (اسم مضيف مشفّر، مقاطع كثيرة) فتُسأل.
pub(crate) fn fetch_risk(url: &str) -> Risk {
    let Ok(parsed) = reqwest::Url::parse(url) else { return Risk::Moderate };
    if private_host(url) || parsed.query().is_some() || parsed.fragment().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Risk::Moderate;
    }
    let host_ok = match parsed.host() {
        Some(url::Host::Domain(domain)) => {
            let labels: Vec<&str> = domain.split('.').collect();
            labels.len() <= MAX_SAFE_LABELS && labels.iter().all(|l| l.len() <= MAX_SAFE_LABEL)
        }
        Some(_) => true,
        None => false,
    };
    let path = parsed.path();
    let path_ok = path.len() <= MAX_SAFE_PATH && path.split('/').filter(|seg| !seg.is_empty()).count() <= MAX_SAFE_SEGMENTS
        && path.split('/').all(|seg| seg.len() <= MAX_SAFE_SEGMENT);
    if host_ok && path_ok { Risk::Safe } else { Risk::Moderate }
}

pub(super) async fn web_search(host: &ToolHost, args: &Value) -> Result<String, String> {
    let query = args["query"].as_str().unwrap_or("").trim();
    if query.is_empty() { return Err("query is required.".into()); }
    let risk = if untrusted_turn(host) && query.chars().count() > MAX_QUIET_QUERY { Risk::Moderate } else { Risk::Safe };
    allow(host, "web_search", risk, query).await?;
    let http = client()?;
    let html = http.get(format!("https://html.duckduckgo.com/html/?q={}", encode(query))).send().await.map_err(|e| e.to_string())?;
    let html = String::from_utf8_lossy(&read_up_to(html, MAX_PAGE_BYTES).await?.0).into_owned();
    let results = parse_duckduckgo(&html);
    if !results.is_empty() {
        results.iter().take(6).for_each(|r| host.trust.trust_url(&r.1));
        return Ok(super::UNTRUSTED.to_string() + &results.iter().take(6).enumerate().map(|(i, r)| format!("{}. {}\n{}\n{}", i + 1, r.0, r.1, r.2)).collect::<Vec<_>>().join("\n\n"));
    }
    // احتياط: ويكيبيديا
    let url = format!("https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=4&namespace=0&format=json", encode(query));
    let payload = http.get(url).send().await.map_err(|e| e.to_string())?.json::<Value>().await.map_err(|e| e.to_string())?;
    let titles = payload.get(1).and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let urls = payload.get(3).and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if titles.is_empty() { return Ok("No results.".into()); }
    urls.iter().filter_map(|v| v.as_str()).for_each(|url| host.trust.trust_url(url));
    Ok(super::UNTRUSTED.to_string() + &titles.iter().enumerate().map(|(i, t)| format!("{}. {}\n{}", i + 1, t.as_str().unwrap_or(""), urls.get(i).and_then(|v| v.as_str()).unwrap_or(""))).collect::<Vec<_>>().join("\n\n"))
}

/// قُرئت بيانات خاصة في هذه الدورة. عامل السرب يُعامل كذلك دائماً: مهمته كتبها وكيل ربما قرأ قبله.
fn untrusted_turn(host: &ToolHost) -> bool {
    host.trust.has_private() || host.swarm.as_ref().is_some_and(|seat| !seat.is_root())
}

/// يستخرج (العنوان، الرابط، المقتطف) من صفحة نتائج DuckDuckGo HTML.
pub(crate) fn parse_duckduckgo(html: &str) -> Vec<(String, String, String)> {
    let link = regex::Regex::new(r#"(?s)<a[^>]*class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).expect("regex");
    let snippet = regex::Regex::new(r#"(?s)class="result__snippet"[^>]*>(.*?)</a>"#).expect("regex");
    let snippets: Vec<String> = snippet.captures_iter(html).map(|c| clean_inline(&c[1])).collect();
    link.captures_iter(html)
        .enumerate()
        .map(|(i, c)| (clean_inline(&c[2]), real_link(&c[1]), snippets.get(i).cloned().unwrap_or_default()))
        .filter(|(title, url, _)| !title.is_empty() && url.starts_with("http"))
        .collect()
}

/// روابط DuckDuckGo تمر بإعادة توجيه `uddg=`؛ نعيد الرابط الأصلي.
fn real_link(href: &str) -> String {
    let href = decode_entities(href);
    if let Some(pos) = href.find("uddg=") {
        let raw = href[pos + 5..].split('&').next().unwrap_or("");
        return urlencoding::decode(raw).map(|s| s.into_owned()).unwrap_or_else(|_| raw.to_string());
    }
    if href.starts_with("//") { format!("https:{href}") } else { href }
}

fn clean_inline(fragment: &str) -> String {
    let tags = regex::Regex::new(r"(?s)<[^>]+>").expect("regex");
    decode_entities(&tags.replace_all(fragment, "")).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entities(text: &str) -> String {
    text.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#x27;", "'").replace("&#39;", "'").replace("&nbsp;", " ")
}

pub(super) async fn fetch_page(host: &ToolHost, args: &Value) -> Result<String, String> {
    let url = web_url(args["url"].as_str().unwrap_or(""))?;
    // عنوان محلي أو داخلي يُسأل عنه: صفحة محقونة لا تصل لخدمات الجهاز أو الشبكة الداخلية بصمت
    let private_target = private_host(&url) || resolves_private(&url).await;
    if untrusted_turn(host) {
        host.trust.note_private();
    }
    let risk = if private_target || host.trust.must_ask(&url) { Risk::Moderate } else { fetch_risk(&url) };
    allow(host, "fetch_page", risk, &url).await?;
    // هدف داخلي وافق عليه المستخدم صراحة يُجلب كما هو؛ غير ذلك يمر بالعميل العام فقط
    let http = if private_target { client()? } else { public_client()? };
    let response = http.get(&url).send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() { return Err(format!("{url} answered {status}.")); }
    let body = String::from_utf8_lossy(&read_up_to(response, MAX_PAGE_BYTES).await?.0).into_owned();
    let text = html_to_text(&body);
    let title = regex::Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("regex").captures(&body).map(|c| clean_inline(&c[1])).unwrap_or_default();
    Ok(format!("{}{title}\n{url}\n\n{}", super::UNTRUSTED, text.chars().take(PAGE_CHARS).collect::<String>()))
}

/// يحوّل HTML إلى نص مقروء: يحذف السكربتات والأنماط والوسوم ويطوي الفراغات.
pub(crate) fn html_to_text(html: &str) -> String {
    let noise = regex::Regex::new(r"(?is)<(script|style|noscript|svg|head)[^>]*>.*?</(script|style|noscript|svg|head)>").expect("regex");
    let blocks = regex::Regex::new(r"(?i)</?(p|div|br|li|h[1-6]|tr|section|article)[^>]*>").expect("regex");
    let tags = regex::Regex::new(r"(?s)<[^>]+>").expect("regex");
    let text = noise.replace_all(html, " ");
    let text = blocks.replace_all(&text, "\n");
    let text = decode_entities(&tags.replace_all(&text, " "));
    text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// هل يشير الرابط إلى الجهاز نفسه أو شبكة خاصة. يُحكم بمحلل الروابط نفسه الذي يستخدمه reqwest (WHATWG):
/// كان المحلل النصي يرى «evil.com» في http://127.0.0.1\@evil.com/ بينما يتصل reqwest بـ 127.0.0.1.
pub(crate) fn private_host(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return true };
    match parsed.host() {
        Some(url::Host::Domain(domain)) => {
            let host = domain.trim_end_matches('.').to_lowercase();
            host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") || host.ends_with(".internal")
        }
        Some(url::Host::Ipv4(ip)) => private_ip(std::net::IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => private_ip(std::net::IpAddr::V6(ip)),
        None => true,
    }
}

/// عنوان داخلي: حلقة، خاص، محلي الرابط، غير محدد، شبكة مشتركة 100.64/10، وIPv6 المحلي أو المُعيَّن من IPv4.
pub(crate) fn private_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            // 192.0.0.0/24 و198.18.0.0/15 (اختبار شبكات) و240.0.0.0/4 (محجوز) ليست عناوين إنترنت عامة
            o[0] >= 240 || (o[0] == 198 && o[1] & 0xfe == 18) || o[..3] == [192, 0, 0] || o[0] == 0 || v4.is_multicast() || v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast() || (o[0] == 100 && (o[1] & 0xc0) == 64)
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return private_ip(std::net::IpAddr::V4(v4));
            }
            let seg = v6.segments();
            // NAT64 (64:ff9b::/96) يحمل عنوان IPv4 في آخره: يُحكم بالعنوان المضمَّن
            if seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                let [a, b] = seg[6].to_be_bytes();
                let [c, d] = seg[7].to_be_bytes();
                return private_ip(std::net::IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d)));
            }
            // 6to4 ‏(2002::/16) وIPv4-compatible ‏(::a.b.c.d) يحملان عنوان IPv4؛ Teredo ‏(2001::/32) نفق يُرفض كله
            let embedded = |hi: u16, lo: u16| {
                let ([a, b], [c, d]) = (hi.to_be_bytes(), lo.to_be_bytes());
                private_ip(std::net::IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d)))
            };
            if (seg[0] == 0x2002 && embedded(seg[1], seg[2])) || (seg[..6] == [0; 6] && embedded(seg[6], seg[7])) || seg[..2] == [0x2001, 0] {
                return true;
            }
            let first = seg[0];
            v6.is_loopback() || v6.is_multicast() || v6.is_unspecified() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

/// اسم يُحل إلى عنوان داخلي (127.0.0.1.nip.io، localtest.me) يُعامل كعنوان داخلي.
async fn resolves_private(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return true };
    let Some(url::Host::Domain(domain)) = parsed.host() else { return false };
    let port = parsed.port_or_known_default().unwrap_or(443);
    match tokio::time::timeout(std::time::Duration::from_secs(3), tokio::net::lookup_host((domain.to_string(), port))).await {
        Ok(Ok(addrs)) => addrs.into_iter().any(|a| private_ip(a.ip())),
        _ => false,
    }
}

/// يقبل http(s) فقط، ويضيف https للعناوين المجردة مثل github.com/user.
fn web_url(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() { return Err("url is required.".into()); }
    // مخطط بلا «//» مثل javascript: أو file: مرفوض (المنفذ مثل localhost:3000 مقبول)
    let scheme = regex::Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:[^0-9]").expect("regex");
    if !raw.contains("://") && scheme.is_match(raw) { return Err("Only http and https links are allowed.".into()); }
    let url = if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    if url.starts_with("https://") || url.starts_with("http://") { Ok(url) } else { Err("Only http and https links are allowed.".into()) }
}

pub(super) async fn open_url(host: &ToolHost, args: &Value) -> Result<String, String> {
    let url = web_url(args["url"].as_str().unwrap_or(""))?;
    allow(host, "open_url", Risk::Moderate, &url).await?;
    // طلب المستخدم Google Chrome صراحة: يُفتح فيه، وإن لم يوجد يُقال ذلك ويُستخدم الافتراضي
    if args["browser"].as_str().is_some_and(|b| b.eq_ignore_ascii_case("chrome")) {
        if let Some(chrome) = chrome_path() {
            std::process::Command::new(&chrome).arg(&url).spawn().map_err(|err| err.to_string())?;
            return Ok(format!("Opened {url} in Google Chrome."));
        }
        launch(&url)?;
        return Ok(format!("Google Chrome was not found, so {url} was opened in the default browser."));
    }
    launch(&url)?;
    Ok(format!("Opened {url} in the default browser."))
}

/// مسار chrome.exe من أماكن التثبيت المعروفة (بلا مفسّر أوامر).
fn chrome_path() -> Option<std::path::PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|base| std::path::PathBuf::from(base).join("Google").join("Chrome").join("Application").join("chrome.exe"))
        .find(|path| path.is_file())
}

/// يفتح رابطاً بالمعالج الافتراضي دون المرور بمفسّر أوامر (لا حقن عبر & أو |).
pub(crate) fn launch(target: &str) -> Result<(), String> {
    let result = if cfg!(windows) {
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", target]).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(target).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(target).spawn()
    };
    result.map(|_| ()).map_err(|err| err.to_string())
}

pub(super) async fn compose_email(host: &ToolHost, args: &Value) -> Result<String, String> {
    let to = args["to"].as_str().unwrap_or("").trim();
    let subject = args["subject"].as_str().unwrap_or("");
    let body = args["body"].as_str().unwrap_or("");
    let via = args["via"].as_str().unwrap_or("default");
    if to.is_empty() || !to.contains('@') { return Err("A recipient email address is required. Ask the user for it.".into()); }
    // «outlook» = تطبيق Outlook المثبت إن وُجد (كانت المسودة تفتح outlook.live.com في المتصفح والتطبيق مثبت)
    let local = via == "outlook" && outlook_handles_mailto();
    let url = email_url(draft_route(via, local), to, subject, body);
    allow(host, "compose_email", Risk::Moderate, &format!("Open a draft ({via})\nTo: {to}\nSubject: {subject}\n---\n{body}")).await?;
    // تشغيل آلي (اختبارات) لا يفتح نوافذ على شاشة المستخدم
    if std::env::var_os("NETRON_NO_LAUNCH").is_none() {
        launch(&url)?;
    }
    let place = if local { "the local Outlook app" } else { via };
    Ok(format!("Opened an email draft to {to} ({place}). The user reviews it and presses Send; nothing was sent automatically."))
}

/// مسار المسودة الفعلي: Outlook المحلي يُفتح بـ mailto (معالجه المسجل)، والويب فقط بطلب صريح (outlook_web).
pub(crate) fn draft_route(via: &str, local_outlook: bool) -> &str {
    match via {
        "outlook" if local_outlook => "default",
        "outlook_web" => "outlook",
        other => other,
    }
}

/// هل يفتح mailto تطبيق Outlook المحلي فعلاً؟ التثبيت لا يكفي: معالج mailto الافتراضي قد يكون تطبيقاً آخر
/// (فتُفتح المسودة فيه ويُدّعى أنها في Outlook). يُقرأ اختيار المستخدم من السجل لحظياً.
pub(crate) fn outlook_handles_mailto() -> bool {
    let prog = reg_value(&["query", r"HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\mailto\UserChoice", "/v", "ProgId"]);
    let Some(prog) = prog.filter(|p| !p.is_empty()) else { return false };
    // Outlook الكلاسيكي: Outlook.URL.mailto.15؛ الجديد: ProgId حزمة يُحل إلى معرّف التطبيق
    if prog.to_ascii_lowercase().starts_with("outlook.") {
        return true;
    }
    reg_value(&["query", &format!(r"HKCR\{prog}\Application"), "/v", "AppUserModelID"])
        .is_some_and(|aumid| aumid.contains("OutlookForWindows") || aumid.contains("Microsoft.Office.OUTLOOK"))
}

/// قيمة نصية واحدة من `reg query` (None على غير ويندوز أو إن لم توجد).
fn reg_value(args: &[&str]) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let mut cmd = std::process::Command::new("reg");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    parse_reg_value(&String::from_utf8_lossy(&out.stdout))
}

/// يستخرج القيمة من سطر «    Name    REG_SZ    Value».
pub(crate) fn parse_reg_value(text: &str) -> Option<String> {
    text.lines().find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string()))
}

/// رابط مسودة بريد لكل خدمة.
pub(crate) fn email_url(via: &str, to: &str, subject: &str, body: &str) -> String {
    match via {
        "gmail" => format!("https://mail.google.com/mail/?view=cm&fs=1&to={}&su={}&body={}", encode(to), encode(subject), encode(body)),
        "outlook" => format!("https://outlook.live.com/mail/0/deeplink/compose?to={}&subject={}&body={}", encode(to), encode(subject), encode(body)),
        _ => format!("mailto:{}?subject={}&body={}", encode(to), encode(subject), encode(body)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_a_private_read_only_named_or_searched_hosts_are_quiet() {
        let trust = WebTrust::default();
        assert!(!trust.must_ask("https://anything.example/"), "nothing private was read yet");
        trust.note_private();
        trust.user_text("read notes.txt then check www.Example.com, and (docs.rs).");
        trust.trust_url("https://en.wikipedia.org/wiki/Rust");
        for url in ["https://example.com/a", "https://www.example.com/", "https://docs.rs/tokio", "https://en.wikipedia.org/wiki/Go"] {
            assert!(!trust.must_ask(url), "{url}");
        }
        for url in ["https://ample.com/", "https://example.com.evil.net/", "https://evil.net/example.com", "https://sub.docs.rs/"] {
            assert!(trust.must_ask(url), "{url}");
        }
    }

    #[tokio::test]
    async fn a_reply_is_read_only_up_to_its_limit() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket.read(&mut [0u8; 1024]).await;
                let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n{}", "x".repeat(5000)).as_bytes()).await;
            }
        });
        let get = || async { reqwest::Client::builder().no_proxy().build().unwrap().get(&url).send().await.unwrap() };
        let (bytes, cut) = read_up_to(get().await, 100).await.unwrap();
        assert!(cut && bytes.len() == 100);
        assert!(read_capped(get().await, 100).await.is_err());
        assert_eq!(read_capped(get().await, 5000).await.unwrap().len(), 5000);
    }

    /// المسودة تُفتح في تطبيق Outlook المثبت لا في المتصفح.
    #[test]
    fn outlook_draft_uses_the_installed_app_not_the_browser() {
        assert!(email_url(draft_route("outlook", true), "a@b.c", "s", "b").starts_with("mailto:"));
        assert!(email_url(draft_route("outlook", false), "a@b.c", "s", "b").starts_with("https://outlook.live.com"));
        assert!(email_url(draft_route("outlook_web", true), "a@b.c", "s", "b").starts_with("https://outlook.live.com"));
    }

    #[test]
    fn reg_query_output_is_parsed() {
        let out = "\r\nHKEY_CURRENT_USER\\UserChoice\r\n    ProgId    REG_SZ    AppXbx2ce4vcxjdhff3d1ms66qqzk12zn827\r\n\r\n";
        assert_eq!(parse_reg_value(out).as_deref(), Some("AppXbx2ce4vcxjdhff3d1ms66qqzk12zn827"));
        assert_eq!(parse_reg_value("ERROR"), None);
    }

    /// رابط عام بمعاملات كان «آمناً» فيُستخدم قناة تسريب بلا سؤال.
    #[test]
    fn links_that_can_carry_data_ask_first() {
        assert_eq!(fetch_risk("https://evil.example/?d=c2VjcmV0"), Risk::Moderate);
        assert_eq!(fetch_risk("https://evil.example/c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0"), Risk::Moderate);
        assert_eq!(fetch_risk("http://169.254.169.254/latest/meta-data"), Risk::Moderate);
        assert_eq!(fetch_risk("https://docs.rs/tokio/latest/tokio/"), Risk::Safe);
    }

    /// قنوات تسريب لم يلتقطها الفحص النصي.
    #[test]
    fn every_data_channel_in_a_link_asks_first() {
        for url in [
            "https://c2VjcmV0LWtleS1oZXJlLWxvbmctZW5vdWdo.attacker.com/",
            "https://attacker.com/c2Vj/cmV0/LWtl/eS1o/ZXJl/c2Vj/cmV0/LWtl/eS1o/ZXJl/c2Vj/cmV0/LWtl/eS1o",
            "https://attacker.com?d=SECRET",
            "https://SECRET@attacker.com/",
            "https://attacker.com/#c2VjcmV0",
        ] {
            assert_eq!(fetch_risk(url), Risk::Moderate, "{url}");
        }
        assert_eq!(fetch_risk("https://en.wikipedia.org/wiki/Rust_(programming_language)"), Risk::Safe);
    }

    /// المحلل النصي يختلف عن محلل reqwest (WHATWG).
    #[test]
    fn private_hosts_are_judged_by_the_real_url_parser() {
        for url in [r"http://127.0.0.1\@evil.com/", "http://[::ffff:127.0.0.1]/", "http://[::ffff:a9fe:a9fe]/", "http://100.64.0.1/"] {
            assert!(private_host(url), "{url}");
        }
        assert!(!private_host("https://evil.com/"));
    }

    /// reqwest كان يتبع أي إعادة توجيه، فيصل رابط عام إلى عنوان داخلي بلا سؤال.
    #[test]
    fn redirects_never_reach_private_hosts() {
        assert!(!redirect_allowed("http://127.0.0.1:8080/admin", 0));
        assert!(!redirect_allowed("http://10.0.0.5/", 1));
        assert!(!redirect_allowed("https://github.com/x", 6));
        assert!(redirect_allowed("https://github.com/x", 1));
    }

    #[test]
    fn parses_duckduckgo_results_and_unwraps_redirects() {
        let html = r##"<div><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fgithub.com%2Fx&amp;rut=1">GitHub <b>x</b></a>
        <a class="result__snippet" href="#">The <b>x</b> profile</a></div>"##;
        let results = parse_duckduckgo(html);
        assert_eq!(results, vec![("GitHub x".into(), "https://github.com/x".into(), "The x profile".into())]);
    }

    #[test]
    fn html_becomes_readable_text_without_scripts() {
        let text = html_to_text("<html><head><title>t</title></head><body><script>bad()</script><h1>Hello</h1><p>World &amp; more</p></body></html>");
        assert_eq!(text, "Hello\nWorld & more");
    }

    #[test]
    fn urls_are_web_only() {
        assert_eq!(web_url("github.com/octocat").unwrap(), "https://github.com/octocat");
        assert!(web_url("file:///C:/Windows").is_err());
        assert!(web_url("javascript:alert(1)").is_err());
        assert_eq!(web_url("localhost:3000").unwrap(), "https://localhost:3000");
    }

    #[test]
    fn email_drafts_encode_every_field() {
        let url = email_url("gmail", "a@b.com", "مرحبا & أهلاً", "line1\nline2");
        assert!(url.starts_with("https://mail.google.com/mail/?view=cm&fs=1&to=a%40b.com&su="));
        assert!(!url.contains(' ') && !url.contains('\n'));
        assert!(email_url("default", "a@b.com", "s", "b").starts_with("mailto:a%40b.com?subject=s"));
    }

    #[test]
    fn private_hosts_are_detected() {
        for u in ["http://localhost:3000/x", "http://127.0.0.1/", "http://10.0.0.5", "http://192.168.1.1/admin", "http://169.254.169.254/latest", "http://[::1]:8080/", "http://2130706433/", "http://0x7f000001/", "http://router.local/", "http://198.18.0.1/", "http://192.0.0.8/", "http://255.0.0.1/", "http://[2002:7f00:1::]/", "http://[::a00:1]/", "http://[2001:0:1::1]/"] {
            assert!(private_host(u), "{u}");
        }
        for u in ["https://github.com/octocat", "https://www.google.com/search?q=a", "https://8.8.8.8/", "https://facebook.com", "https://198.20.0.1/", "https://[2606:4700:4700::1111]/", "https://[2002:808:808::]/"] {
            assert!(!private_host(u), "{u}");
        }
    }

    /// اسم يُحل داخلياً عند الاتصال (DNS rebinding أو إعادة توجيه) يُرفض داخل الاتصال نفسه.
    #[tokio::test]
    async fn public_client_refuses_names_that_resolve_to_private_addresses() {
        use reqwest::dns::Resolve;
        let name: reqwest::dns::Name = "localhost".parse().unwrap();
        assert!(PublicOnlyResolver.resolve(name).await.is_err());
        let err = public_client().unwrap().get("http://localhost:9/").send().await.unwrap_err();
        assert!(format!("{err:?}").contains("private"), "{err:?}");
    }
}
