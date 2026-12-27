//! الاستماع الحي الدائم (مثل جارفس): ميكروفون مفتوح باستمرار + Silero يقطع الكلام لحظياً،
//! بدل حلقة الواجهة القديمة التي كانت تسجّل مقاطع ثابتة 4 ثوانٍ بينها فجوات
//! (كلمة «نيترون» كانت تُقطع بين مقطعين، والكلام أثناء التفريغ يضيع).
//!
//! المسار: خيط الميكروفون (LiveMic + LiveEar + كاشف التصفيق) ← مهمة غير متزامنة
//! (خادم الهمس المقيم ← فلتر الهلوسات ← كلمة التنبيه) ← حدث «hearing» للواجهة.
//! مالك واحد للميكروفون: يصمت أثناء نطق نترون وأثناء محادثة Gemini Live.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::Runtime;
use crate::hearing;
use crate::voice::{detect_double_clap, wake_phrases};

pub type Emit = Arc<dyn Fn(Value) + Send + Sync>;

/// حالة مشتركة بين الخيط والمهمة والواجهة.
#[derive(Default)]
pub struct HandsFree {
    /// نترون يتكلم (يمنع سماع صوته هو).
    pub muted: AtomicBool,
    /// بعد التنبيه أو بعد الرد: الجملة التالية أمر بلا حاجة لاسم التنبيه.
    attentive_until: Mutex<Option<Instant>>,
    started: AtomicBool,
}

/// ما يجب فعله بجملة مسموعة.
#[derive(Debug, PartialEq)]
pub enum Decision {
    /// «يا نيترون …»: الأمر (قد يكون فارغاً = نادى فقط).
    Wake(String),
    /// جملة داخل نافذة الانتباه.
    Command(String),
    Ignore,
}

impl HandsFree {
    pub fn attend(&self, seconds: f32) {
        if let Ok(mut slot) = self.attentive_until.lock() {
            *slot = (seconds > 0.0).then(|| Instant::now() + Duration::from_secs_f32(seconds.min(60.0)));
        }
    }

    /// يحجز البدء مرة واحدة؛ false = يعمل بالفعل.
    fn claim_start(&self) -> bool {
        !self.started.swap(true, Ordering::SeqCst)
    }

    /// يلغي الحجز بعد فشل البدء حتى يعيد البدء التالي المحاولة.
    fn release_start(&self) {
        self.started.store(false, Ordering::SeqCst);
    }

    fn attentive(&self) -> bool {
        self.attentive_until.lock().ok().and_then(|s| *s).is_some_and(|until| Instant::now() < until)
    }

    /// قرار نقي (قابل للاختبار): النص المنقّى ← أمر أو تنبيه أو تجاهل.
    pub fn decide(&self, text: &str, wake_word: bool, phrases: &[String]) -> Decision {
        let text = text.trim();
        if text.is_empty() || hearing::is_hallucination(text) {
            return Decision::Ignore;
        }
        if wake_word {
            if let Some(command) = hearing::command_after_wake(text, phrases) {
                self.attend(0.0);
                return Decision::Wake(command);
            }
        }
        if self.attentive() {
            self.attend(0.0);
            return Decision::Command(text.to_string());
        }
        Decision::Ignore
    }
}

enum Heard {
    /// الميكروفون فُتح فعلاً (اسم الجهاز).
    Listening(String),
    /// الكلام ولحظة انتهائه: يُقاس عمره قبل التفريغ وبعده.
    Utterance(Vec<f32>, Instant),
    Clap,
    Error(String),
}

/// أقصى كسب قبل كاشف الكلام: 20 ضعفاً كان يرفع ضجيج الغرفة إلى مستوى «كلام» ويضخّه.
/// المقطع نفسه يُطبَّع لاحقاً (normalize_gain) قبل التفريغ، فهذا الكسب للكاشف وحده.
const AGC_MAX_GAIN: f32 = 6.0;

/// رفع كسب تكيّفي معتدل للميكروفونات الهادئة (حتى AGC_MAX_GAIN) قبل كاشف الكلام.
struct Agc {
    peak: f32,
}

