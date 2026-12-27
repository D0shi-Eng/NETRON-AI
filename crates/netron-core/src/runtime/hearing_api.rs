//! الاستماع الدائم (كلمة التنبيه/التصفيق) والتقاط جملة واحدة.
//!
//! الإصلاح الجذري لمشكلة «لازم أضغط المايك»:
//! 1) كل مقطع كان يُرسل لنموذج base على المعالج حتى لو كان صمتاً، فيكتب الهمس عبارات وهمية
//!    («وقالت بخير»، «تقفل») وتضيع كلمة التنبيه. الآن: Silero VAD أولاً، ثم فلتر الهلوسة.
//! 2) whisper-cli كان يُشغَّل من جديد لكل مقطع (تحميل النموذج كل مرة). الآن: خادم مقيم،
//!    ونموذج turbo على البطاقة إن وُجدت نسخة CUDA (عربي 0.97–1.00 بنحو 190ms).
//! 3) كلمة التنبيه كانت مطابقة حرفية؛ الآن تقريبية («نيترم»، «على نيتر» تُقبل).
//! 4) كل مقطع يُحذف فور المعالجة، وما تركه إغلاق مفاجئ يُحذف عند بدء الاستماع.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::Runtime;
use crate::duplex::stt::{whisper_server_paths_for, Transcriber, WhisperServer};
use crate::hearing;
use crate::settings::{NetronSettings, Wake};
use crate::voice::{detect_double_clap, wake_phrases};

/// مقطع أحدث من هذا قد تكون نافذة تعمل الآن بصدد تفريغه.
const CAPTURE_IN_USE: Duration = Duration::from_secs(10 * 60);

/// يحذف مقاطع الاستماع المتروكة (ملفات مؤقتة أنشأها التطبيق ثم أُغلق قبل حذفها).
pub fn sweep_captures(home: &Path) -> usize {
    sweep_older(home, CAPTURE_IN_USE)
}

fn sweep_older(home: &Path, age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(home.join("captures")) else { return 0 };
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("hear-") && name.ends_with(".wav")
        })
        .filter(|e| age.is_zero() || e.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|old| old >= age))
        .filter(|e| std::fs::remove_file(e.path()).is_ok())
        .count()
}

/// بوابة تشغيل الخادم المقيم: مستدعٍ واحد يشغّله، والبقية لا ينتظرون.
#[derive(Default)]
pub(crate) struct StartGate(AtomicBool);

/// ما دام حياً فالتشغيل جارٍ؛ إسقاطه (نجاحاً أو فشلاً) يفتح البوابة.
pub(crate) struct Starting<'a>(&'a AtomicBool);

impl StartGate {
    pub(crate) fn try_begin(&self) -> Option<Starting<'_>> {
        (!self.0.swap(true, Ordering::AcqRel)).then(|| Starting(&self.0))
    }
}

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// خادم واحد للعملية، فالبوابة على مستوى العملية.
static EAR_START: StartGate = StartGate(AtomicBool::new(false));

/// الخادم المقيم قابل للتحرير فقط إن لم يمسكه تفريغ جارٍ (المرجع الوحيد هو المخزّن):
/// تحريره أثناء التفريغ يسمح بتشغيل نسخة ثانية من النموذج في الذاكرة.
pub(crate) fn releasable<T>(cached: &std::sync::Arc<T>) -> bool {
    std::sync::Arc::strong_count(cached) == 1
}

/// خمول الخادم المقيم (تشغيل عند الطلب) قبل تحريره.
pub(crate) const EAR_IDLE_SECS: u64 = 300;

/// متى يُحرَّر الخادم المقيم: فور إيقاف الاستماع الدائم، أو بعد خمول طويل حين شُغّل عند الطلب.
pub(crate) fn should_release_ear(on: bool, was_on: bool, idle_secs: u64) -> bool {
    !on && (was_on || idle_secs > EAR_IDLE_SECS)
}

/// آخر استعمال للخادم المقيم (ثوانٍ منذ بدء العملية).
static EAR_LAST_USE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PROCESS_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn now_secs() -> u64 {
    PROCESS_START.get_or_init(std::time::Instant::now).elapsed().as_secs()
}

/// الخادم المقيم يُسخَّن مسبقاً فقط للاستماع الدائم؛ الضغط للتحدث يشغّله عند الطلب.
pub(crate) fn wants_resident_ear(wake: &Wake) -> bool {
    wake.wake_word || wake.double_clap
}

