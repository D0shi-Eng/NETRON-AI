/**
 * مزوّدو النماذج: محلي (أولاما، إل إم ستوديو، متوافق) وسحابي.
 * الرصيد يُعرض فقط عندما تكشفه واجهة المزوّد.
 */
use crate::settings::NetronSettings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    /// بيانات المزوّد التي يجب إعادتها كما هي مع الاستدعاء (Gemini 3: extra_content.google.thought_signature؛
    /// بدونها يرفض الطلب التالي «Function call is missing a thought_signature»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
}

/// صورة مرفقة برسالة (base64 بلا بادئة data:).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImagePart {
    pub mime: String,
    pub data: String,
}

impl ImagePart {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }
}

/// حدود الصور القادمة من الواجهة: أنواع معروفة، حجم معقول، وعدد محدود.
pub const MAX_IMAGES: usize = 6;
pub const MAX_IMAGE_BASE64: usize = 8 * 1024 * 1024;

/// يقرأ صورة أفلتها المستخدم على النافذة (تاوري يعطي المسار فقط). صور فقط، حتى 20MB.
pub fn image_from_file(path: &std::path::Path) -> Result<ImagePart, String> {
    use base64::Engine;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => return Err("Not an image file.".into()),
    };
    let size = std::fs::metadata(path).map_err(|err| err.to_string())?.len();
    if size > 20 * 1024 * 1024 {
        return Err("Image is larger than 20 MB.".into());
    }
    let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
    Ok(ImagePart { mime: mime.into(), data: base64::engine::general_purpose::STANDARD.encode(bytes) })
}

pub fn checked_images(images: Vec<ImagePart>) -> Result<Vec<ImagePart>, String> {
    use base64::Engine;
    if images.len() > MAX_IMAGES {
        return Err(format!("At most {MAX_IMAGES} images per message."));
    }
    images.into_iter().map(|mut image| {
        // يقبل data URL كاملاً أو base64 خاماً
        if let Some((head, data)) = image.data.split_once(";base64,") {
            if let Some(mime) = head.strip_prefix("data:") { image.mime = mime.to_string(); }
            image.data = data.to_string();
        }
        image.mime = image.mime.trim().to_lowercase();
        if !matches!(image.mime.as_str(), "image/jpeg" | "image/png" | "image/webp" | "image/gif") {
            return Err(format!("Unsupported image type: {}", image.mime));
        }
        if image.data.is_empty() || image.data.len() > MAX_IMAGE_BASE64 {
            return Err("Image is empty or larger than 6 MB.".into());
        }
        base64::engine::general_purpose::STANDARD.decode(image.data.get(..64.min(image.data.len() / 4 * 4)).unwrap_or("")).map_err(|_| "Image data is not valid base64.".to_string())?;
        Ok(image)
    }).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// الصور لا تُحفظ في سجل المحادثات (حجم base64)؛ تُرسل مع الطلب الحالي فقط.
    #[serde(skip)]
    pub images: Vec<ImagePart>,
}

