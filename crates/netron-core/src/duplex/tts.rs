//! تحويل النص إلى صوت للمحادثة الحية: كل محرك يعيد PCM أحادياً بمعدله الأصلي.
//! Edge الآن (موجود، مجاني)؛ Kokoro/SILMA لاحقاً عبر نفس السمة.

use async_trait::async_trait;

/// مقطع صوتي: عينات أحادية + معدلها.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub samples: Vec<f32>,
    pub rate: u32,
}

#[async_trait]
pub trait Synthesizer: Send + Sync {
    async fn synthesize(&self, text: &str) -> Result<Clip, String>;
}

/// Edge عبر اتصال مقبس ويب دائم: المصافحة (~1.1s مقاسة) تُدفع مرة واحدة لا مع كل جملة.
/// الاتصال يعيش داخل مهمة مستقلة (actor) تعيد الاتصال تلقائياً عند انقطاعه.
pub struct EdgeSynth {
    pub gender: String,
    pub rate: f64,
    pub pitch: f64,
    actor: tokio::sync::OnceCell<tokio::sync::mpsc::UnboundedSender<Request>>,
}

impl Default for EdgeSynth {
    fn default() -> Self {
        Self { gender: "male".into(), rate: 1.0, pitch: 0.0, actor: tokio::sync::OnceCell::new() }
    }
}

/// صيغة Edge: خدمة Edge المجانية تعيد مقطعاً فارغاً لصيغ PCM (riff وraw، مُختبر)، فنطلب MP3 ونفكه محلياً.
pub const EDGE_FORMAT: &str = "audio-24khz-48kbitrate-mono-mp3";

/// طلب إلى مهمة الاتصال: `None` = اتصال مسبق فقط (تسخين).
type Request = (Option<msedge_tts::tts::SpeechConfig>, String, tokio::sync::oneshot::Sender<Result<Vec<u8>, String>>);

impl EdgeSynth {
    fn actor(&self) -> &tokio::sync::mpsc::UnboundedSender<Request> {
        // OnceCell متزامن الاستخدام هنا: get_or_init غير متاح بلا await، فنستخدم set مرة واحدة
        if self.actor.get().is_none() {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            if self.actor.set(tx).is_ok() {
                tokio::spawn(connection_actor(rx));
            }
        }
        self.actor.get().expect("actor")
    }

    /// MP3 لصوت محدد عبر الاتصال الدائم (لنطق التطبيق ومعاينة الأصوات).
    pub async fn mp3(&self, text: &str, voice: &str, rate: f64, pitch: f64) -> Result<Vec<u8>, String> {
        let spoken = crate::speech::xml_escape(text);
        if spoken.trim().is_empty() {
            return Err("Nothing to speak.".into());
        }
        let config = msedge_tts::tts::SpeechConfig {
            voice_name: voice.to_string(),
            audio_format: EDGE_FORMAT.into(),
            pitch: (pitch.clamp(-20.0, 20.0) * 2.0) as i32,
            rate: (((rate.clamp(0.5, 1.6) - 1.0) * 100.0).round() as i32).clamp(-50, 60),
            volume: 0,
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.actor().send((Some(config), spoken, tx)).map_err(|_| "Edge actor stopped.".to_string())?;
        rx.await.map_err(|_| "Edge actor stopped.".to_string())?
    }

    /// يفتح الاتصال مسبقاً عند بدء الجلسة.
    pub async fn warm_up(&self) -> Result<(), String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.actor().send((None, String::new(), tx)).map_err(|_| "Edge actor stopped.".to_string())?;
        rx.await.map_err(|_| "Edge actor stopped.".to_string())?.map(|_| ())
    }
}

/// أقصى انتظار للاتصال أو لتوليد مقطع: مقبس معلّق كان يحجز كل نطق بعده ويُبقي الميكروفون مكتوماً.
pub(crate) const EDGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// ينفذ عملية Edge بمهلة، ويوحّد خطأها نصاً.
pub(crate) async fn within<T, E: std::fmt::Display>(limit: std::time::Duration, what: &str, work: impl std::future::Future<Output = Result<T, E>>) -> Result<T, String> {
    match tokio::time::timeout(limit, work).await {
        Ok(result) => result.map_err(|err| format!("{what} failed: {err}")),
        Err(_) => Err(format!("{what} did not answer within {} s.", limit.as_secs())),
    }
}

/// اتصال Edge جديد بمهلة.
pub(crate) async fn edge_connect() -> Result<msedge_tts::tts::client::MSEdgeTTSClientAsync<async_tungstenite::tokio::ConnectStream>, String> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    within(EDGE_TIMEOUT, "Edge speech connection", msedge_tts::tts::client::tokio_runtime::connect_async()).await
}

/// يمسك اتصال Edge واحداً ويخدم الطلبات بالترتيب؛ عند الفشل يعيد الاتصال ويحاول مرة واحدة.
async fn connection_actor(mut rx: tokio::sync::mpsc::UnboundedReceiver<Request>) {
    let mut client = None;
    while let Some((config, text, reply)) = rx.recv().await {
        // صاحب الطلب ألغاه (مقاطعة): لا نضيع وقت الاتصال عليه
        if reply.is_closed() {
            continue;
        }
        let mut result = Err("Edge speech failed.".to_string());
        for _attempt in 0..2 {
            if client.is_none() {
                match edge_connect().await {
                    Ok(c) => client = Some(c),
                    Err(e) => {
                        result = Err(e);
                        continue;
                    }
                }
            }
            let Some(config) = &config else {
                result = Ok(Vec::new());
                break;
            };
            match within(EDGE_TIMEOUT, "Edge speech", client.as_mut().expect("client").synthesize(&text, config)).await {
                Ok(audio) if audio.audio_bytes.len() >= 64 => {
                    result = Ok(audio.audio_bytes);
                    break;
                }
                Ok(_) => {
                    result = Err("Edge speech returned an empty clip.".into());
                    break;
                }
                // اتصال منتهٍ أو مقطوع: نعيد الاتصال ونحاول مجدداً
                Err(e) => {
                    client = None;
                    result = Err(e);
                }
            }
        }
        let _ = reply.send(result);
    }
}