/// يكتب المقطع ملف WAV إن لم يكن موجوداً (للمفرّغ الاحتياطي الذي يقرأ من ملف).
pub(crate) fn ensure_wav(samples: &[f32], wav: &Path) -> Result<(), String> {
    if wav.exists() {
        return Ok(());
    }
    if let Some(parent) = wav.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::duplex::audio::write_wav16k(wav, samples).map_err(|e| e.to_string())
}

/// لغة واحدة = فرضها؛ أكثر من لغة = كشف تلقائي ثم رفض أي لغة خارج القائمة.
async fn hear_resident(server: &dyn Transcriber, samples: &[f32], allowed: &[String]) -> Result<String, String> {
    let first = allowed.first().map(String::as_str).unwrap_or("en");
    if allowed.len() == 1 {
        return server.transcribe(samples, first).await;
    }
    let text = server.transcribe(samples, "auto").await?;
    match crate::language::guess(&text) {
        Some(found) if !allowed.iter().any(|c| c == found) => server.transcribe(samples, first).await,
        _ => Ok(text),
    }
}

impl Runtime {
    /// هل يحتاج المستخدم التعرف المحلي الآن (فيستحق تنزيل النموذج عند الإقلاع)؟
    /// محرك سحابي أو استماع دائم مطفأ = يُنزَّل عند أول حاجة فقط.
    pub async fn wants_whisper(&self) -> bool {
        let settings = self.settings().await;
        !matches!(settings.voice.stt_engine.as_str(), "openai" | "deepgram") && wants_resident_ear(&settings.wake)
    }

    /// الخادم المقيم: turbo على CUDA إن توفر، وإلا base. None = لا خادم (نعود لـ whisper-cli).
    /// التشغيل (حتى 90 ث) يجري خارج القفل: كان القفل يُمسك طوال التشغيل فيتجمد كل مستدعٍ آخر.
    /// مستدعٍ يصل أثناء التشغيل يأخذ None فوراً ويستعمل البديل بدل الانتظار.
    async fn ear(&self) -> Option<Arc<WhisperServer>> {
        EAR_LAST_USE.store(now_secs(), Ordering::Relaxed);
        {
            let mut slot = self.voice.ear.lock().await;
            match slot.as_ref() {
                Some(server) if server.alive() => return Some(server.clone()),
                // ماتت عمليته: كان يبقى مخزّناً فيفشل كل تفريغ حتى إعادة تشغيل التطبيق
                _ => *slot = None,
            }
        }
        let _starting = EAR_START.try_begin()?;
        // ربما أكمل مستدعٍ آخر التشغيل بين الفحص وأخذ البوابة
        if let Some(server) = self.voice.ear.lock().await.as_ref() {
            return Some(server.clone());
        }
        let cuda = crate::duplex::stt::cuda_bin_dir(&self.home).exists();
        let choice = if cuda { whisper_server_paths_for(&self.home, "large-v3-turbo") } else { None }.or_else(|| whisper_server_paths_for(&self.home, "base"));
        let (bin, model) = choice?;
        // أول تشغيل لـ CUDA قد يأخذ وقتاً (ترجمة JIT للبطاقة)
        match WhisperServer::start(&bin, &model, Duration::from_secs(90)).await {
            Ok(server) => {
                let server = Arc::new(server);
                *self.voice.ear.lock().await = Some(server.clone());
                Some(server)
            }
            Err(err) => {
                eprintln!("ear: {err}");
                None
            }
        }
    }

    /// يحرّر الخادم المقيم إن وجب (قرار should_release_ear)؛ إنهاؤه يتم بإسقاط آخر مرجع (kill_on_drop).
    /// استدعاء جارٍ يمسك نسخته حتى ينتهي، فلا يُقطع تفريغ قيد التنفيذ.
    pub(crate) async fn release_idle_ear(&self, on: bool, was_on: bool) -> bool {
        let idle = now_secs().saturating_sub(EAR_LAST_USE.load(Ordering::Relaxed));
        if !should_release_ear(on, was_on, idle) {
            return false;
        }
        let mut slot = self.voice.ear.lock().await;
        if slot.as_ref().is_some_and(releasable) {
            return slot.take().is_some();
        }
        false
    }

    /// يسخّن الخادم المقيم (للاستماع الدائم).
    pub(crate) async fn warm_ear(&self) -> bool {
        self.ear().await.is_some()
    }