impl ChatMessage {
    pub fn text(role: &str, content: impl Into<String>) -> Self {
        Self { role: role.into(), content: content.into(), tool_calls: Vec::new(), tool_call_id: None, images: Vec::new() }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDef>,
    pub temperature: f64,
}

#[derive(Debug, Clone, Default)]
pub struct ChatResult {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    /// قُطع الرد عند حد طول المزوّد: النص ناقص، واستدعاءات أدواته قد تكون ناقصة فلا تُنفَّذ.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountField {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountStatus {
    pub provider_id: String,
    pub configured: bool,
    pub summary: String,
    pub reported: Option<Vec<AccountField>>,
    pub limitation: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalHit {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub models: Vec<ModelInfo>,
}

#[async_trait::async_trait]
pub trait Llm: Send + Sync {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String>;
}

pub struct Reflex;

#[async_trait::async_trait]
impl Llm for Reflex {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        let system = request.messages.iter().filter(|m| m.role == "system").map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        let question = request.messages.iter().rev().find(|m| m.role == "user").map(|m| m.content.as_str()).unwrap_or("");
        Ok(ChatResult { text: reflex_answer(question, &system), ..Default::default() })
    }
}

pub fn reflex_answer(question: &str, system: &str) -> String {
    let arabic = system.contains("Reply language: Arabic") || question.chars().any(|ch| ('\u{0600}'..='\u{06FF}').contains(&ch));
    let q = question.to_lowercase();
    let time = field(system, "Time");
    let weather = field(system, "Weather");
    let stats = field(system, "System");
    if q.contains("weather") || question.contains("طقس") || question.contains("الجو") {
        if weather.is_empty() || weather == "unavailable" {
            return if arabic { "لا توجد قراءة طقس حالياً.".into() } else { "I do not have a weather reading yet.".into() };
        }
        return if arabic { format!("الطقس الآن: {weather}.") } else { format!("The weather is {weather}.") };
    }
    if q.contains("time") || q.contains("date") || question.contains("ساعة") || question.contains("وقت") || question.contains("تاريخ") {
        return if arabic { format!("الوقت الآن {time}.") } else { format!("It is {time}.") };
    }
    if q.contains("cpu") || q.contains("ram") || question.contains("نظام") || question.contains("معالج") {
        return if arabic { format!("حالة الجهاز: {stats}.") } else { format!("System: {stats}.") };
    }
    if q.contains("hello") || q.contains("status") || question.contains("مرحبا") || question.contains("إحاطة") || question.contains("status greeting") {
        let weather_bit = if weather.is_empty() || weather == "unavailable" { String::new() } else if arabic { format!(" الطقس {weather}.") } else { format!(" {weather}.") };
        return if arabic { format!("حاضر. {time}.{weather_bit} كيف أساعدك؟") } else { format!("Good to see you. It is {time}.{weather_bit} What do you need?") };
    }
    if arabic {
        "لا يوجد نموذج لغوي متصل. اربط أولاما أو إل إم ستوديو، أو أضف مفتاح مزوّد. أستطيع قراءة الساعة والطقس وحالة الجهاز.".into()
    } else {
        "No language model is connected. Start Ollama or LM Studio, or add a provider key in Settings. I can still read the clock, weather, and system status.".into()
    }
}

fn field(system: &str, label: &str) -> String {
    system.lines().find_map(|line| line.strip_prefix(&format!("{label}: "))).unwrap_or("").trim().to_string()
}

pub struct OpenAiCompatible {
    pub base: String,
    pub api_key: Option<String>,
    pub extra_headers: Vec<(String, String)>,
}

#[async_trait::async_trait]
impl Llm for OpenAiCompatible {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        let url = format!("{}/chat/completions", self.base.trim_end_matches('/'));
        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(key) = &self.api_key {
            if !crate::mcp::oauth::safe_endpoint(&self.base) {
                return Err(format!("The API key was not sent: {} is not an https address or a server on this computer.", self.base));
            }
            let value = reqwest::header::HeaderValue::from_str(&format!("Bearer {key}")).map_err(|err| err.to_string())?;
            headers.insert(reqwest::header::AUTHORIZATION, value);
        }
        for (name, value) in &self.extra_headers {
            if let (Ok(n), Ok(v)) = (reqwest::header::HeaderName::from_bytes(name.as_bytes()), reqwest::header::HeaderValue::from_str(value)) {
                headers.insert(n, v);
            }
        }
        let key = format!("{}|{}", self.base, request.model);
        let known_text_only = text_only_models().lock().map(|m| m.contains(&key)).unwrap_or(false);
        let mut request = if known_text_only { without_images(&request) } else { request };
        let mut body = openai_body(&request);
        if !takes_temperature(&key, &request.model) {
            drop_temperature(&mut body);
        }
        let client = model_http();
        // ضغط مؤقت أو حد معدل: انتظار ثم إعادة، حتى 3 مرات. كانت تُنهي المهمة الطويلة في منتصفها
        let mut attempt = 0u32;
        loop {
            let reply = exchange(|| client.post(&url).headers(headers.clone()).json(&body)).await?;
            if reply.ok() {
                return finished(parse_openai(&reply.payload), openai_stop(&reply.payload));
            }
            // نموذج نصي رفض لقطة الشاشة: يُعاد الطلب مرة بلا صور ويُتذكر النموذج (كانت المهمة تنتهي بخطأ 400)
            if rejects_images(reply.status, &reply.payload) && request.messages.iter().any(|m| !m.images.is_empty()) {
                if let Ok(mut models) = text_only_models().lock() {
                    models.insert(key.clone());
                }
                request = without_images(&request);
                let plain = body.get("temperature").is_none();
                body = openai_body(&request);
                if plain {
                    drop_temperature(&mut body);
                }
                continue;
            }
            if rejects_temperature(&reply, &body) {
                forget_temperature(&key);
                drop_temperature(&mut body);
                continue;
            }
            if reply.transient() && attempt < 3 {
                attempt += 1;
                tokio::time::sleep(reply.delay(attempt)).await;
                continue;
            }
            return Err(reply.error());
        }
    }
}

/// رد HTTP مقروء من مزوّد. بعض الوسطاء يعيدون الخطأ داخل رد 200، فتُؤخذ حالته من جسمه.
struct Reply {
    status: u16,
    payload: Value,
    retry_after: Option<u64>,
}

impl Reply {
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// ازدحام أو حد معدل يزول بالانتظار، ولم يبدأ التوليد.
    fn transient(&self) -> bool {
        matches!(self.status, 429 | 502 | 503 | 529)
    }

    fn delay(&self, attempt: u32) -> std::time::Duration {
        self.retry_after.map(|s| std::time::Duration::from_secs(s.clamp(1, 60))).unwrap_or_else(|| retry_delay(&self.payload, attempt))
    }

    fn message(&self) -> &str {
        self.payload["error"]["message"].as_str().or_else(|| self.payload["error"].as_str()).unwrap_or("")
    }

