//! اختبارات حية للشبكة (تُتخطى افتراضياً): نطق Edge عبر الاتصال الدائم بكل اللغات وزمنه، والبحث وقراءة الصفحات.
//! التشغيل: cargo test -p netron-core --test speech_web_live -- --ignored --test-threads=1 --nocapture

use netron_core::Runtime;
use serde_json::json;
use std::time::Instant;

fn runtime() -> std::sync::Arc<Runtime> {
    Runtime::open(std::env::temp_dir().join(format!("netron-sw-{}", uuid::Uuid::new_v4())))
}

#[tokio::test]
#[ignore]
async fn voice_test_speaks_every_language_and_warm_calls_are_fast() {
    let rt = runtime();
    for language in ["ar-SA", "en-US", "en-GB", "de-DE", "fr-FR", "es-ES", "it-IT", "nl-NL", "zh-CN", "ja-JP", "ko-KR"] {
        let mut s = serde_json::to_value(rt.settings().await).unwrap();
        s["voice"]["language"] = json!(language);
        rt.save_settings(s).await.unwrap();
        let started = Instant::now();
        let (mime, audio) = rt.voice_test().await.unwrap_or_else(|e| panic!("{language}: {e}"));
        let ms = started.elapsed().as_millis();
        println!("{language}: {} bytes {mime} in {ms} ms", audio.len());
        assert!(audio.len() > 4_000, "{language} clip too small");
    }
    // الاتصال الدائم: نداء دافئ أقل من ثانية ونصف (المصافحة وحدها ~1.1s)
    let started = Instant::now();
    rt.voice_test().await.unwrap();
    let warm = started.elapsed().as_millis();
    println!("warm: {warm} ms");
    assert!(warm < 1_500, "warm voice test took {warm} ms");
}

#[tokio::test]
#[ignore]
async fn arabic_text_uses_a_native_arabic_voice_even_with_a_multilingual_override() {
    let rt = runtime();
    let mut s = serde_json::to_value(rt.settings().await).unwrap();
    s["voice"]["edgeVoice"] = json!("en-US-AndrewMultilingualNeural");
    rt.save_settings(s).await.unwrap();
    let settings = rt.settings().await;
    let voice = netron_core::speech::voice_for("ar-SA", &settings.voice.gender, &settings.voice.edge_voice);
    assert!(voice.starts_with("ar-"), "{voice}");
    let (_, audio) = rt.speak_with("مرحباً، كيف أستطيع مساعدتك اليوم؟", None).await.unwrap();
    assert!(audio.len() > 4_000);
}

/// يكتب مقطع Edge إلى NETRON_SAY_OUT (لاختبار الميكروفون الحقيقي عبر السماعة).
#[tokio::test]
#[ignore]
async fn write_spoken_clip() {
    let Ok(out) = std::env::var("NETRON_SAY_OUT") else { return };
    let text = std::env::var("NETRON_SAY_TEXT").unwrap_or_else(|_| "يا نيترون، كم الساعة الآن؟".into());
    let audio = netron_core::speech::synthesize_edge(&text, "ar-SA-HamedNeural", 1.0, 0.0).await.expect("tts");
    std::fs::write(out, audio).unwrap();
}