impl Agc {
    fn apply(&mut self, samples: &mut [f32]) {
        let local = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        // ذروة تتراجع ببطء (~3 ث) فلا يُضخّم الصمت بعد الكلام مباشرة
        self.peak = (self.peak * 0.985).max(local).max(0.002);
        let gain = (0.5 / self.peak).clamp(1.0, AGC_MAX_GAIN);
        for s in samples.iter_mut() {
            *s = (*s * gain).clamp(-1.0, 1.0);
        }
    }
}

/// خيط الميكروفون: يملك تيار cpal (ليس Send) ويرسل الجمل والتصفيق.
fn mic_thread(state: Arc<HandsFree>, live: Arc<dyn Fn() -> bool + Send + Sync>, enabled: Arc<AtomicBool>, clap_on: Arc<AtomicBool>, sensitivity: Arc<Mutex<f32>>, tx: mpsc::UnboundedSender<Heard>) {
    use crate::duplex::{ear::{EarEvent, LiveEar}, mic::{default_input_name, receive, LiveMic, Received, STALLED}, vad::SegmenterConfig};
    let mut retry = Retry::default();
    'open: loop {
        if !enabled.load(Ordering::Relaxed) {
            retry = Retry::default();
            std::thread::sleep(Duration::from_millis(800));
            continue;
        }
        let (stx, srx) = std::sync::mpsc::channel::<Vec<f32>>();
        let mic = match LiveMic::open(stx) {
            Ok(mic) => mic,
            Err(e) => {
                retry.wait(e, &tx);
                continue;
            }
        };
        let mut ear = match LiveEar::listener(SegmenterConfig { end_chunks: 22, ..SegmenterConfig::default() }) {
            Ok(ear) => ear,
            Err(e) => {
                // كان الخيط ينتهي هنا والحالة «بدأ» للأبد فلا يعود الاستماع إلا بإعادة تشغيل التطبيق
                drop(mic);
                retry.wait(e, &tx);
                continue;
            }
        };
        let _ = tx.send(Heard::Listening(mic.device.clone()));
        let mut agc = Agc { peak: 0.05 };
        let mut energies: VecDeque<f32> = VecDeque::with_capacity(80);
        let mut pending: Vec<f32> = Vec::new();
        let mut quiet = false;
        let (mut heard_at, mut checked) = (Instant::now(), Instant::now());
        while enabled.load(Ordering::Relaxed) {
            // تبديل الميكروفون الافتراضي (سماعة وُصلت): يُفتح الجديد
            if checked.elapsed() >= DEVICE_CHECK {
                checked = Instant::now();
                if default_input_name().is_some_and(|name| name != mic.device) {
                    break;
                }
            }
            let mut samples = match receive(&srx, Duration::from_millis(250)) {
                Received::Samples(samples) => samples,
                Received::Idle if heard_at.elapsed() < STALLED => continue,
                // فُصل الميكروفون أو توقف: يُبلَّغ ويُعاد فتحه من الحلقة الخارجية
                Received::Idle | Received::Lost => {
                    drop(mic);
                    retry.wait("The microphone was disconnected. NETRON listens again when one is available.".into(), &tx);
                    continue 'open;
                }
            };
            heard_at = Instant::now();
            retry = Retry::default();
            // أثناء نطق نترون أو المحادثة الحية: لا نسمع، ونبدأ بأذن نظيفة بعدها
            if state.muted.load(Ordering::Relaxed) || live() {
                quiet = true;
                energies.clear();
                continue;
            }
            if quiet {
                quiet = false;
                if let Ok(fresh) = LiveEar::listener(SegmenterConfig { end_chunks: 22, ..SegmenterConfig::default() }) {
                    ear = fresh;
                }
            }
            // التصفيق على الطاقة الخام (قبل رفع الكسب) بإطارات 20ms
            pending.extend_from_slice(&samples);
            while pending.len() >= 320 {
                let frame: Vec<f32> = pending.drain(..320).collect();
                let rms = crate::duplex::audio::rms(&frame);
                if energies.len() == 75 {
                    energies.pop_front();
                }
                energies.push_back(rms);
            }
            if clap_on.load(Ordering::Relaxed) && energies.len() >= 20 {
                let window: Vec<f32> = energies.iter().copied().collect();
                if detect_double_clap(&window, sensitivity.lock().map(|s| *s).unwrap_or(0.55)) {
                    energies.clear();
                    let _ = tx.send(Heard::Clap);
                }
            }
            agc.apply(&mut samples);
            // لا مرجع سماعة هنا (نطق نترون يمر عبر الواجهة): بدل إلغاء صدى بأصفار لا يلغي شيئاً،
            // الميكروفون يُكتم أثناء النطق (muted أعلاه) فلا يسمع نترون نفسه
            match ear.feed_capture(&samples) {
                Ok(events) => {
                    for event in events {
                        if let EarEvent::Utterance(speech) = event {
                            // أقصر من ربع ثانية = نقرة/نفَس
                            if speech.len() >= 4_000 {
                                let _ = tx.send(Heard::Utterance(speech, Instant::now()));
                            }
                        }
                    }
                }
                Err(e) => {
                    drop(mic);
                    retry.wait(e, &tx);
                    continue 'open;
                }
            }
        }
        drop(mic);
    }
}