    fn error(&self) -> String {
        format!("Provider HTTP {}: {}", self.status, self.payload.to_string().chars().take(400).collect::<String>())
    }
}

/// يرسل الطلب ويقرأ الرد كاملاً. انقطاع القراءة أو رد غير مفهوم خطأ صريح (كان يصبح رداً فارغاً «ناجحاً»).
async fn exchange(make: impl Fn() -> reqwest::RequestBuilder) -> Result<Reply, String> {
    let response = send_retrying(make, &NET_RETRY).await?;
    let mut status = response.status().as_u16();
    let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
    let text = response.text().await.map_err(|err| format!("The provider's reply was interrupted: {err}"))?;
    let good = (200..300).contains(&status);
    let payload = match serde_json::from_str::<Value>(&text) {
        Ok(payload) => payload,
        Err(_) if good => return Err(format!("The provider sent an unreadable reply: {}", text.chars().take(200).collect::<String>())),
        Err(_) => json!({ "error": { "message": text.chars().take(300).collect::<String>() } }),
    };
    if good && !payload["error"].is_null() {
        // خطأ بلا رمز HTTP معروف لا يُعاد طلبه
        status = payload["error"]["code"].as_u64().and_then(|c| u16::try_from(c).ok()).filter(|c| (400..600).contains(c)).unwrap_or(500);
    }
    Ok(Reply { status, payload, retry_after })
}

/// كيف أنهى المزوّد الرد.
#[derive(Debug, PartialEq)]
enum Stop {
    Normal,
    Length,
    Refused(String),
    /// لا رد في الجسم أصلاً.
    Missing,
}

fn openai_stop(payload: &Value) -> Stop {
    let choice = &payload["choices"][0];
    if choice.is_null() {
        return Stop::Missing;
    }
    if let Some(why) = choice["message"]["refusal"].as_str().filter(|w| !w.trim().is_empty()) {
        return Stop::Refused(why.to_string());
    }
    match choice["finish_reason"].as_str() {
        Some("length") => Stop::Length,
        Some("content_filter") => Stop::Refused("blocked by the provider's content filter".into()),
        _ => Stop::Normal,
    }
}

fn anthropic_stop(payload: &Value) -> Stop {
    match payload["stop_reason"].as_str() {
        _ if !payload["content"].is_array() => Stop::Missing,
        Some("max_tokens" | "model_context_window_exceeded") => Stop::Length,
        Some("refusal") => Stop::Refused(payload["stop_details"]["explanation"].as_str().unwrap_or("the model's safety rules").to_string()),
        _ => Stop::Normal,
    }
}

/// الرد مع سبب انتهائه: الرفض والرد الغائب خطآن صريحان، والمقطوع يُعلَّم.
fn finished(mut result: ChatResult, stop: Stop) -> Result<ChatResult, String> {
    match stop {
        Stop::Normal => {}
        Stop::Length => result.truncated = true,
        Stop::Refused(why) => return Err(format!("The model declined this request ({}).", why.chars().take(300).collect::<String>())),
        Stop::Missing => return Err("The provider returned no answer.".into()),
    }
    Ok(result)
}

/// نماذج ترفض «temperature» (نماذج التفكير الحديثة): معروفة بالاسم، أو رفضته في هذه الجلسة.
fn takes_temperature(key: &str, model: &str) -> bool {
    let name = model.rsplit('/').next().unwrap_or(model).to_ascii_lowercase();
    let fixed = if name.starts_with("claude") {
        !anthropic_takes_temperature(&name)
    } else {
        ["o1", "o3", "o4", "gpt-5", "gpt-6"].iter().any(|p| name.starts_with(p))
    };
    !fixed && !no_temperature_models().lock().map(|m| m.contains(key)).unwrap_or(false)
}

/// Claude حتى الجيل 4.6 (وHaiku 4.5) يقبل قيمة غير افتراضية؛ وما بعده يرد 400.
fn anthropic_takes_temperature(name: &str) -> bool {
    name.starts_with("claude-3") || name.starts_with("claude-2") || (["-4-7", "-4-8", "-4-9", "-4.7", "-4.8", "-4.9"].iter().all(|v| !name.contains(v)) && ["opus-4", "sonnet-4", "haiku-4"].iter().any(|v| name.contains(v)))
}

fn rejects_temperature(reply: &Reply, body: &Value) -> bool {
    reply.status == 400 && body.get("temperature").is_some() && reply.message().to_lowercase().contains("temperature")
}

fn drop_temperature(body: &mut Value) {
    if let Some(map) = body.as_object_mut() {
        map.remove("temperature");
    }
}

fn forget_temperature(key: &str) {
    if let Ok(mut models) = no_temperature_models().lock() {
        models.insert(key.to_string());
    }
}

fn no_temperature_models() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static MODELS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    MODELS.get_or_init(Default::default)
}

/// عميل HTTP مشترك للاستعلامات القصيرة (قوائم النماذج، نافذة السياق).
pub(crate) fn http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(90)).build().unwrap_or_else(|_| reqwest::Client::new()))
}

