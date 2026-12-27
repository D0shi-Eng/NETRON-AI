//! جلسة Gemini Live الحية: ميكروفون ← Gemini ← سماعة، والمهام عبر ناقل المهام.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc;

use super::bus::{TaskBus, TaskWorker};
use super::mic::{receive, LiveMic, Received, StreamResampler, STALLED};
use super::queue::PlaybackQueue;
use super::audio::rms;
use super::speaker::Speaker;

/// عامل مهام مؤقت حتى يختار المستخدم نموذج المهام: يعلن بوضوح أنه غير مضبوط.
pub struct UnconfiguredWorker;

#[async_trait::async_trait]
impl TaskWorker for UnconfiguredWorker {
    async fn run(&self, goal: String, _p: mpsc::UnboundedSender<String>) -> Result<String, String> {
        Err(format!("No task model is configured yet, so this was not executed: {goal}"))
    }
}

/// أحداث الجلسة الحية للواجهة (بدل الطباعة في الطرفية).
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LiveEvent {
    Connected { mic: String, speaker: String },
    Heard { text: String },
    Said { text: String },
    Interrupted,
    /// مستوى الصوت اللحظي (0..1) لكل طرف، ~10 مرات/ث أثناء الكلام: يلوّن البلورة.
    Level { you: f32, netron: f32 },
    Task { id: u64, goal: String },
    /// النتيجة الحقيقية لمهمة كما أعادها عقل المهام (لا كما يرويها Gemini).
    TaskResult { id: u64, ok: bool, text: String },
    /// Gemini نطق حالة مهام مختلقة وصُحح.
    Fabricated,
    Error { message: String },
    Ended,
}

pub struct GeminiLiveConfig {
    pub api_key: String,
    /// تعليمات الهوية من `duplex::persona`.
    pub persona: String,
    /// لغات الرد المسموحة (من الإعدادات).
    pub languages: Vec<String>,
    pub model: String,
    pub voice: String,
    pub seconds: f32,
    /// قناة أحداث الواجهة؛ None = طباعة في الطرفية (سطر الأوامر).
    pub events: Option<mpsc::UnboundedSender<LiveEvent>>,
    /// إشارة الإيقاف من الواجهة.
    pub stop: Option<Arc<tokio::sync::Notify>>,
    /// أمر أولي يُرسل لـ Gemini فور الاتصال.
    pub opening: Option<String>,
    /// صور من الواجهة (رفع المستخدم) وبث الشاشة؛ None = بلا رؤية (سطر الأوامر).
    pub vision: Option<LiveVision>,
    /// مستقبل قناة الرؤية (يُؤخذ مرة واحدة عند بدء الجلسة).
    pub vision_rx: Option<mpsc::UnboundedReceiver<super::gemini_session::VisionInput>>,
}

/// مقبض رؤية الجلسة الحية: يرسل الصور، ومفتاح بث الشاشة (إطار كل ثانية).
#[derive(Clone)]
pub struct LiveVision {
    pub tx: mpsc::UnboundedSender<super::gemini_session::VisionInput>,
    pub screen: Arc<std::sync::atomic::AtomicBool>,
}

/// فاصل إطارات بث الشاشة.
pub const SCREEN_FRAME_MS: u64 = 1_000;

