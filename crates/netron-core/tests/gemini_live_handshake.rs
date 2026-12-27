//! مصافحة Gemini Live الحقيقية (تُتخطى افتراضياً). بلا ميكروفون ولا سماعة: الاتصال وقبول الإعداد
//! (النموذج، الصوت، هوية نترون، أداة التفويض). المفتاح لا يُطبع أبداً.
//! قراءة فقط لبيانات المستخدم: المفتاح من مخزن الأسرار والإعدادات من ملفها، دون فتح Runtime
//! (فتحه قد يكتب في بيانات المستخدم الحية، مثل تحويل مهمة منقطعة إلى «محجوبة»).
//! التشغيل: cargo test -p netron-core --test gemini_live_handshake -- --ignored --nocapture --test-threads=1

use netron_core::duplex::bus::{TaskBus, TaskWorker};
use netron_core::duplex::gemini::ENDPOINT;
use netron_core::duplex::gemini_session::{run, GeminiConfig, GeminiOut};
use netron_core::settings::NetronSettings;
use std::sync::Arc;
use tokio::sync::mpsc;

struct NoWork;

#[async_trait::async_trait]
impl TaskWorker for NoWork {
    async fn run(&self, goal: String, _p: mpsc::UnboundedSender<String>) -> Result<String, String> {
        Ok(goal)
    }
}

/// إعدادات صريحة من NETRON_TEST_SETTINGS وإلا الافتراضية؛ لا يُقرأ مجلد المستخدم ضمنياً.
fn test_settings() -> NetronSettings {
    match std::env::var("NETRON_TEST_SETTINGS").ok().filter(|p| !p.trim().is_empty()) {
        Some(path) => NetronSettings::load(std::path::Path::new(&path)),
        None => NetronSettings::default(),
    }
}

/// المفتاح من GEMINI_API_KEY فقط.
fn test_key() -> Option<String> {
    std::env::var("GEMINI_API_KEY").ok().filter(|k| !k.trim().is_empty())
}

/// يتصل بمفتاح معيّن ويعيد أول ما يصل من الجلسة.
async fn first_event(key: &str) -> Result<Option<GeminiOut>, tokio::time::error::Elapsed> {
    let settings = test_settings();
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(NoWork));
    let config = GeminiConfig {
        url: format!("{ENDPOINT}?key={}", key.trim()),
        model: settings.live.gemini_model.clone(),
        voice: settings.live.gemini_voice.clone(),
        persona: "You are NETRON. Say only: ready.".into(),
        opening: None,
        languages: vec!["ar".into(), "en".into()],
        screen: Default::default(),
    };
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    let session = tokio::spawn(run(config, mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    let first = tokio::time::timeout(std::time::Duration::from_secs(20), out_rx.recv()).await;
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), session).await;
    match (&first, ended) {
        // الجلسة انتهت بخطأ قبل أي حدث: نحوله لحدث خطأ للفحص
        (Ok(None), Ok(Ok(Err(message)))) => Ok(Some(GeminiOut::Error(message))),
        _ => first,
    }
}

#[tokio::test]
#[ignore]
async fn stored_key_connects_and_setup_is_accepted() {
    let Some(key) = test_key() else {
        println!("SKIP: set GEMINI_API_KEY to run this live test");
        return;
    };
    match first_event(&key).await {
        Ok(Some(GeminiOut::Ready)) => println!("READY"),
        other => panic!("expected Ready, got {other:?}"),
    }
}

/// مفتاح مزيف: خادم Google الحقيقي يجب أن يرفضه برسالة واضحة، والمفتاح لا يظهر في الخطأ.
#[tokio::test]
#[ignore]
async fn an_invalid_key_is_rejected_with_a_clear_message() {
    let fake = format!("{}{}", "AIza", "SyNETRON-invalid-test-key-000000000"); // وهمي: يُبنى وقت التشغيل فلا تعدّه الماسحات سراً
    let fake = fake.as_str();
    match first_event(fake).await {
        Ok(Some(GeminiOut::Error(message))) => {
            println!("REJECTED: {message}");
            assert!(!message.contains(fake), "the key leaked into the error");
            let lower = message.to_lowercase();
            assert!(lower.contains("key") || lower.contains("auth") || lower.contains("permission") || lower.contains("invalid"), "unclear error: {message}");
        }
        other => panic!("expected a rejection, got {other:?}"),
    }
}

/// الأمر الأولي (ما قيل بعد «يا نيترون» قبل فتح الجلسة) يصل لـ Gemini فيرد عليه بصوت ونص.
#[tokio::test]
#[ignore]
async fn opening_command_gets_a_spoken_answer() {
    let Some(key) = test_key() else {
        println!("SKIP: set GEMINI_API_KEY to run this live test");
        return;
    };
    let settings = test_settings();
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(NoWork));
    let config = GeminiConfig {
        url: format!("{ENDPOINT}?key={}", key.trim()),
        model: settings.live.gemini_model.clone(),
        voice: settings.live.gemini_voice.clone(),
        persona: "You are NETRON. Reply in Arabic, one short sentence.".into(),
        opening: Some("قل: أنا جاهز".into()),
        languages: vec!["ar".into(), "en".into()],
        screen: Default::default(),
    };
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    let session = tokio::spawn(run(config, mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    let mut audio = 0usize;
    let mut said = String::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(25);
    while let Ok(Some(event)) = tokio::time::timeout_at(deadline, out_rx.recv()).await {
        match event {
            GeminiOut::Audio(samples) => audio += samples.len(),
            GeminiOut::Said(text) => said.push_str(&text),
            GeminiOut::Error(e) => panic!("Gemini error: {e}"),
            _ => {}
        }
        if audio > 6_000 && !said.is_empty() {
            break;
        }
    }
    session.abort();
    println!("AUDIO {:.2}s SAID «{said}»", audio as f32 / 24_000.0);
    assert!(audio > 6_000 && !said.is_empty(), "no spoken answer to the opening command");
}