/// أطول انتظار لرد نموذج كامل: نموذج محلي على المعالج أو رد طويل يحتاج دقائق.
const MODEL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(900);

/// عميل طلبات النماذج: اتصال سريع الفشل وانتظار طويل للرد (الردود بلا بث، فمهلة 90 ث كانت تقطع النماذج المحلية).
fn model_http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(15)).timeout(MODEL_TIMEOUT).build().unwrap_or_else(|_| reqwest::Client::new()))
}

/// مهل إعادة المحاولة لفشل الاتصال.
pub(crate) const NET_RETRY: [std::time::Duration; 2] = [std::time::Duration::from_millis(500), std::time::Duration::from_millis(1_500)];

/// يرسل الطلب ويعيده عند فشل الاتصال فقط، بعدد محدود ومهلة متزايدة. طلب وصل الخادم لا يُكرر:
/// انتهاء مهلته لا يعني أنه لم يُنفَّذ أو لم يُحتسب.
/// أي رد HTTP (ومنه 4xx) ليس خطأ شبكة فيُعاد للمستدعي كما هو دون إعادة.
pub(crate) async fn send_retrying<F>(make: F, delays: &[std::time::Duration]) -> Result<reqwest::Response, String>
where
    F: Fn() -> reqwest::RequestBuilder,
{
    let mut attempt = 0usize;
    loop {
        match make().send().await {
            Ok(response) => return Ok(response),
            Err(err) if err.is_connect() && attempt < delays.len() => {
                tokio::time::sleep(delays[attempt]).await;
                attempt += 1;
            }
            Err(err) if err.is_timeout() && !err.is_connect() => return Err("The model did not answer in time.".into()),
            Err(err) => return Err(err.to_string()),
        }
    }
}

/// حد رموز الرد لـ Anthropic حسب النموذج (كان 4096 ثابتاً فيقطع الردود الطويلة للنماذج الحديثة).
/// يمكن فرضه بالمتغير NETRON_ANTHROPIC_MAX_TOKENS.
pub fn anthropic_max_tokens(model: &str) -> u32 {
    if let Some(forced) = std::env::var("NETRON_ANTHROPIC_MAX_TOKENS").ok().and_then(|v| v.trim().parse::<u32>().ok()).filter(|v| *v > 0) {
        return forced;
    }
    anthropic_default_max_tokens(model)
}

fn anthropic_default_max_tokens(model: &str) -> u32 {
    let m = model.to_ascii_lowercase();
    if m.starts_with("claude-3-5") || m.starts_with("claude-3.5") {
        8_192
    } else if m.starts_with("claude-3-") && !m.starts_with("claude-3-7") {
        4_096
    } else {
        // claude-3-7 وما بعدها (4.x وأحدث) تدعم ردوداً أطول بكثير؛ 16k يبقى آمناً دون بث
        16_000
    }
}

/// مهلة إعادة المحاولة: «retryDelay» من جوجل («17s») إن وُجد، وإلا 5/10/20 ث؛ بسقف 60 ث.
pub(crate) fn retry_delay(payload: &Value, attempt: u32) -> std::time::Duration {
    let hinted = payload.to_string().split("\"retryDelay\":\"").nth(1)
        .and_then(|rest| rest.split('s').next())
        .and_then(|n| n.parse::<f64>().ok());
    let secs = hinted.unwrap_or(5.0 * 2f64.powi(attempt as i32 - 1)).clamp(1.0, 60.0);
    std::time::Duration::from_secs_f64(secs)
}

/// رفض الخادم للصور لأن النموذج نصي فقط (Ollama/llama.cpp/OpenAI بصيغ مختلفة).
pub(crate) fn rejects_images(status: u16, payload: &Value) -> bool {
    if status != 400 {
        return false;
    }
    let message = payload["error"]["message"].as_str().or_else(|| payload["error"].as_str()).unwrap_or("").to_lowercase();
    ["multimodal", "does not support image", "image input", "support vision", "vision is not", "no vision"].iter().any(|needle| message.contains(needle))
}

/// نسخة من الطلب بلا صور، مع سطر يقول للنموذج إن الصورة لم تُرسل (فلا يدّعي أنه رآها).
pub(crate) fn without_images(request: &ChatRequest) -> ChatRequest {
    let mut copy = request.clone();
    for message in &mut copy.messages {
        if !message.images.is_empty() {
            message.images.clear();
            message.content.push_str("
[NETRON] An image was attached here, but the image was not sent because this model cannot read images.");
        }
    }
    copy
}

/// نماذج ثبت أنها نصية فقط في هذه الجلسة: لا تُرسل لها صور مجدداً.
fn text_only_models() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static MODELS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    MODELS.get_or_init(Default::default)
}