    /// سجل النشاط للصوت.
    pub(crate) async fn record_voice(&self, title: &str, text: &str) {
        let mut desk = self.desk.lock().await;
        desk.record("voice", title, text);
        let _ = desk.save();
    }

    /// ما سُمع من المستخدم: نصه يُسجَّل فقط إن سمح بحفظ التفريغات.
    pub(crate) async fn record_heard(&self, title: &str, text: &str, settings: &NetronSettings) {
        self.record_voice(title, if settings.privacy.store_transcripts { text } else { "" }).await;
    }

    pub(crate) async fn hear_samples(&self, samples: &[f32], wav: &Path, settings: &NetronSettings) -> Result<String, String> {
        self.hear_text(samples, wav, settings).await
    }

    /// ينسخ مقطعاً بلغات المستخدم المسموحة فقط.
    async fn hear_text(&self, samples: &[f32], wav: &Path, settings: &NetronSettings) -> Result<String, String> {
        let allowed = settings.reply_languages();
        let local = !matches!(settings.voice.stt_engine.as_str(), "openai" | "deepgram");
        if local {
            if let Some(server) = self.ear().await {
                match hear_resident(server.as_ref(), samples, &allowed).await {
                    Ok(text) => return Ok(text),
                    // خادم لا يجيب يُترك: الجملة تُكمَل بـ whisper-cli والتالية تبدأ خادماً جديداً
                    Err(err) => {
                        eprintln!("ear: {err}");
                        let mut slot = self.voice.ear.lock().await;
                        if slot.as_ref().is_some_and(|cached| Arc::ptr_eq(cached, &server)) {
                            *slot = None;
                        }
                    }
                }
            }
        }
        // المحرك المحلي لا يكتب الملف مسبقاً؛ البديل يقرأ ملفاً فيُكتب الآن من الصوت الحقيقي
        ensure_wav(samples, wav)?;
        self.transcribe_path(wav, settings).await
    }