/// المحادثة الحية عبر Gemini Live: الميكروفون (بعد إلغاء الصدى) → Gemini → السماعة.
pub async fn run_gemini(mut config: GeminiLiveConfig, worker: Arc<dyn TaskWorker>) -> Result<(), String> {
    use super::echo::{EchoCanceller, FRAME};
    use super::gemini::{ENDPOINT, OUTPUT_RATE};
    use super::gemini_session::{self, GeminiConfig, GeminiOut};

    let queue = Arc::new(Mutex::new(PlaybackQueue::default()));
    let (tap_tx, tap_rx) = std::sync::mpsc::channel();
    let speaker = Speaker::open(queue.clone(), tap_tx)?;
    let (mic_tx, mic_rx) = std::sync::mpsc::channel();
    let mic = LiveMic::open(mic_tx)?;
    let events = config.events.clone();
    let report = move |event: LiveEvent| match &events {
        Some(tx) => {
            let _ = tx.send(event);
        }
        None => match event {
            LiveEvent::Connected { mic, speaker } => println!("connected · mic {mic} · speaker {speaker}"),
            LiveEvent::Heard { text } => println!("you: {text}"),
            LiveEvent::Said { text } => println!("NETRON: {text}"),
            LiveEvent::Interrupted => println!("(interrupted)"),
            LiveEvent::Level { .. } => {}
            LiveEvent::Task { id, goal } => println!("task #{id} → {goal}"),
            LiveEvent::TaskResult { id, ok, text } => println!("task #{id} {} ← {text}", if ok { "succeeded" } else { "FAILED" }),
            LiveEvent::Fabricated => println!("(voice spoke an invented task status; corrected)"),
            LiveEvent::Error { message } => eprintln!("error: {message}"),
            LiveEvent::Ended => {}
        },
    };
    println!("Gemini Live ({} · voice {}): mic {} · speaker {}. Talk any time; interrupt freely.", config.model, config.voice, mic.device, speaker.device);
    let (mic_name, speaker_name) = (mic.device.clone(), speaker.device.clone());

    // خيط إلغاء الصدى: يرسل للجلسة دفعات 100ms نظيفة من صوت المستخدم
    let (clean_tx, clean_rx) = mpsc::unbounded_channel::<Vec<f32>>();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let aec_stop = stop.clone();
    let speaker_rate = speaker.rate;
    let level_tx = config.events.clone();
    let aec_thread = std::thread::spawn(move || -> Result<(), String> {
        let (mut played_peak, mut quiet) = (0.0_f32, true);
        let mut aec = EchoCanceller::new(40)?;
        let mut to16k = StreamResampler::new(speaker_rate, super::audio::RATE);
        let mut heard_at = std::time::Instant::now();
        let (mut render, mut capture, mut batch) = (Vec::new(), Vec::new(), Vec::new());
        while !aec_stop.load(std::sync::atomic::Ordering::Relaxed) {
            loop {
                match tap_rx.try_recv() {
                    Ok(played) => {
                        played_peak = played_peak.max(rms(&played));
                        render.extend(to16k.process(&played));
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    // انتهاء هذا الخيط يغلق صوت المستخدم فتنتهي الجلسة بالسبب بدل أن تبقى صامتة
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err("The speaker was disconnected, so the live conversation ended.".into()),
                }
            }
            while render.len() >= FRAME {
                aec.push_render(&render.drain(..FRAME).collect::<Vec<_>>())?;
            }
            let samples = match receive(&mic_rx, Duration::from_millis(100)) {
                Received::Samples(samples) => samples,
                Received::Idle if heard_at.elapsed() < STALLED => continue,
                Received::Idle | Received::Lost if aec_stop.load(std::sync::atomic::Ordering::Relaxed) => break,
                Received::Idle | Received::Lost => return Err("The microphone was disconnected, so the live conversation ended.".into()),
            };
            heard_at = std::time::Instant::now();
            capture.extend(samples);
            // ما تراكم أثناء ضغط المعالج يُلحق دفعة واحدة ثم يُقصّ: لا يُرسل لـ Gemini صوت أقدم من الحد
            while let Ok(more) = mic_rx.try_recv() { capture.extend(more); }
            if trim_backlog(&mut capture, MAX_BACKLOG) { batch.clear(); }
            while capture.len() >= FRAME {
                batch.extend(aec.process_capture(&capture.drain(..FRAME).collect::<Vec<_>>())?);
            }
            if batch.len() >= 1_600 {
                // مستوى ما بعد إلغاء الصدى = صوت المستخدم وحده؛ صوت السماعة = صوت NETRON
                let (you, netron) = (loudness(rms(&batch)), loudness(std::mem::take(&mut played_peak)));
                let active = you > 0.04 || netron > 0.04;
                if let Some(tx) = &level_tx {
                    if active || !quiet { let _ = tx.send(LiveEvent::Level { you, netron }); }
                }
                quiet = !active;
                if clean_tx.send(std::mem::take(&mut batch)).is_err() { return Ok(()); }
            }
        }
        Ok(())
    });

    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    let (bus, task_events) = TaskBus::new(worker);
    // نسخة للإلغاء عند نهاية الجلسة: المهام لا تبقى تعمل بعد إغلاق Live
    let bus = Arc::new(bus);
    let tasks = bus.clone();
    // الرؤية: قناة الواجهة نفسها، وبث الشاشة يضيف إليها إطاراً كل ثانية ما دام المفتاح مفعّلاً
    let (local_tx, local_rx) = mpsc::unbounded_channel();
    let vision_rx = config.vision_rx.take().unwrap_or(local_rx);
    let (vision_tx, screen) = match &config.vision {
        Some(v) => (v.tx.clone(), v.screen.clone()),
        None => (local_tx, Arc::new(std::sync::atomic::AtomicBool::new(false))),
    };
    let streamer = tokio::spawn(stream_screen(vision_tx, screen.clone(), config.events.clone()));
    let session = tokio::spawn(gemini_session::run(
        GeminiConfig { url: format!("{ENDPOINT}?key={}", config.api_key), model: config.model.clone(), voice: config.voice.clone(), persona: config.persona.clone(), opening: config.opening.clone(), languages: config.languages.clone(), screen },
        clean_rx,
        bus,
        task_events,
        out_tx,
        vision_rx,
    ));

    let deadline = tokio::time::sleep(Duration::from_secs_f32(config.seconds.clamp(5.0, 6.0 * 3600.0)));
    tokio::pin!(deadline);
    let stop_signal = config.stop.clone();
    let stopped = async move {
        match stop_signal {
            Some(notify) => notify.notified().await,
            None => std::future::pending::<()>().await,
        }
    };
    tokio::pin!(stopped);
    // محوّل واحد للرد كله: تحويل كل دفعة وحدها يترك طقطقة عند حدودها
    let mut to_speaker = StreamResampler::new(OUTPUT_RATE, speaker.rate);
    let (mut said, mut heard) = (String::new(), String::new());
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            _ = &mut stopped => break,
            o = out_rx.recv() => {
                let Some(o) = o else { break };
                match o {
                    GeminiOut::Ready => report(LiveEvent::Connected { mic: mic_name.clone(), speaker: speaker_name.clone() }),
                    GeminiOut::Audio(samples) => {
                        // بداية رد = انتهى كلام المستخدم: ننشر ما سمعناه جملةً واحدة
                        if !heard.trim().is_empty() {
                            report(LiveEvent::Heard { text: std::mem::take(&mut heard).trim().to_string() });
                        }
                        lock_queue(&queue).push("", to_speaker.process(&samples));
                    }
                    GeminiOut::Hush => {
                        lock_queue(&queue).clear();
                        to_speaker = StreamResampler::new(OUTPUT_RATE, speaker.rate);
                        report(LiveEvent::Interrupted);
                    }
                    GeminiOut::Heard(t) => heard.push_str(&t),
                    // التفريغ يصل كلمات متتالية؛ ننشره جملةً عند علامة النهاية
                    GeminiOut::Said(t) => {
                        said.push_str(&t);
                        if said.trim_end().ends_with(['.', '!', '?', '؟']) {
                            let sentence = std::mem::take(&mut said).trim().to_string();
                            // «ملاحظة نظام» نطقها Gemini بنفسه لا تُسجَّل كأنها حقيقة
                            if !super::live_guard::is_fabricated(&sentence) {
                                report(LiveEvent::Said { text: sentence });
                            }
                        }
                    }
                    // المحادثة تعرض الهدف وحده؛ كلام المستخدم المرفق تعليمات داخلية للعقل لا تُعرض
                    GeminiOut::Delegated { id, goal } => report(LiveEvent::Task { id, goal: goal.split("

").next().unwrap_or_default().to_string() }),
                    GeminiOut::Outcome { id, ok, text } => report(LiveEvent::TaskResult { id, ok, text }),
                    GeminiOut::Fabricated | GeminiOut::Unstarted => report(LiveEvent::Fabricated),
                    GeminiOut::Error(e) => report(LiveEvent::Error { message: e }),
                }
            }
        }
    }
    if !said.trim().is_empty() && !super::live_guard::is_fabricated(&said) {
        report(LiveEvent::Said { text: said.trim().to_string() });
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    streamer.abort();
    session.abort();
    let result = session.await;
    tasks.cancel_all().await;
    drop((mic, speaker));
    aec_thread.join().map_err(|_| "echo thread panicked".to_string())??;
    // سبب الفشل (مفتاح مرفوض، نموذج غير متاح) يعود للمستدعي: هو من ينشره ثم «انتهت» بعد تحرير الجلسة
    match result {
        Ok(Err(e)) => Err(e),
        _ => Ok(()),
    }
}

/// قفل الطابور متحمّل للتسمم: ذعر سابق لا يُسقط الجلسة (الطابور بيانات صوت فقط).
fn lock_queue(queue: &Mutex<PlaybackQueue>) -> std::sync::MutexGuard<'_, PlaybackQueue> {
    queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// أقصى صوت متأخر مسموح (16kHz): 400ms. أكثر من ذلك يعني أن المعالج كان مشغولاً،
/// وإرساله كله كان يؤخر الرد دقائق ويبدو للخادم كلاماً متصلاً لا ينتهي.
const MAX_BACKLOG: usize = 6_400;

/// يُبقي أحدث `max` عينة فقط؛ يعيد true إن قُصّ شيء.
fn trim_backlog(capture: &mut Vec<f32>, max: usize) -> bool {
    if capture.len() <= max { return false; }
    let cut = capture.len() - max;
    capture.drain(..cut);
    true
}

/// يحوّل RMS الخطي إلى مقياس إدراكي 0..1 (‎-50dB → 0، ‎-10dB → 1).
fn loudness(rms: f32) -> f32 {
    if rms <= 0.0 { return 0.0; }
    ((20.0 * rms.log10() + 50.0) / 40.0).clamp(0.0, 1.0)
}

/// بث الشاشة لـ Gemini Live: إطار كل ثانية ما دام المفتاح مفعّلاً، مع تنبيه نصي عند البدء والإيقاف.
/// أول فشل في الالتقاط يُبلَّغ للمستخدم (كانت المشاركة تبدو تعمل ولا يصل شيء).
async fn stream_screen(tx: mpsc::UnboundedSender<super::gemini_session::VisionInput>, screen: Arc<std::sync::atomic::AtomicBool>, events: Option<mpsc::UnboundedSender<LiveEvent>>) {
    use std::sync::atomic::Ordering;
    let (mut sharing, mut failing) = (false, false);
    let mut tick = tokio::time::interval(Duration::from_millis(SCREEN_FRAME_MS));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let on = screen.load(Ordering::Relaxed);
        if !on {
            failing = false;
            if std::mem::take(&mut sharing) {
                let note = "[System] The user stopped sharing their screen. You no longer see it; do not describe it as if it were live.".to_string();
                if tx.send(super::gemini_session::VisionInput { image: None, note: Some(note) }).is_err() {
                    return;
                }
            }
            continue;
        }
        let frame = match crate::screen::capture(crate::screen::LIVE_MAX_WIDTH).await {
            Ok(frame) => frame,
            Err(err) => {
                if !std::mem::replace(&mut failing, true) {
                    if let Some(events) = &events {
                        let _ = events.send(LiveEvent::Error { message: format!("Screen sharing: {err}") });
                    }
                }
                continue;
            }
        };
        failing = false;
        let note = (!sharing).then(|| "[System] The user is now sharing their screen with you live; you receive a new frame every second. Use it to answer questions about what is on the screen.".to_string());
        sharing = true;
        if tx.send(super::gemini_session::VisionInput { image: Some(frame.image), note }).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod level_tests {
    use super::*;
    /// قفل الطابور يتحمل التسمم: ذعر في خيط آخر لا يُسقط الجلسة الحية كلها.
    #[test]
    fn playback_queue_lock_survives_poison() {
        let q = Arc::new(Mutex::new(PlaybackQueue::default()));
        let poison = q.clone();
        let _ = std::thread::spawn(move || {
            let _g = poison.lock().unwrap();
            panic!("poison");
        })
        .join();
        assert!(q.is_poisoned());
        lock_queue(&q).push("", vec![0.1]);
        lock_queue(&q).clear();
    }

    /// خارج ويندوز لا التقاط: الفشل يُبلَّغ مرة واحدة لا كل ثانية ولا بصمت.
    #[cfg(not(windows))]
    #[tokio::test]
    async fn a_failing_screen_share_is_reported_once() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let (events, mut seen) = mpsc::unbounded_channel();
        let task = tokio::spawn(stream_screen(tx, Arc::new(std::sync::atomic::AtomicBool::new(true)), Some(events)));
        let first = tokio::time::timeout(Duration::from_secs(3), seen.recv()).await.unwrap().unwrap();
        assert!(matches!(first, LiveEvent::Error { message } if message.contains("Screen sharing")));
        assert!(tokio::time::timeout(Duration::from_millis(1_300), seen.recv()).await.is_err());
        task.abort();
    }

    #[test]
    fn backlog_keeps_only_the_newest_audio() {
        let mut c: Vec<f32> = (0..10).map(|i| i as f32).collect();
        assert!(!trim_backlog(&mut c, 10));
        assert!(trim_backlog(&mut c, 4));
        assert_eq!(c, vec![6.0, 7.0, 8.0, 9.0]);
    }

    #[test]
    fn loudness_maps_silence_to_zero_and_speech_up() {
        assert_eq!(loudness(rms(&[])), 0.0);
        assert_eq!(loudness(rms(&[0.0; 160])), 0.0);
        assert!(loudness(0.003) < 0.04, "قاع الضوضاء لا يُعدّ كلاماً");
        assert!(loudness(0.1) > 0.7);
        assert_eq!(loudness(1.0), 1.0);
    }
}