/// كم مرة يُفحص تبديل الميكروفون الافتراضي.
const DEVICE_CHECK: Duration = Duration::from_secs(5);

/// إعادة المحاولة بعد فشل الميكروفون: تباعد متزايد، والرسالة نفسها تُبلَّغ مرة واحدة
/// (جهاز بلا ميكروفون كان يُظهر الخطأ كل 20 ث بلا نهاية).
#[derive(Default)]
struct Retry {
    told: Option<String>,
    failures: u32,
}

impl Retry {
    /// ما يُبلَّغ به المستخدم (None = قيل من قبل) والانتظار قبل المحاولة التالية: 2 ثم 4 … حتى 60 ث.
    fn next(&mut self, error: String) -> (Option<String>, Duration) {
        self.failures += 1;
        let wait = Duration::from_secs((1u64 << self.failures.min(6)).min(60));
        if self.told.as_ref() == Some(&error) {
            return (None, wait);
        }
        self.told = Some(error.clone());
        (Some(error), wait)
    }

    fn wait(&mut self, error: String, tx: &mpsc::UnboundedSender<Heard>) {
        let (message, wait) = self.next(error);
        if let Some(message) = message {
            let _ = tx.send(Heard::Error(message));
        }
        std::thread::sleep(wait);
    }
}

impl Runtime {
    pub fn hands_free(&self) -> Arc<HandsFree> {
        self.voice.hands.clone()
    }