fn openai_body(request: &ChatRequest) -> Value {
    let messages: Vec<Value> = request.messages.iter().map(|message| {
        if message.role == "tool" {
            json!({ "role": "tool", "content": message.content, "tool_call_id": message.tool_call_id })
        } else if message.role == "assistant" && !message.tool_calls.is_empty() {
            json!({
                "role": "assistant",
                "content": message.content,
                "tool_calls": message.tool_calls.iter().map(|call| {
                    let mut item = json!({
                        "id": call.id,
                        "type": "function",
                        "function": { "name": call.name, "arguments": call.arguments.to_string() }
                    });
                    if let Some(extra) = &call.extra { item["extra_content"] = extra.clone(); }
                    item
                }).collect::<Vec<_>>()
            })
        } else if !message.images.is_empty() {
            // صيغة OpenAI للرؤية (تدعمها Ollama و LM Studio و OpenRouter و Gemini المتوافق)
            let mut parts = vec![json!({ "type": "text", "text": message.content })];
            parts.extend(message.images.iter().map(|image| json!({ "type": "image_url", "image_url": { "url": image.data_url() } })));
            json!({ "role": message.role, "content": parts })
        } else {
            json!({ "role": message.role, "content": message.content })
        }
    }).collect();
    let mut body = json!({ "model": request.model, "temperature": request.temperature, "messages": messages });
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(|tool| json!({
            "type": "function",
            "function": { "name": tool.name, "description": tool.description, "parameters": tool.parameters }
        })).collect::<Vec<_>>());
    }
    body
}

pub fn parse_openai(payload: &Value) -> ChatResult {
    let message = &payload["choices"][0]["message"];
    let text = message["content"].as_str().unwrap_or("").to_string();
    let mut tool_calls = Vec::new();
    if let Some(calls) = message["tool_calls"].as_array() {
        for call in calls {
            let name = call["function"]["name"].as_str().unwrap_or("");
            if name.is_empty() { continue; }
            // بعض الخوادم المتوافقة تعيد الوسائط كائناً لا نصاً
            let arguments = match &call["function"]["arguments"] {
                Value::Object(map) => Value::Object(map.clone()),
                Value::String(raw) if raw.trim().is_empty() => json!({}),
                Value::String(raw) => serde_json::from_str(raw).unwrap_or(json!({ BAD_ARGUMENTS: raw })),
                _ => json!({}),
            };
            tool_calls.push(ToolCall {
                id: call["id"].as_str().filter(|id| !id.is_empty()).map(str::to_string).unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple())),
                name: name.to_string(),
                arguments,
                extra: call.get("extra_content").filter(|v| !v.is_null()).cloned(),
            });
        }
    }
    ChatResult { text, tool_calls, truncated: false }
}

/// حقل يحمل وسائط أداة لم تكن JSON صالحاً: لا تُنفَّذ، ويُعاد للنموذج سبب الرفض.
pub(crate) const BAD_ARGUMENTS: &str = "_raw";

pub struct Anthropic {
    pub api_key: String,
}

#[async_trait::async_trait]
impl Llm for Anthropic {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        let system = request.messages.iter().filter(|m| m.role == "system").map(|m| m.content.clone()).collect::<Vec<_>>().join("\n\n");
        let mut body = json!({
            "model": request.model,
            "max_tokens": anthropic_max_tokens(&request.model),
            "system": system,
            "messages": anthropic_messages(&request.messages)
        });
        let key = format!("anthropic|{}", request.model);
        if takes_temperature(&key, &request.model) {
            body["temperature"] = json!(request.temperature.clamp(0.0, 1.0));
        }
        if !request.tools.is_empty() {
            body["tools"] = json!(request.tools.iter().map(|tool| json!({
                "name": tool.name, "description": tool.description, "input_schema": tool.parameters
            })).collect::<Vec<_>>());
        }
        let client = model_http();
        let mut attempt = 0u32;
        loop {
            let reply = exchange(|| client.post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", &self.api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&body)).await?;
            if reply.ok() {
                return finished(parse_anthropic(&reply.payload), anthropic_stop(&reply.payload));
            }
            if rejects_temperature(&reply, &body) {
                forget_temperature(&key);
                drop_temperature(&mut body);
                continue;
            }
            if reply.transient() && attempt < 3 {
                attempt += 1;
                tokio::time::sleep(reply.delay(attempt)).await;
                continue;
            }
            return Err(reply.error());
        }
    }
}

/// رسائل بصيغة Anthropic: كتل نص غير فارغة فقط، ورسائل الدور نفسه المتتالية تُدمج (نتائج أدوات الخطوة الواحدة في رسالة واحدة).
fn anthropic_messages(messages: &[ChatMessage]) -> Vec<Value> {
    let mut out: Vec<(&str, Vec<Value>)> = Vec::new();
    for message in messages.iter().filter(|m| m.role != "system") {
        let role = if message.role == "assistant" { "assistant" } else { "user" };
        let mut blocks = Vec::new();
        if message.role == "tool" {
            blocks.push(json!({ "type": "tool_result", "tool_use_id": message.tool_call_id, "content": message.content }));
        } else {
            blocks.extend(message.images.iter().map(|image| json!({
                "type": "image", "source": { "type": "base64", "media_type": image.mime, "data": image.data }
            })));
            if !message.content.trim().is_empty() {
                blocks.push(json!({ "type": "text", "text": message.content }));
            }
            blocks.extend(message.tool_calls.iter().map(|call| json!({ "type": "tool_use", "id": call.id, "name": call.name, "input": call.arguments })));
        }
        if blocks.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some((last, list)) if *last == role => list.extend(blocks),
            _ => out.push((role, blocks)),
        }
    }
    out.into_iter().map(|(role, content)| json!({ "role": role, "content": content })).collect()
}