#[async_trait]
impl Synthesizer for EdgeSynth {
    async fn synthesize(&self, text: &str) -> Result<Clip, String> {
        let spoken = crate::speech::xml_escape(text);
        if spoken.trim().is_empty() {
            return Err("Nothing to speak.".into());
        }
        // الصوت حسب لغة الجملة نفسها (العربي بصوت إنجليزي يعيد مقطعاً فارغاً من Edge)
        let language = crate::utter::detect_language(text, "en");
        let config = msedge_tts::tts::SpeechConfig {
            voice_name: crate::speech::voice_for(&language, &self.gender, ""),
            audio_format: EDGE_FORMAT.into(),
            pitch: (self.pitch.clamp(-20.0, 20.0) * 2.0) as i32,
            rate: (((self.rate.clamp(0.5, 1.6) - 1.0) * 100.0).round() as i32).clamp(-50, 60),
            volume: 0,
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.actor().send((Some(config), spoken, tx)).map_err(|_| "Edge actor stopped.".to_string())?;
        let mp3 = rx.await.map_err(|_| "Edge actor stopped.".to_string())??;
        let (samples, rate) = super::audio::decode_mp3(&mp3)?;
        Ok(Clip { samples, rate })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// حي عبر الشبكة (مثل اختبارات Edge الموجودة في speech.rs).
    // حي عبر الشبكة: ضمن الاختبارات الحية (--ignored) لا اختبارات الانحدار
    #[tokio::test]
    #[ignore = "needs network"]
    async fn edge_returns_pcm_for_english_and_arabic() {
        let edge = EdgeSynth::default();
        for text in ["Good evening, sir.", "مساء الخير، كيف حالك؟"] {
            let t = std::time::Instant::now();
            let clip = edge.synthesize(text).await.expect("edge");
            eprintln!("edge {text:?}: {} ms, {:.2}s audio @ {} Hz", t.elapsed().as_millis(), clip.samples.len() as f32 / clip.rate as f32, clip.rate);
            assert_eq!(clip.rate, 24_000);
            assert!(clip.samples.len() > 12_000, "too short");
            assert!(crate::duplex::audio::rms(&clip.samples) > 0.01, "silent clip");
        }
    }

    /// بعد التسخين، الجملة التالية تستخدم الاتصال المفتوح فلا تدفع ثمن المصافحة (~1.1s).
    // حي عبر الشبكة: ضمن الاختبارات الحية (--ignored) لا اختبارات الانحدار
    #[tokio::test]
    #[ignore = "needs network"]
    async fn warm_connection_is_reused() {
        let edge = EdgeSynth::default();
        edge.warm_up().await.expect("warm");
        let mut times = Vec::new();
        for text in ["Good evening, sir.", "All systems are ready.", "مساء الخير."] {
            let t = std::time::Instant::now();
            edge.synthesize(text).await.expect("edge");
            times.push(t.elapsed().as_millis());
        }
        eprintln!("edge warm synth ms: {times:?}");
        assert!(times.iter().all(|ms| *ms < 1_000), "{times:?}");
    }

    /// تشخيص: أين يذهب زمن Edge؟ (اتصال جديد مقابل إعادة استخدام الاتصال)
    // حي عبر الشبكة: ضمن الاختبارات الحية (--ignored) لا اختبارات الانحدار
    #[tokio::test]
    #[ignore = "needs network"]
    async fn edge_latency_breakdown() {
        use msedge_tts::tts::{client::tokio_runtime::connect_async, SpeechConfig};
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let config = SpeechConfig { voice_name: "en-US-GuyNeural".into(), audio_format: EDGE_FORMAT.into(), pitch: 0, rate: 0, volume: 0 };
        let t = std::time::Instant::now();
        let mut client = connect_async().await.expect("connect");
        let connect = t.elapsed().as_millis();
        let t = std::time::Instant::now();
        let first = client.synthesize("Good evening, sir.", &config).await;
        let synth1 = t.elapsed().as_millis();
        let t = std::time::Instant::now();
        let second = client.synthesize("All systems are ready.", &config).await;
        let synth2 = t.elapsed().as_millis();
        eprintln!("edge connect {connect} ms | synth #1 {synth1} ms ok={} | synth #2 same socket {synth2} ms ok={}", first.is_ok(), second.as_ref().map(|a| a.audio_bytes.len() > 64).unwrap_or(false));
    }

    #[tokio::test]
    async fn a_hung_socket_is_abandoned() {
        let err = within(std::time::Duration::from_millis(20), "Edge speech", std::future::pending::<Result<(), String>>()).await.unwrap_err();
        assert!(err.contains("did not answer"), "{err}");
    }

    #[tokio::test]
    async fn empty_text_is_an_error() {
        assert!(EdgeSynth::default().synthesize("   ").await.is_err());
    }
}