    /// يبدأ الاستماع الدائم مرة واحدة؛ يتبع الإعدادات (التنبيه/التصفيق) حياً.
    pub fn hands_free_start(self: &Arc<Self>, emit: Emit) {
        if !self.voice.hands.claim_start() {
            return;
        }
        // هنا لا في Runtime::open: سطر الأوامر يفتح المجلد نفسه بينما النافذة تستمع
        let home = self.home.clone();
        std::thread::spawn(move || super::hearing_api::sweep_captures(&home));
        let enabled = Arc::new(AtomicBool::new(false));
        let clap_on = Arc::new(AtomicBool::new(false));
        let sensitivity = Arc::new(Mutex::new(0.55f32));
        let (tx, mut rx) = mpsc::unbounded_channel::<Heard>();
        let me = self.clone();
        let live: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(move || me.live_running());
        {
            let (state, enabled, clap_on, sensitivity) = (self.voice.hands.clone(), enabled.clone(), clap_on.clone(), sensitivity.clone());
            let spawned = std::thread::Builder::new().name("netron-hands-free".into()).spawn(move || mic_thread(state, live, enabled, clap_on, sensitivity, tx));
            if let Err(e) = spawned {
                eprintln!("hands-free: {e}");
                self.voice.hands.release_start();
                return;
            }
        }
        // متابعة الإعدادات: فتح/إغلاق الميكروفون دون إعادة تشغيل
        let watcher = self.clone();
        let (w_enabled, w_clap, w_sens) = (enabled.clone(), clap_on.clone(), sensitivity.clone());
        tokio::spawn(async move {
            loop {
                let s = watcher.settings().await;
                let on = super::hearing_api::wants_resident_ear(&s.wake);
                // الخادم المقيم يُسخَّن فقط حين يُفعَّل الاستماع الدائم (لا عند الإقلاع دائماً)
                let was_on = w_enabled.load(Ordering::Relaxed);
                // إيقاف الاستماع الدائم أو خمول طويل يحرر الخادم المقيم (ذاكرة + ذاكرة رسوميات)
                if watcher.release_idle_ear(on, was_on).await {
                    eprintln!("ear: resident whisper server released");
                }
                if on && !w_enabled.swap(true, Ordering::Relaxed) {
                    let warm = watcher.clone();
                    tokio::spawn(async move {
                        let _ = warm.warm_ear().await;
                    });
                }
                w_enabled.store(on, Ordering::Relaxed);
                w_clap.store(s.wake.double_clap, Ordering::Relaxed);
                if let Ok(mut v) = w_sens.lock() {
                    *v = s.wake.clap_sensitivity as f32;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
        let runtime = self.clone();
        tokio::spawn(async move {
            while let Some(item) = rx.recv().await {
                match item {
                    Heard::Error(message) => emit(json!({ "type": "error", "message": message })),
                    Heard::Clap => emit(json!({ "type": "clap" })),
                    Heard::Listening(device) => {
                        runtime.record_voice("listening", &device).await;
                        emit(json!({ "type": "listening", "device": device }));
                    }
                    Heard::Utterance(mut speech, ended) => {
                        if runtime.live_running() || runtime.voice.hands.muted.load(Ordering::Relaxed) {
                            continue;
                        }
                        // كلام انتظر في الطابور (تفريغ سابق بطيء) لا يُفرَّغ: كان يتراكم ثم يفتح
                        // جلسة جديدة بأمر قديم فيرد NETRON على كلام قيل قبل دقائق
                        if is_stale(ended.elapsed(), QUEUE_LIMIT) {
                            continue;
                        }
                        crate::listen::normalize_gain(&mut speech);
                        let settings = runtime.settings().await;
                        let wav = runtime.home.join("captures").join(format!("hear-{}.wav", uuid::Uuid::new_v4()));
                        let _ = std::fs::create_dir_all(wav.parent().unwrap_or(&runtime.home));
                        // الملف يُكتب عند الحاجة فقط (محرك سحابي أو بديل whisper-cli) داخل hear_samples
                        let heard = runtime.hear_samples(&speech, &wav, &settings).await;
                        let _ = std::fs::remove_file(&wav);
                        let text = match heard {
                            Ok(text) => text,
                            Err(e) => {
                                emit(json!({ "type": "error", "message": e }));
                                continue;
                            }
                        };
                        // التفريغ نفسه استغرق طويلاً (المعالج/الـ GPU مشغول): لا ننفذ أمراً قديماً، ونقول ذلك بصدق
                        if is_stale(ended.elapsed(), ANSWER_LIMIT) || runtime.live_running() {
                            if !runtime.live_running() && !text.trim().is_empty() {
                                emit(json!({ "type": "error", "message": format!("Speech recognition took {:.0} s, so the command was dropped instead of answered late. Please say it again.", ended.elapsed().as_secs_f32()) }));
                            }
                            continue;
                        }
                        let phrases = wake_phrases(settings.assistant_name(), &settings.wake.extra_phrases);
                        match runtime.voice.hands.decide(&text, settings.wake.wake_word, &phrases) {
                            Decision::Wake(command) => {
                                runtime.record_heard("wake", &text, &settings).await;
                                emit(json!({ "type": "wake", "text": text, "command": command }));
                            }
                            Decision::Command(command) => {
                                runtime.record_heard("heard", &text, &settings).await;
                                emit(json!({ "type": "command", "text": command }));
                            }
                            Decision::Ignore => {}
                        }
                    }
                }
            }
        });
    }
}

/// أقصى انتظار في الطابور قبل بدء التفريغ.
const QUEUE_LIMIT: Duration = Duration::from_secs(4);
/// أقصى عمر للأمر بعد التفريغ: أقدم من ذلك لا يُنفَّذ.
const ANSWER_LIMIT: Duration = Duration::from_secs(12);

fn is_stale(age: Duration, limit: Duration) -> bool {
    age > limit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_speech_is_never_answered_late() {
        assert!(!is_stale(Duration::from_secs(1), QUEUE_LIMIT));
        assert!(is_stale(Duration::from_secs(5), QUEUE_LIMIT));
        assert!(!is_stale(Duration::from_secs(8), ANSWER_LIMIT));
        assert!(is_stale(Duration::from_secs(480), ANSWER_LIMIT), "ثماني دقائق تأخير = يُسقط");
    }

    fn phrases() -> Vec<String> {
        wake_phrases("NETRON", &[])
    }

    #[test]
    fn wake_then_follow_up_without_the_name() {
        let state = HandsFree::default();
        assert_eq!(state.decide("يا نيترون كم الساعة", true, &phrases()), Decision::Wake("كم الساعة".into()));
        // بلا انتباه: كلام عادي في الغرفة لا يُرسل للمساعد
        assert_eq!(state.decide("خلنا نطلع بكرة", true, &phrases()), Decision::Ignore);
        // بعد الرد تفتح الواجهة نافذة انتباه: الجملة التالية أمر دون ذكر الاسم
        state.attend(10.0);
        assert_eq!(state.decide("وكم درجة الحرارة؟", true, &phrases()), Decision::Command("وكم درجة الحرارة؟".into()));
        // النافذة تُستهلك بجملة واحدة
        assert_eq!(state.decide("شكراً", true, &phrases()), Decision::Ignore);
    }

    #[test]
    fn hallucinations_and_disabled_wake_word_are_ignored() {
        let state = HandsFree::default();
        state.attend(10.0);
        assert_eq!(state.decide("وقالت بخير", true, &phrases()), Decision::Ignore);
        assert_eq!(state.decide("يا نيترون افتح البريد", false, &phrases()), Decision::Command("يا نيترون افتح البريد".into()));
        assert_eq!(state.decide("يا نيترون افتح البريد", false, &phrases()), Decision::Ignore);
    }

    /// فشل تشغيل خيط الميكروفون لا يترك الحالة «بدأ» للأبد: البدء التالي يعيد المحاولة.
    #[test]
    fn failed_start_can_be_retried() {
        let state = HandsFree::default();
        assert!(state.claim_start());
        assert!(!state.claim_start(), "already running");
        state.release_start();
        assert!(state.claim_start(), "a later start retries after a failure");
    }

    #[test]
    fn a_missing_microphone_is_reported_once_and_retried_less_often() {
        let mut retry = Retry::default();
        assert_eq!(retry.next("no mic".into()), (Some("no mic".into()), Duration::from_secs(2)));
        assert_eq!(retry.next("no mic".into()), (None, Duration::from_secs(4)));
        for _ in 0..80 {
            assert_eq!(retry.next("no mic".into()).0, None);
        }
        assert_eq!(retry.next("busy".into()), (Some("busy".into()), Duration::from_secs(60)), "a different reason is told");
    }

    /// الكسب قبل كاشف الكلام معقول (≤ 6 أضعاف): 20 ضعفاً كان يحوّل ضجيج الغرفة إلى «كلام».
    #[test]
    fn agc_gain_before_vad_is_bounded() {
        let mut agc = Agc { peak: 0.002 };
        let mut noise = vec![0.002f32, -0.002];
        agc.apply(&mut noise);
        const { assert!(AGC_MAX_GAIN <= 6.0) };
        assert!(noise[0] <= 0.002 * AGC_MAX_GAIN + 1e-6, "{noise:?}");
    }

    #[test]
    fn agc_lifts_quiet_speech_but_caps_the_gain() {
        let mut agc = Agc { peak: 0.05 };
        let mut quiet = vec![0.01f32, -0.01, 0.008];
        agc.apply(&mut quiet);
        assert!(quiet[0] > 0.05 && quiet[0] <= 0.01 * AGC_MAX_GAIN + 1e-6, "{quiet:?}");
        let mut loud = vec![0.9f32, -0.9];
        agc.apply(&mut loud);
        assert!((loud[0] - 0.9).abs() < 1e-6, "loud audio is not boosted");
    }

    async fn clip(text: &str, voice: &str, dir: &std::path::Path, name: &str, gain: f32) -> Vec<f32> {
        let mp3 = dir.join(format!("{name}.mp3"));
        let raw = dir.join(format!("{name}.f32"));
        std::fs::write(&mp3, crate::speech::synthesize_edge(text, voice, 1.0, 0.0).await.expect("tts")).unwrap();
        assert!(std::process::Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-i"]).arg(&mp3).args(["-ar", "16000", "-ac", "1", "-f", "f32le"]).arg(&raw).status().unwrap().success());
        std::fs::read(&raw).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b) * gain).collect()
    }

    /// حي (يدوي): تيار متصل كما يصل من الميكروفون (قطع 20ms، صوت هادئ ×0.08، ضجيج خفيف)
    /// ← AGC ← LiveEar (Silero) ← خادم الهمس المقيم ← القرار. `--ignored live_continuous_stream --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_continuous_stream() {
        use crate::duplex::stt::{whisper_server_paths_for, Transcriber, WhisperServer};
        use crate::duplex::{ear::{EarEvent, LiveEar}, vad::SegmenterConfig};
        let home = crate::tools::default_cwd().join(".netron");
        let (bin, model) = whisper_server_paths_for(&home, "large-v3-turbo").or_else(|| whisper_server_paths_for(&home, "base")).expect("whisper");
        let server = WhisperServer::start(&bin, &model, Duration::from_secs(120)).await.expect("server");
        let dir = std::env::temp_dir().join(format!("netron-stream-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // ميكروفون هادئ: كل الكلام مضروب في 0.08
        let parts = [
            clip("يا نيترون، كم الساعة الآن؟", "ar-SA-HamedNeural", &dir, "a", 0.08).await,
            clip("خلنا نطلع بكرة الصبح بدري.", "ar-SA-ZariyahNeural", &dir, "b", 0.08).await,
            clip("وكم درجة الحرارة اليوم؟", "ar-SA-HamedNeural", &dir, "c", 0.08).await,
        ];
        let mut rng = 12345u32;
        let mut noise = |n: usize| -> Vec<f32> {
            (0..n).map(|_| { rng = rng.wrapping_mul(1103515245).wrapping_add(12345); ((rng >> 16) as f32 / 32768.0 - 1.0) * 0.002 }).collect()
        };
        let mut stream = noise(16_000);
        for p in &parts {
            stream.extend(p.iter().zip(noise(p.len())).map(|(s, n)| s + n));
            stream.extend(noise(24_000));
        }
        let state = HandsFree::default();
        let phrases = wake_phrases("NETRON", &[]);
        let mut ear = LiveEar::new(30, SegmenterConfig { end_chunks: 22, ..SegmenterConfig::default() }).unwrap();
        let mut agc = Agc { peak: 0.05 };
        let mut decisions = Vec::new();
        for chunk in stream.chunks(320) {
            let mut samples = chunk.to_vec();
            agc.apply(&mut samples);
            ear.feed_render(&vec![0.0; samples.len()]).unwrap();
            for event in ear.feed_capture(&samples).unwrap() {
                if let EarEvent::Utterance(mut speech) = event {
                    crate::listen::normalize_gain(&mut speech);
                    let t = std::time::Instant::now();
                    let text = server.transcribe(&speech, "ar").await.unwrap();
                    let decision = state.decide(&text, true, &phrases);
                    println!("{:.2}s audio · {}ms · «{text}» → {decision:?}", speech.len() as f32 / 16_000.0, t.elapsed().as_millis());
                    decisions.push(decision);
                    // كما في الواجهة: النافذة تُفتح بعد انتهاء الرد، لا لحظة التنبيه.
                    // الجملة الثانية (حديث في الغرفة) تصل قبلها فتُتجاهل، والثالثة بعد الرد أمر.
                    if decisions.len() == 2 {
                        state.attend(10.0);
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
        println!("{decisions:?}");
        assert!(matches!(&decisions[..], [Decision::Wake(c), Decision::Ignore, Decision::Command(f)] if c.contains("الساعة") && f.contains("الحرارة")), "{decisions:?}");
    }
}