pub fn parse_anthropic(payload: &Value) -> ChatResult {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    if let Some(blocks) = payload["content"].as_array() {
        for block in blocks {
            if block["type"] == "text" {
                text.push_str(block["text"].as_str().unwrap_or(""));
            }
            if block["type"] == "tool_use" {
                tool_calls.push(ToolCall {
                    id: block["id"].as_str().unwrap_or("tool").to_string(),
                    name: block["name"].as_str().unwrap_or("").to_string(),
                    arguments: block["input"].clone(),
                    extra: None,
                });
            }
        }
    }
    ChatResult { text, tool_calls, truncated: false }
}

pub fn parse_deepseek_balance(payload: &Value) -> Option<Vec<AccountField>> {
    let infos = payload["balance_infos"].as_array()?;
    let fields: Vec<AccountField> = infos.iter().filter_map(|info| {
        let total = info["total_balance"].as_str()?;
        Some(AccountField { label: format!("Balance ({})", info["currency"].as_str().unwrap_or("USD")), value: total.into() })
    }).collect();
    if fields.is_empty() { None } else { Some(fields) }
}

pub fn parse_openrouter_key(payload: &Value) -> Option<Vec<AccountField>> {
    let data = if payload["data"].is_object() { &payload["data"] } else { payload };
    let mut fields = Vec::new();
    for (key, label) in [("usage", "Usage"), ("limit", "Limit"), ("limit_remaining", "Remaining")] {
        if !data[key].is_null() {
            fields.push(AccountField { label: label.into(), value: data[key].to_string().trim_matches('"').to_string() });
        }
    }
    if fields.is_empty() { None } else { Some(fields) }
}

/// مهلة كشف النماذج: قصيرة للخوادم المحلية وأطول للسحابة (قوائم بمئات النماذج).
fn models_timeout(root: &str) -> std::time::Duration {
    let local = root.contains("127.0.0.1") || root.contains("localhost") || root.contains("0.0.0.0");
    std::time::Duration::from_millis(if local { 2500 } else { 12000 })
}

pub async fn list_models(base: &str, api_key: Option<&str>) -> Vec<ModelInfo> {
    let root = base.trim_end_matches('/');
    let client = reqwest::Client::builder().timeout(models_timeout(root)).build().unwrap_or_else(|_| reqwest::Client::new());
    let models_url = if root.ends_with("/v1") || root.ends_with("/openai") { format!("{root}/models") } else { format!("{root}/v1/models") };
    if let Some(models) = fetch_models(&client, &models_url, api_key).await {
        if !models.is_empty() { return tidy_models(models); }
    }
    if !root.ends_with("/v1") {
        if let Ok(response) = client.get(format!("{root}/api/tags")).send().await {
            if let Ok(payload) = response.json::<Value>().await {
                return tidy_models(parse_ollama_tags(&payload));
            }
        }
    }
    Vec::new()
}

/// قائمة نماذج أنثروبيك الحية (تتطلب ترويسة x-api-key وإصدار الواجهة).
pub async fn list_anthropic_models(api_key: &str) -> Vec<ModelInfo> {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(12)).build().unwrap_or_else(|_| reqwest::Client::new());
    let response = client
        .get("https://api.anthropic.com/v1/models?limit=1000")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .send()
        .await;
    let Ok(response) = response else { return Vec::new() };
    if !response.status().is_success() { return Vec::new(); }
    let Ok(payload) = response.json::<Value>().await else { return Vec::new() };
    let models = payload["data"].as_array().map(|items| {
        items.iter().filter_map(|item| {
            let id = item["id"].as_str()?;
            let label = item["display_name"].as_str().map(|name| format!("{name} · {id}")).unwrap_or_else(|| id.into());
            Some(ModelInfo { id: id.into(), label })
        }).collect()
    }).unwrap_or_default();
    tidy_models(models)
}

/// نماذج Gemini الحوارية فقط: الواجهة الأصلية تذكر طرق التوليد لكل نموذج. قائمة openai-compat
/// كانت تعرض 44 نموذجاً منها ما لا يقبل الحوار (antigravity: «only supports Interactions API»،
/// lyria، genie، robotics…) فيُختار ويفشل كل رد.
pub async fn list_gemini_models(api_key: &str) -> Vec<ModelInfo> {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(12)).build().unwrap_or_else(|_| reqwest::Client::new());
    let response = client.get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000").header("x-goog-api-key", api_key).send().await;
    let Ok(response) = response else { return Vec::new() };
    if !response.status().is_success() { return Vec::new(); }
    let Ok(payload) = response.json::<Value>().await else { return Vec::new() };
    tidy_models(parse_gemini_models(&payload))
}

