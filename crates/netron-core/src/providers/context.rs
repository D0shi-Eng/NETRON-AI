//! نافذة سياق النموذج بالرموز: إعداد يدوي، أو ما حمّله Ollama فعلاً، أو قيمة افتراضية لكل مزوّد.
use super::*;

/// نافذة Ollama الافتراضية حين لا يُعرف ما حمّله الخادم فعلاً (افتراضي الخادم).
pub const OLLAMA_DEFAULT_WINDOW: usize = 4_096;
/// خوادم محلية أخرى (LM Studio/llama.cpp/متوافق) لا تكشف نافذتها: قيمة محافظة.
pub const LOCAL_DEFAULT_WINDOW: usize = 8_192;
/// المزوّدات السحابية: نوافذها ≥128k؛ نبقى عند 128k (التكلفة يحدها سقف أحرف السجل أيضاً).
pub const CLOUD_DEFAULT_WINDOW: usize = 128_000;

/// نافذة سياق افتراضية لكل مزوّد عند غياب معلومة أدق.
pub fn default_window(provider: &str) -> usize {
    match provider {
        "ollama" => OLLAMA_DEFAULT_WINDOW,
        "lmstudio" | "llamacpp" | "compatible" | "reflex" => LOCAL_DEFAULT_WINDOW,
        _ => CLOUD_DEFAULT_WINDOW,
    }
}

/// نافذة النموذج المحمّل فعلاً من `/api/ps` (Ollama يذكر context_length للنموذج المحمّل).
pub fn parse_ollama_ps_context(payload: &Value, model: &str) -> Option<usize> {
    payload["models"].as_array()?.iter()
        .find(|m| m["name"].as_str() == Some(model) || m["model"].as_str() == Some(model))
        .and_then(|m| m["context_length"].as_u64())
        .map(|n| n as usize)
        .filter(|n| *n > 0)
}

/// أقصى نافذة تدريب النموذج من `/api/show` (`model_info.<arch>.context_length`).
pub fn parse_ollama_show_context(payload: &Value) -> Option<usize> {
    payload["model_info"].as_object()?.iter()
        .find(|(k, _)| k.ends_with(".context_length"))
        .and_then(|(_, v)| v.as_u64())
        .map(|n| n as usize)
        .filter(|n| *n > 0)
}

/// يختار نافذة Ollama: المحمّل فعلاً أولاً؛ وإلا الأصغر بين حد التدريب والافتراضي للخادم.
/// السبب: NETRON يكلم Ollama عبر /v1 المتوافق الذي يتجاهل options.num_ctx، فالنافذة الفعلية هي
/// ما يحمّل به الخادم النموذج (OLLAMA_CONTEXT_LENGTH، افتراضياً 4096)، لا حد التدريب (40960 لـ qwen3).
/// لا نطلب num_ctx أكبر عبر الواجهة الأصلية: ذلك يعيد تحميل النموذج ويزاحم ذاكرة الرسوميات.
pub fn choose_ollama_window(loaded: Option<usize>, trained: Option<usize>) -> usize {
    match (loaded, trained) {
        (Some(n), _) => n,
        (None, Some(t)) => t.min(OLLAMA_DEFAULT_WINDOW),
        (None, None) => OLLAMA_DEFAULT_WINDOW,
    }
}

/// نافذة السياق بالرموز للمزوّد/النموذج: إعداد يدوي > Ollama الأصلي (مهلة قصيرة + ذاكرة 5 دقائق) > افتراضي.
pub async fn context_window(settings: &NetronSettings, provider: &str, model: &str) -> usize {
    if settings.providers.context_window > 0 {
        return settings.providers.context_window as usize;
    }
    if provider != "ollama" {
        return default_window(provider);
    }
    let root = trim(&settings.providers.ollama_url).trim_end_matches("/v1").to_string();
    let key = format!("{root}|{model}");
    type Cache = std::sync::Mutex<std::collections::HashMap<String, (usize, std::time::Instant)>>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((n, at)) = cache.lock().ok().and_then(|c| c.get(&key).copied()) {
        if at.elapsed() < std::time::Duration::from_secs(300) {
            return n;
        }
    }
    let quick = std::time::Duration::from_millis(1_500);
    let client = http();
    let loaded = match client.get(format!("{root}/api/ps")).timeout(quick).send().await {
        Ok(r) => r.json::<Value>().await.ok().and_then(|p| parse_ollama_ps_context(&p, model)),
        Err(_) => None,
    };
    let trained = if loaded.is_some() { None } else {
        match client.post(format!("{root}/api/show")).json(&json!({ "model": model })).timeout(quick).send().await {
            Ok(r) => r.json::<Value>().await.ok().and_then(|p| parse_ollama_show_context(&p)),
            Err(_) => None,
        }
    };
    let window = choose_ollama_window(loaded, trained);
    if let Ok(mut c) = cache.lock() {
        c.insert(key, (window, std::time::Instant::now()));
    }
    window
}