    pub async fn listen_once(&self, max_secs: f32) -> Result<Value, String> {
        // مالك واحد للميكروفون: أثناء Gemini Live لا يلتقط مسار المحادثة النصية شيئاً
        // (كان الكلام يذهب لـ Gemini وللوكيل معاً فيرد نموذجان ويختلط الصوت)
        if self.live_running() {
            return Err("A live conversation is running; NETRON is listening through it.".into());
        }
        let settings = self.settings().await;
        let wav = self.home.join("captures").join(format!("hear-{}.wav", uuid::Uuid::new_v4()));
        let path = wav.clone();
        // الخادم المقيم يُسخَّن بالتوازي مع التسجيل الأول، فلا تتأخر أول كلمة تنبيه بزمن تحميل النموذج
        let recording = tokio::task::spawn_blocking(move || crate::listen::capture_utterance(&path, max_secs));
        let local = !matches!(settings.voice.stt_engine.as_str(), "openai" | "deepgram");
        let (capture, _) = tokio::join!(recording, async {
            if local {
                let _ = self.ear().await;
            }
        });
        let capture = capture.map_err(|err| err.to_string())??;
        let clap = settings.wake.double_clap && detect_double_clap(&capture.energies, settings.wake.clap_sensitivity as f32);
        let samples = capture.samples.clone();
        let speech = if capture.heard {
            tokio::task::spawn_blocking(move || hearing::speech_frames(&samples)).await.map_err(|e| e.to_string())?.unwrap_or(hearing::MIN_SPEECH_FRAMES)
        } else {
            0
        };
        let mut transcript = String::new();
        let mut error = String::new();
        let mut dropped = String::new();
        if speech >= hearing::MIN_SPEECH_FRAMES {
            match self.hear_text(&capture.samples, &wav, &settings).await {
                Ok(text) if hearing::is_hallucination(&text) => dropped = text,
                Ok(text) => transcript = text,
                Err(err) => error = err,
            }
        }
        let _ = std::fs::remove_file(&wav);
        let phrases = wake_phrases(settings.assistant_name(), &settings.wake.extra_phrases);
        let wake = settings.wake.wake_word && hearing::find_wake(&transcript, &phrases).is_some();
        let command = if wake { hearing::command_after_wake(&transcript, &phrases).unwrap_or_default() } else { transcript.clone() };
        if !transcript.is_empty() || clap {
            self.record_heard(if wake { "wake" } else if clap { "clap" } else { "heard" }, &transcript, &settings).await;
        }
        Ok(json!({
            "transcript": transcript,
            "command": command,
            "heard": capture.heard,
            "speechFrames": speech,
            "dropped": dropped,
            "wake": wake,
            "clap": clap,
            "device": capture.device,
            "error": error,
            "energies": capture.energies,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_removes_only_listen_captures() {
        let home = std::env::temp_dir().join(format!("netron-sweep-{}", uuid::Uuid::new_v4()));
        let dir = home.join("captures");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hear-1.wav"), b"x").unwrap();
        std::fs::write(dir.join("hear-2.wav"), b"x").unwrap();
        std::fs::write(dir.join("keep.png"), b"x").unwrap();
        // مقاطع حديثة: نافذة تعمل قد تفرّغها الآن، فلا يحذفها أمر من سطر الأوامر
        assert_eq!(sweep_captures(&home), 0);
        assert_eq!(sweep_older(&home, Duration::ZERO), 2);
        assert!(dir.join("keep.png").exists());
        let _ = std::fs::remove_dir_all(home);
    }

    /// إيقاف حفظ التفريغات يشمل سجل النشاط: يُسجَّل الحدث بلا كلام المستخدم.
    #[tokio::test]
    async fn heard_text_is_logged_only_when_transcripts_are_stored() {
        let home = std::env::temp_dir().join(format!("netron-heard-{}", uuid::Uuid::new_v4()));
        let runtime = Runtime::open(home.clone());
        let mut settings = NetronSettings::default();
        settings.privacy.store_transcripts = false;
        runtime.record_heard("heard", "private words", &settings).await;
        assert!(!format!("{:?}", runtime.desk.lock().await.audit).contains("private words"));
        settings.privacy.store_transcripts = true;
        runtime.record_heard("heard", "stored words", &settings).await;
        assert!(format!("{:?}", runtime.desk.lock().await.audit).contains("stored words"));
        let _ = std::fs::remove_dir_all(home);
    }

    /// المحرك المحلي لا يكتب الملف؛ إن غاب الخادم المقيم فالبديل (whisper-cli) يحتاج صوتاً حقيقياً.
    #[test]
    fn fallback_transcriber_gets_the_real_audio() {
        let dir = std::env::temp_dir().join(format!("netron-fallback-{}", uuid::Uuid::new_v4()));
        let wav = dir.join("captures").join("hear-x.wav");
        let samples: Vec<f32> = (0..1_600).map(|i| (i as f32 / 50.0).sin() * 0.5).collect();
        ensure_wav(&samples, &wav).expect("write");
        let back = crate::duplex::audio::decode_wav_mono16k(&std::fs::read(&wav).unwrap()).unwrap();
        assert_eq!(back.len(), samples.len());
        assert!((back[30] - samples[30]).abs() < 1e-3);
        // ملف موجود (محرك سحابي كتبه) لا يُعاد كتابته
        std::fs::write(&wav, b"kept").unwrap();
        ensure_wav(&samples, &wav).unwrap();
        assert_eq!(std::fs::read(&wav).unwrap(), b"kept");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// تشغيل الخادم (حتى 90 ث) لا يحجز القفل: مستدعٍ ثانٍ يعرف فوراً أن التشغيل جارٍ.
    #[test]
    fn only_one_caller_starts_the_resident_server_and_others_do_not_wait() {
        let gate = StartGate::default();
        let first = gate.try_begin().expect("first caller starts");
        assert!(gate.try_begin().is_none(), "second caller must not start (or wait for) a second server");
        drop(first);
        assert!(gate.try_begin().is_some(), "after a failed start a later call retries");
    }

    /// إيقاف الاستماع الدائم كان يُبقي الخادم المقيم (~314MB RAM + ~1GB VRAM) حتى إغلاق التطبيق.
    #[test]
    fn the_resident_ear_is_released_when_listening_stops_or_goes_idle() {
        assert!(should_release_ear(false, true, 0), "turning hands-free off frees it at once");
        assert!(should_release_ear(false, false, EAR_IDLE_SECS + 1), "an on-demand ear is freed after idling");
        assert!(!should_release_ear(false, false, 10), "a recent push-to-talk keeps it warm");
        assert!(!should_release_ear(true, true, EAR_IDLE_SECS * 10), "always-on listening keeps it");
    }

    /// تحرير الخادم أثناء تفريغ جارٍ كان يسمح بتشغيل خادم ثانٍ معه.
    #[test]
    fn a_busy_ear_is_not_released() {
        let cached = std::sync::Arc::new(7u8);
        let in_use = cached.clone();
        assert!(!releasable(&cached), "a transcription still holds it");
        drop(in_use);
        assert!(releasable(&cached));
    }

    /// الخادم المقيم (~314MB RAM + ~1GB VRAM) لا يُشغَّل عند الإقلاع إلا للاستماع الدائم.
    #[test]
    fn resident_ear_is_warmed_only_when_hands_free_listening_is_on() {
        let mut wake = crate::settings::NetronSettings::default().wake;
        wake.wake_word = false;
        wake.double_clap = false;
        assert!(!wants_resident_ear(&wake));
        wake.wake_word = true;
        assert!(wants_resident_ear(&wake));
        wake.wake_word = false;
        wake.double_clap = true;
        assert!(wants_resident_ear(&wake));
    }

    /// اختبار حي (يدوي): صوت Edge حقيقي ← Silero ← خادم الهمس المقيم (turbo/CUDA) ← كلمة التنبيه.
    /// يقرأ النماذج من ~/.netron فقط (لا يكتب فيه). `cargo test -- --ignored live_wake_pipeline --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_wake_pipeline() {
        let home = crate::tools::default_cwd().join(".netron");
        let cuda = crate::duplex::stt::cuda_bin_dir(&home).exists();
        let (bin, model) = (if cuda { whisper_server_paths_for(&home, "large-v3-turbo") } else { None }).or_else(|| whisper_server_paths_for(&home, "base")).expect("whisper");
        let started = std::time::Instant::now();
        let server = WhisperServer::start(&bin, &model, Duration::from_secs(120)).await.expect("server");
        println!("server ready in {:?} (model {})", started.elapsed(), model.display());
        let phrases = wake_phrases("NETRON", &[]);
        let tmp = std::env::temp_dir().join(format!("netron-live-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let cases = [
            ("يا نيترون افتح البريد ولخّص لي آخر الرسائل", "ar-SA-HamedNeural", true),
            ("نيترون، كم الساعة الآن؟", "ar-SA-ZariyahNeural", true),
            ("Hey Netron, what's the weather today?", "en-US-GuyNeural", true),
            ("مرحبا، كيف حالك اليوم؟", "ar-SA-HamedNeural", false),
        ];
        let allowed = ["ar".to_string(), "en".to_string()];
        let mut passed = 0;
        for (i, (text, voice, expect_wake)) in cases.iter().enumerate() {
            let mp3 = tmp.join(format!("c{i}.mp3"));
            let wav = tmp.join(format!("c{i}.wav"));
            std::fs::write(&mp3, crate::speech::synthesize_edge(text, voice, 1.0, 0.0).await.expect("tts")).unwrap();
            let ok = std::process::Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-i"]).arg(&mp3).args(["-ar", "16000", "-ac", "1", "-f", "f32le"]).arg(&wav).status().unwrap();
            assert!(ok.success());
            let bytes = std::fs::read(&wav).unwrap();
            let samples: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
            let frames = hearing::speech_frames(&samples).unwrap();
            let t = std::time::Instant::now();
            let mut heard = server.transcribe(&samples, "auto").await.unwrap();
            if crate::language::guess(&heard).is_some_and(|l| !allowed.iter().any(|a| a == l)) {
                heard = server.transcribe(&samples, "ar").await.unwrap();
            }
            let ms = t.elapsed().as_millis();
            let wake = hearing::find_wake(&heard, &phrases).is_some();
            let command = hearing::command_after_wake(&heard, &phrases).unwrap_or_default();
            let good = wake == *expect_wake && frames >= hearing::MIN_SPEECH_FRAMES && !hearing::is_hallucination(&heard);
            passed += usize::from(good);
            println!("[{}] frames={frames} {ms}ms heard=«{heard}» wake={wake} command=«{command}»", if good { "PASS" } else { "FAIL" });
        }
        // صمت تام: لا يصل للهمس أصلاً
        let silence = vec![0.0f32; 16_000 * 3];
        let silent_frames = hearing::speech_frames(&silence).unwrap();
        println!("[{}] silence frames={silent_frames}", if silent_frames < hearing::MIN_SPEECH_FRAMES { "PASS" } else { "FAIL" });
        let _ = std::fs::remove_dir_all(tmp);
        assert_eq!(passed, cases.len());
        assert!(silent_frames < hearing::MIN_SPEECH_FRAMES);
    }
}