pub fn parse_gemini_models(payload: &Value) -> Vec<ModelInfo> {
    payload["models"].as_array().map(|items| items.iter().filter_map(|m| {
        let chat = m["supportedGenerationMethods"].as_array()?.iter().any(|x| x == "generateContent");
        if !chat { return None; }
        let id = m["name"].as_str()?.trim_start_matches("models/");
        // جوجل يعلن generateContent لنماذج ترفض الحوار فعلياً (antigravity → «only supports
        // Interactions API»)؛ عائلات الموسيقى والصور والروبوتات والبحث العميق والتحكم ليست نماذج حوار
        const NOT_CHAT: &[&str] = &["antigravity", "deep-research", "lyria", "nano-banana", "robotics", "computer-use", "genie", "-live", "imagen", "veo", "aqa", "embedding", "tts"];
        if NOT_CHAT.iter().any(|w| id.contains(w)) { return None; }
        let label = m["displayName"].as_str().map(|n| format!("{n} · {id}")).unwrap_or_else(|| id.into());
        Some(ModelInfo { id: id.into(), label })
    }).collect()).unwrap_or_default()
}

/// يستبعد النماذج غير الحوارية (تضمين، صوت، صور، إشراف) ويرتب ويزيل التكرار.
pub fn tidy_models(models: Vec<ModelInfo>) -> Vec<ModelInfo> {
    // orpheus = صوت، prompt-guard = مصنّف (ظهرا في قائمة Groq كنماذج حوار)
    const NON_CHAT: [&str; 14] = ["embed", "tts", "whisper", "dall-e", "moderation", "transcribe", "image", "audio", "realtime", "search-preview", "babbage", "davinci", "orpheus", "prompt-guard"];
    let mut kept: Vec<ModelInfo> = models
        .into_iter()
        .filter(|m| {
            let id = m.id.to_lowercase();
            !NON_CHAT.iter().any(|word| id.contains(word))
        })
        .collect();
    kept.sort_by_key(|m| m.id.to_lowercase());
    kept.dedup_by(|a, b| a.id == b.id);
    kept
}

async fn fetch_models(client: &reqwest::Client, url: &str, api_key: Option<&str>) -> Option<Vec<ModelInfo>> {
    let mut req = client.get(url);
    if let Some(key) = api_key.filter(|_| crate::mcp::oauth::safe_endpoint(url)) {
        req = req.bearer_auth(key);
    }
    let response = req.send().await.ok()?;
    if !response.status().is_success() { return None; }
    let payload = response.json::<Value>().await.ok()?;
    Some(parse_model_list(&payload))
}

pub fn parse_model_list(payload: &Value) -> Vec<ModelInfo> {
    let data = payload["data"].as_array().or_else(|| payload["models"].as_array());
    let Some(data) = data else { return Vec::new() };
    data.iter().filter_map(|item| {
        let id = item["id"].as_str().or_else(|| item["name"].as_str())?;
        Some(ModelInfo { id: id.into(), label: id.into() })
    }).collect()
}

pub fn parse_ollama_tags(payload: &Value) -> Vec<ModelInfo> {
    payload["models"].as_array().map(|models| {
        models.iter().filter_map(|item| item["name"].as_str().map(|name| ModelInfo { id: name.into(), label: name.into() })).collect()
    }).unwrap_or_default()
}

pub async fn detect_local(settings: &NetronSettings) -> Vec<LocalHit> {
    let targets = [
        ("ollama", "Ollama", settings.providers.ollama_url.as_str()),
        ("lmstudio", "LM Studio", settings.providers.lm_studio_url.as_str()),
        ("llamacpp", "llama.cpp", settings.providers.llama_url.as_str()),
    ];
    let mut hits = Vec::new();
    for (id, name, url) in targets {
        let models = list_models(url, None).await;
        if !models.is_empty() {
            hits.push(LocalHit { id: id.into(), name: name.into(), base_url: url.into(), models });
        }
    }
    hits
}

pub async fn account_status(provider: &str, api_key: Option<&str>, local_note: &str) -> AccountStatus {
    if provider == "deepseek" {
        if let Some(key) = api_key {
            return remote_balance(provider, key, "https://api.deepseek.com/user/balance", parse_deepseek_balance, local_note).await;
        }
    }
    if provider == "openrouter" {
        if let Some(key) = api_key {
            return remote_balance(provider, key, "https://openrouter.ai/api/v1/key", parse_openrouter_key, local_note).await;
        }
    }
    if matches!(provider, "openai" | "anthropic" | "xai" | "nous" | "compatible" | "groq" | "gemini") {
        let limitation = match provider {
            "openai" => "OpenAI billing needs an admin usage endpoint, not a standard chat key.",
            "anthropic" => "Anthropic does not publish a balance field on the messages API.",
            "xai" => "xAI does not publish prepaid balance on the public API.",
            "nous" => "Nous usage depends on the endpoint you configured; this client cannot see a universal balance.",
            _ => "A generic compatible endpoint has no standard billing route.",
        };
        return AccountStatus {
            provider_id: provider.into(),
            configured: api_key.is_some(),
            summary: if api_key.is_some() { "Key stored. This provider does not expose credit balance to a normal API key.".into() } else { "No API key stored.".into() },
            reported: None,
            limitation: format!("{limitation} {local_note}"),
        };
    }
    AccountStatus {
        provider_id: provider.into(),
        configured: true,
        summary: "Local runtime. No cloud credits.".into(),
        reported: None,
        limitation: local_note.into(),
    }
}

async fn remote_balance(
    provider: &str,
    key: &str,
    url: &str,
    parse: fn(&Value) -> Option<Vec<AccountField>>,
    local_note: &str,
) -> AccountStatus {
    match http().get(url).bearer_auth(key).send().await {
        Ok(response) if response.status().is_success() => {
            let payload = response.json::<Value>().await.unwrap_or(Value::Null);
            let reported = parse(&payload);
            AccountStatus {
                provider_id: provider.into(),
                configured: true,
                summary: if reported.is_some() { "Provider reported usage or balance.".into() } else { "Connected. The account endpoint returned no balance fields.".into() },
                reported,
                limitation: local_note.into(),
            }
        }
        Ok(response) => AccountStatus {
            provider_id: provider.into(),
            configured: true,
            summary: format!("HTTP {}", response.status()),
            reported: None,
            limitation: local_note.into(),
        },
        Err(err) => AccountStatus {
            provider_id: provider.into(),
            configured: true,
            summary: err.to_string(),
            reported: None,
            limitation: local_note.into(),
        },
    }
}

pub fn suggested_models(provider: &str) -> Vec<ModelInfo> {
    let ids: &[&str] = match provider {
        "anthropic" => &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"],
        "openai" => &["gpt-4.1", "gpt-4o", "o4-mini"],
        "deepseek" => &["deepseek-chat", "deepseek-reasoner"],
        "xai" => &["grok-3", "grok-3-mini"],
        "groq" => &["llama-3.3-70b-versatile", "llama-3.1-8b-instant"],
        "gemini" => &["gemini-3.5-flash-lite", "gemini-3.5-flash", "gemini-pro-latest"],
        "nous" => &["Hermes-3-Llama-3.1-70B", "Hermes-3-Llama-3.1-405B"],
        "openrouter" => &[],
        "llamacpp" => &[],
        "reflex" => &["reflex"],
        _ => &[],
    };
    // تظهر هذه حتى يُحفظ مفتاح؛ بعدها تأتي القائمة الحية من الشركة
    ids.iter().map(|id| ModelInfo { id: (*id).into(), label: format!("{id} (suggested — add a key for the live list)") }).collect()
}

/// مزوّد سحابي لا يعمل بلا مفتاح محفوظ (المحلية وسطر الأوامر و«compatible» لا تشترطه).
pub fn needs_key(provider: &str) -> bool {
    matches!(provider, "anthropic" | "openai" | "deepseek" | "xai" | "groq" | "gemini" | "openrouter")
}

pub use context::*;

pub fn base_url(settings: &NetronSettings, provider: &str) -> Option<String> {
    let url = match provider {
        "ollama" => with_v1(&settings.providers.ollama_url),
        "lmstudio" => trim(&settings.providers.lm_studio_url),
        "openai" => "https://api.openai.com/v1".into(),
        "deepseek" => "https://api.deepseek.com/v1".into(),
        "xai" => "https://api.x.ai/v1".into(),
        "groq" => "https://api.groq.com/openai/v1".into(),
        "gemini" => "https://generativelanguage.googleapis.com/v1beta/openai".into(),
        "openrouter" => "https://openrouter.ai/api/v1".into(),
        "nous" => trim(&settings.providers.nous_base_url),
        "llamacpp" => trim(&settings.providers.llama_url),
        "compatible" => trim(&settings.providers.compatible_base_url),
        _ => return None,
    };
    if url.is_empty() { None } else { Some(url) }
}

fn trim(url: &str) -> String { url.trim().trim_end_matches('/').to_string() }
fn with_v1(url: &str) -> String {
    let base = trim(url);
    if base.ends_with("/v1") { base } else { format!("{base}/v1") }
}

pub fn key_account(provider: &str) -> Option<&'static str> {
    match provider {
        "openai" => Some("openai"),
        "anthropic" => Some("anthropic"),
        "deepseek" => Some("deepseek"),
        "xai" => Some("xai"),
        "groq" => Some("groq"),
        "gemini" => Some("gemini"),
        "openrouter" => Some("openrouter"),
        "nous" => Some("nous"),
        "compatible" => Some("compatible"),
        "telegram" => Some("telegram"),
        "elevenlabs" => Some("elevenlabs"),
        "deepgram" => Some("deepgram"),
        _ => None,
    }
}

mod context;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod model_list_tests;
