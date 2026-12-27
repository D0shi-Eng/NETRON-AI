//! جلسة Gemini Live: اتصال WebSocket واحد يحمل الصوت في الاتجاهين.
//! الميكروفون (بعد إلغاء الصدى) → Gemini → صوت للسماعة؛ المهام تُفوَّض إلى `TaskBus`
//! ونتائجها تُرسل لـ Gemini نصاً لينطقها.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use super::bus::{TaskBus, TaskEvent};
use super::gemini::GeminiEvent;

/// ما تخرجه الجلسة للحلقة الحية.
#[derive(Debug, Clone, PartialEq)]
pub enum GeminiOut {
    Ready,
    /// صوت الرد بمعدل 24kHz.
    Audio(Vec<f32>),
    /// مقاطعة: أوقف الصوت وأفرغ الطابور.
    Hush,
    Heard(String),
    Said(String),
    Delegated { id: u64, goal: String },
    /// النتيجة الحقيقية لمهمة (من NETRON لا من Gemini): تُعرض وتُسجَّل كما هي.
    Outcome { id: u64, ok: bool, text: String },
    /// Gemini نطق «ملاحظة نظام» مختلقة؛ صُحح.
    Fabricated,
    /// Gemini ادّعى تنفيذاً ولا مهمة بدأت؛ أُلزم بالتفويض أو بقول الحقيقة.
    Unstarted,
    Error(String),
}

/// صورة تدخل الجلسة: رفع من المستخدم أو إطار من بث الشاشة. `note` تعليمة نصية ترافقها.
#[derive(Debug, Clone, PartialEq)]
pub struct VisionInput {
    /// None = نص فقط (سؤال مكتوب/اختبار) بلا إطار صورة.
    pub image: Option<crate::providers::ImagePart>,
    pub note: Option<String>,
}

pub struct GeminiConfig {
    /// العنوان الكامل بما فيه `?key=`.
    pub url: String,
    pub model: String,
    pub voice: String,
    pub persona: String,
    /// نص يُرسل فور الاتصال (أمر قاله المستخدم بعد «يا نيترون» قبل فتح الجلسة).
    pub opening: Option<String>,
    /// لغات الرد المسموحة (الأولى هي الأساسية)؛ أساس كشف الرد بلغة خاطئة أو على كلام مسموع خطأً.
    pub languages: Vec<String>,
    /// مفتاح مشاركة الشاشة بيد المستخدم: `look_at_screen` لا يلتقط شيئاً وهو مطفأ.
    pub screen: Arc<std::sync::atomic::AtomicBool>,
}

/// رد `look_at_screen` والمشاركة مطفأة: النموذج السحابي لا يقرر وحده رؤية الشاشة.
const SCREEN_OFF: &str = "Screen sharing is off, so nothing was captured and you cannot see the screen. Tell the user to turn on screen sharing in NETRON if they want you to look, then try again.";

/// انقطاع الصوت الذي يُعدّ نهاية للتدفق (الدفعات العادية كل 100ms).
const STREAM_GAP: Duration = Duration::from_millis(700);

/// جمود الخادم: يعلن بدء كلام المستخدم ثم لا يرسل شيئاً (سلوك متكرر في بعض نماذج
/// Live). كان هذا يترك المستخدم بلا رد دقائق. بعد هذه المدة بلا أي إطار نعيد الاتصال.
const STALL: Duration = Duration::from_secs(4);

const STALLED: &str = "Gemini stopped responding";

/// النموذج البديل عند الجمود: الأثبت في قياسنا، يرد خلال أقل من ثانية.
pub const LIVE_FALLBACK: &str = "gemini-3.1-flash-live-preview";

/// نماذج ثبت جمودها مؤخراً ولحظة ذلك: الجلسات التالية تبدأ بالبديل مباشرة بلا انتظار.
/// القيد ينتهي بعد STALL_MEMORY: كان جمود واحد يخفّض النموذج المختار حتى إعادة تشغيل التطبيق.
static STALLED_MODELS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> = std::sync::LazyLock::new(Default::default);

/// مدة تجنّب نموذج ثبت جموده.
const STALL_MEMORY: Duration = Duration::from_secs(10 * 60);

/// هل ما زال الجمود المسجَّل لحظة `marked` سارياً عند `now`؟
fn still_stalled(marked: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(marked) < STALL_MEMORY
}

/// النموذج الذي تُفتح به الجلسة: المختار، إلا إن ثبت جموده مؤخراً فالبديل.
fn effective_model(chosen: &str) -> String {
    let now = std::time::Instant::now();
    let stalled = STALLED_MODELS
        .lock()
        .map(|mut s| {
            s.retain(|_, marked| still_stalled(*marked, now));
            s.contains_key(chosen)
        })
        .unwrap_or(false);
    if stalled && chosen != LIVE_FALLBACK { LIVE_FALLBACK.to_string() } else { chosen.to_string() }
}
/// الجمود يُحسب بعد أن يسكت المستخدم فعلاً: أثناء جملة طويلة قد لا يرسل الخادم شيئاً، وإعادة
/// الاتصال وقتها كانت تقطع الكلام. ضجيج متصل لا يسكت أبداً، فهناك حد أقصى مطلق.
const QUIET_BEFORE_STALL: Duration = Duration::from_millis(2_500);
const STALL_HARD: Duration = Duration::from_secs(15);
/// ما فوقه يُعدّ صوت كلام (RMS بعد إلغاء الصدى؛ قاع الضوضاء ≈ 0.0002–0.003).
const VOICE_RMS: f32 = 0.012;

/// هل يُعدّ صمت الخادم جموداً؟
fn stalled(open: bool, server_silent: Duration, user_quiet: Duration) -> bool {
    open && server_silent >= STALL && (user_quiet >= QUIET_BEFORE_STALL || server_silent >= STALL_HARD)
}

/// صوت الدور الحالي المحفوظ لإعادة إرساله بعد إعادة الاتصال (≈15 ث بدفعات 100ms)،
/// وما قبل بدء الدور (≈0.5 ث) حتى لا يضيع أول الكلام.
const REPLAY_CHUNKS: usize = 150;
const PREROLL_CHUNKS: usize = 5;

/// أقصى عدد لإعادة الاتصال داخل نافذة RECONNECT_WINDOW قبل الاستسلام.
const MAX_RECONNECTS: u32 = 5;
const RECONNECT_WINDOW: Duration = Duration::from_secs(60);

/// ميزانية إعادة الاتصال بنافذة زمنية: كان العدّاد يُصفَّر بعد كل إعداد ناجح، فخادم يقبل
/// الإعداد ثم يقطع فوراً يدخل حلقة إعادة اتصال لا تنتهي.
#[derive(Default)]
struct ReconnectBudget {
    recent: std::collections::VecDeque<std::time::Instant>,
}

impl ReconnectBudget {
    /// يسجل محاولة عند `now`؛ false = تجاوزنا الحد داخل النافذة.
    fn allow(&mut self, now: std::time::Instant) -> bool {
        while self.recent.front().is_some_and(|t| now.saturating_duration_since(*t) >= RECONNECT_WINDOW) {
            self.recent.pop_front();
        }
        if self.recent.len() >= MAX_RECONNECTS as usize {
            return false;
        }
        self.recent.push_back(now);
        true
    }

    /// عدد المحاولات في النافذة الحالية (لتباعد الانتظار).
    fn count(&self) -> u32 {
        self.recent.len() as u32
    }
}

/// كيف انتهى اتصال واحد.
#[derive(Debug, PartialEq)]
enum Ended {
    /// أُغلقت قناة الميكروفون: المستخدم أنهى الجلسة.
    Local,
    /// الخادم أغلق الاتصال؛ `planned` = بعد إنذار goAway (حد زمن الاتصال).
    Remote { planned: bool },
}

/// صوت المستخدم الذي لم يُجب بعد: يُعاد إرساله على الاتصال الجديد فلا يُطلب من المستخدم التكرار.
#[derive(Default)]
struct Replay {
    chunks: std::collections::VecDeque<Vec<f32>>,
    /// الخادم أعلن بدء كلام ولم يصل رد بعد
    open: bool,
}

impl Replay {
    fn push(&mut self, chunk: &[f32]) {
        self.chunks.push_back(chunk.to_vec());
        let cap = if self.open { REPLAY_CHUNKS } else { PREROLL_CHUNKS };
        while self.chunks.len() > cap {
            self.chunks.pop_front();
        }
    }
    fn answered(&mut self) {
        self.open = false;
        while self.chunks.len() > PREROLL_CHUNKS {
            self.chunks.pop_front();
        }
    }
}

/// يشغّل الجلسة حتى تُغلق قناة الميكروفون. الانقطاع (مثل os error 10054) أو حد زمن الاتصال
/// أو جمود الخادم يُعاد وصله تلقائياً بمقبض الاستئناف فيبقى الحوار نفسه، ويُعاد إرسال الكلام
/// الذي لم يُجب. كان الانقطاع ينهي الجلسة بخطأ، والجمود يترك المستخدم بلا رد.
pub async fn run(
    config: GeminiConfig,
    mut mic: mpsc::UnboundedReceiver<Vec<f32>>,
    bus: Arc<TaskBus>,
    mut task_events: mpsc::UnboundedReceiver<TaskEvent>,
    out: mpsc::UnboundedSender<GeminiOut>,
    mut vision: mpsc::UnboundedReceiver<VisionInput>,
) -> Result<(), String> {
    let (mut resume, mut budget, mut first) = (None::<String>, ReconnectBudget::default(), true);
    let mut model = effective_model(&config.model);
    let mut replay = Replay::default();
    // المهام الجارية تبقى معروفة عبر إعادة الاتصال
    let mut state = super::live_guard::LiveState::default();
    loop {
        let mut ready = false;
        let result = run_once(&config, &model, first, &mut resume, &mut ready, &mut replay, &mut mic, bus.clone(), &mut task_events, &mut state, &out, &mut vision).await;
        first = false;
        match result {
            Ok(Ended::Local) => return Ok(()),
            // إغلاق عادي من الخادم بلا إمكانية استئناف: انتهت الجلسة
            Ok(Ended::Remote { planned: false }) if resume.is_none() => return Ok(()),
            // فشل قبل أي اتصال ناجح (مفتاح مرفوض، نموذج غير متاح): لا إعادة
            Err(e) if resume.is_none() && !ready && !e.starts_with(STALLED) => return Err(e),
            Err(e) if !budget.allow(std::time::Instant::now()) => return Err(e),
            Ok(_) if !budget.allow(std::time::Instant::now()) => return Err(format!("Gemini Live dropped the connection {MAX_RECONNECTS} times within {} s; stopped reconnecting.", RECONNECT_WINDOW.as_secs())),
            other => {
                if matches!(&other, Err(e) if e.starts_with(STALLED)) && model != LIVE_FALLBACK {
                    // جمود النموذج: نسجله ونكمل الحوار بالبديل (كلام المستخدم يُعاد إرساله)
                    if let Ok(mut s) = STALLED_MODELS.lock() { s.insert(model.clone(), std::time::Instant::now()); }
                    debug(&format!("[live] {model} stalled; switching to {LIVE_FALLBACK}"));
                    let _ = out.send(GeminiOut::Error(format!("{model} stopped responding; switched to {LIVE_FALLBACK} and resent what you said.")));
                    model = LIVE_FALLBACK.to_string();
                }
                debug(&format!("[live] reconnecting after {other:?}"));
                tokio::time::sleep(Duration::from_millis(200 * u64::from(budget.count()))).await;
                // ما قيل أثناء إعادة الاتصال يُضم للصوت غير المُجاب ويُرسل على الاتصال الجديد
                while let Ok(chunk) = mic.try_recv() {
                    replay.push(&chunk);
                }
            }
        }
    }
}

fn debug(line: &str) {
    if std::env::var_os("NETRON_LIVE_DEBUG").is_some() {
        eprintln!("{line}");
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_once(
    config: &GeminiConfig,
    model: &str,
    first: bool,
    resume: &mut Option<String>,
    ready: &mut bool,
    replay: &mut Replay,
    mic: &mut mpsc::UnboundedReceiver<Vec<f32>>,
    bus: Arc<TaskBus>,
    task_events: &mut mpsc::UnboundedReceiver<TaskEvent>,
    state: &mut super::live_guard::LiveState,
    out: &mpsc::UnboundedSender<GeminiOut>,
    vision: &mut mpsc::UnboundedReceiver<VisionInput>,
) -> Result<Ended, String> {
    use super::gemini::{audio_message, image_message, parse_server, setup_message_resuming, tool_response, CANCEL_TASK, LOOK_AT_SCREEN, TASK_STATUS};
    use super::live_guard::{brain_context, correction, task_note, unstarted_correction, update_note, Verdict, UPDATE_EVERY};
    use async_tungstenite::tungstenite::Message;
    use futures_util::StreamExt;
    use std::time::Instant;

    // rustls يحتاج مزوّد تشفير صريحاً قبل أول اتصال wss (مثل Edge)
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (ws, _) = async_tungstenite::tokio::connect_async(config.url.as_str())
        .await
        .map_err(|e| format!("Gemini Live connection failed: {}", redact(&e.to_string())))?;
    let (mut tx, mut rx) = ws.split();
    let send = |v: serde_json::Value| Message::Text(v.to_string().into());
    tx.send(send(setup_message_resuming(model, &config.voice, &config.persona, resume.as_deref()))).await.map_err(|e| e.to_string())?;

    // ننتظر تأكيد الإعداد؛ المفتاح الخاطئ يصل خطأً أو إغلاقاً مع سبب
    tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(msg) = rx.next().await {
            match msg.map_err(|e| e.to_string())? {
                Message::Close(frame) => return Err(format!("Gemini closed the connection: {}", frame.map(|f| f.reason.to_string()).unwrap_or_default())),
                other => {
                    for event in frame_text(&other).map(|t| parse_server(&t)).unwrap_or_default() {
                        match event {
                            GeminiEvent::SetupComplete => return Ok(()),
                            GeminiEvent::Error(e) => return Err(e),
                            _ => {}
                        }
                    }
                }
            }
        }
        Err("Gemini closed the connection during setup.".to_string())
    })
    .await
    .map_err(|_| "Gemini setup timed out.".to_string())??;
    *ready = true;
    let _ = out.send(GeminiOut::Ready);
    if let Some(text) = config.opening.as_deref().map(str::trim).filter(|t| first && !t.is_empty()) {
        tx.send(send(serde_json::json!({ "realtimeInput": { "text": text } }))).await.map_err(|e| e.to_string())?;
    }
    // كلام لم يُجب على الاتصال السابق: يُرسل الآن ليرد عليه الخادم
    if replay.open && !replay.chunks.is_empty() {
        debug(&format!("[live] replaying {} unanswered audio chunks", replay.chunks.len()));
        for chunk in replay.chunks.iter() {
            tx.send(send(audio_message(chunk))).await.map_err(|e| e.to_string())?;
        }
    }

    // العقل الحالي في سياق Gemini من أول لحظة، ويُحدَّث كلما غيّره المستخدم (فحص كل 5 ث)
    let mut known_brain = bus.brain().await;
    tx.send(send(brain_context(&known_brain))).await.map_err(|e| e.to_string())?;
    let mut brain_checked = Instant::now();
    let ended;
    let mut going_away = false;
    // إن توقف تدفق الصوت (معالج مشغول أو ميكروفون متجمد) يبقى الخادم ينتظر نهاية الكلام بلا حد؛
    // audioStreamEnd يخبره أن الصوت انقطع فيرد على ما سمعه فوراً
    let mut last_audio: Option<Instant> = None;
    // آخر إطار من الخادم: يكشف الجمود بعد إعلانه بدء الكلام
    let mut last_server = Instant::now();
    let mut last_voice = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                if last_audio.is_some_and(|t| t.elapsed() >= STREAM_GAP) {
                    last_audio = None;
                    tx.send(send(serde_json::json!({ "realtimeInput": { "audioStreamEnd": true } }))).await.map_err(|e| e.to_string())?;
                }
                if brain_checked.elapsed() >= Duration::from_secs(5) {
                    brain_checked = Instant::now();
                    let now = bus.brain().await;
                    if now != known_brain {
                        tx.send(send(brain_context(&now))).await.map_err(|e| e.to_string())?;
                        known_brain = now;
                    }
                }
                // ادعى التنفيذ ولم يفوّض خلال المهلة: يُلزم بالتفويض أو بقول الحقيقة
                if state.unstarted_due() {
                    let _ = out.send(GeminiOut::Unstarted);
                    tx.send(send(serde_json::json!({ "realtimeInput": { "text": unstarted_correction() } }))).await.map_err(|e| e.to_string())?;
                }
                // المهام الطويلة لا تبقى صامتة: تحديث دوري حقيقي من السجل
                for update in state.tasks.due_updates(UPDATE_EVERY) {
                    state.spoken.acted();
                    tx.send(send(serde_json::json!({ "realtimeInput": { "text": update_note(&update) } }))).await.map_err(|e| e.to_string())?;
                }
                if stalled(replay.open, last_server.elapsed(), last_voice.elapsed()) {
                    // الاستئناف يعيد الدور العالق نفسه: نغلق الاتصال ونبدأ جلسة نظيفة
                    let _ = tx.send(Message::Close(None)).await;
                    *resume = None;
                    return Err(format!("{STALLED} for {} s after hearing speech", STALL.as_secs()));
                }
            }
            chunk = mic.recv() => {
                let Some(chunk) = chunk else { ended = Ended::Local; break };
                last_audio = Some(Instant::now());
                let rms = super::audio::rms(&chunk);
                if rms > VOICE_RMS { last_voice = Instant::now(); }
                replay.push(&chunk);
                tx.send(send(audio_message(&chunk))).await.map_err(|e| e.to_string())?;
            }
            Some(input) = vision.recv() => {
                if let Some(image) = &input.image {
                    tx.send(send(image_message(image))).await.map_err(|e| e.to_string())?;
                }
                if let Some(note) = input.note {
                    tx.send(send(serde_json::json!({ "realtimeInput": { "text": note } }))).await.map_err(|e| e.to_string())?;
                }
            }
            msg = rx.next() => {
                let msg = match msg {
                    None => { ended = Ended::Remote { planned: going_away }; break }
                    Some(Err(e)) => return Err(e.to_string()),
                    Some(Ok(Message::Close(frame))) => {
                        let reason = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                        if !reason.is_empty() && !going_away && resume.is_none() {
                            let _ = out.send(GeminiOut::Error(format!("Gemini closed: {reason}")));
                        }
                        ended = Ended::Remote { planned: going_away };
                        break;
                    }
                    Some(Ok(m)) => m,
                };
                last_server = Instant::now();
                if let Some(t) = frame_text(&msg).filter(|_| std::env::var_os("NETRON_LIVE_DEBUG").is_some()) {
                    debug(&format!("[live] {}", t.chars().take(160).collect::<String>()));
                }
                for event in frame_text(&msg).map(|t| parse_server(&t)).unwrap_or_default() {
                    match event {
                        GeminiEvent::Audio(samples) => { replay.answered(); let _ = out.send(GeminiOut::Audio(samples)); }
                        GeminiEvent::SpeechStarted => replay.open = true,
                        GeminiEvent::Interrupted => { let _ = out.send(GeminiOut::Hush); }
                        GeminiEvent::Heard(t) => {
                            state.words.heard(&t);
                            state.spoken.heard(&t);
                            let _ = out.send(GeminiOut::Heard(t));
                            // أمر الإيقاف ينفَّذ هنا حتمياً، لا ينتظر أن يفهمه النموذج
                            if !state.stopped_this_turn && state.tasks.has_running() && super::live_guard::is_stop_command(state.words.current()) {
                                state.stopped_this_turn = true;
                                let mut stopped = Vec::new();
                                for id in state.tasks.targets(None) {
                                    if bus.cancel(id).await { stopped.push(id); }
                                    state.tasks.finish(id, "cancelled", "Stopped at the user's request.");
                                }
                                state.words.clear();
                                if !stopped.is_empty() {
                                    let _ = out.send(GeminiOut::Outcome { id: stopped[0], ok: false, text: "Stopped at the user's request.".into() });
                                    tx.send(send(serde_json::json!({ "realtimeInput": { "text": super::live_guard::stopped_note(&stopped) } }))).await.map_err(|e| e.to_string())?;
                                }
                            }
                        }
                        GeminiEvent::Said(t) => { state.spoken.said(&t); let _ = out.send(GeminiOut::Said(t)); }
                        GeminiEvent::ToolCall { id, name, args } => {
                            replay.answered();
                            if name != LOOK_AT_SCREEN { state.spoken.acted(); state.unstarted_since = None; }
                            let goal = args["goal"].as_str().unwrap_or_default().trim().to_string();
                            let result = if name == LOOK_AT_SCREEN && !config.screen.load(std::sync::atomic::Ordering::Relaxed) {
                                serde_json::json!({ "status": "off", "message": SCREEN_OFF })
                            } else if name == LOOK_AT_SCREEN {
                                // الإطار يُرسل قبل الرد على الأداة فيراه النموذج حين يكمل
                                match crate::screen::capture(crate::screen::LIVE_MAX_WIDTH).await {
                                    Ok(frame) => {
                                        tx.send(send(image_message(&frame.image))).await.map_err(|e| e.to_string())?;
                                        serde_json::json!({ "status": "ok", "note": "The current screen was just sent to you as an image frame. Answer from what you see." })
                                    }
                                    Err(e) => serde_json::json!({ "status": "error", "message": e }),
                                }
                            } else if name == "delegate_task" && super::live_guard::is_note(&goal) {
                                // نسخ Gemini ملاحظة NETRON نفسها كهدف (يحدث أحياناً)
                                serde_json::json!({ "status": "error", "message": "The goal must be the user's own request, not a [NETRON] note. Call delegate_task again with what the user asked for." })
                            } else if name == "delegate_task" && !goal.is_empty() {
                                let goal = state.words.attach(&goal);
                                match (state.tasks.running_same(&goal), bus.brain().await) {
                                    // الطلب نفسه يعمل فعلاً: لا نكدّس نسخة ثانية
                                    (Some(id), _) => serde_json::json!({ "status": "already_running", "taskId": id, "note": "This exact task is already running; it was not started again. Tell the user it is still in progress." }),
                                    (None, Err(problem)) => serde_json::json!({ "status": "error", "message": format!("Not started: {problem}"), "note": "Nothing was started. Tell the user this exact reason." }),
                                    (None, Ok(brain)) => {
                                        let task = bus.delegate(&goal).await;
                                        state.tasks.started(task, &goal, &brain);
                                        let _ = out.send(GeminiOut::Delegated { id: task, goal });
                                        serde_json::json!({ "status": "started", "taskId": task, "taskBrain": brain, "note": "Started, NOT finished. Say only that you started it. Its real result arrives later as a [NETRON] Task note; until then never say it is done." })
                                    }
                                }
                            } else if name == CANCEL_TASK {
                                let targets = state.tasks.targets(args["taskId"].as_u64());
                                let mut cancelled = Vec::new();
                                state.words.clear();
                                for id in targets {
                                    if bus.cancel(id).await { cancelled.push(id); }
                                    state.tasks.finish(id, "cancelled", "Stopped at the user's request.");
                                }
                                if cancelled.is_empty() {
                                    serde_json::json!({ "status": "error", "message": "No matching task is running; nothing was stopped." })
                                } else {
                                    serde_json::json!({ "status": "ok", "cancelled": cancelled })
                                }
                            } else if name == TASK_STATUS {
                                state.tasks.status(&bus.brain().await)
                            } else {
                                serde_json::json!({ "status": "error", "message": "Unknown tool or empty goal." })
                            };
                            tx.send(send(tool_response(&id, &name, result))).await.map_err(|e| e.to_string())?;
                        }
                        // حد زمن الاتصال: نعيد الوصل تلقائياً بمقبض الاستئناف بدل إنهاء الحوار
                        GeminiEvent::GoAway => going_away = true,
                        GeminiEvent::Resume(h) => *resume = Some(h),
                        GeminiEvent::Error(e) => { let _ = out.send(GeminiOut::Error(e)); }
                        GeminiEvent::TurnComplete => {
                            replay.answered();
                            state.words.turn_ended();
                            state.stopped_this_turn = false;
                            // ما قاله Gemini يُطابق بما حدث فعلاً: اختلاق حالة، أو ادعاء تنفيذ بلا مهمة
                            let fix = match state.spoken.end(state.tasks.has_running(), &config.languages) {
                                // الرد بلغة غير لغة المستخدم، أو على تفريغ بلغة غريبة : تصحيح فوري
                                Verdict::Misheard => Some(super::live_guard::misheard_correction(&config.languages)),
                                Verdict::WrongLanguage(lang) => Some(super::live_guard::wrong_language_correction(lang)),
                                Verdict::Fabricated => {
                                    let _ = out.send(GeminiOut::Fabricated);
                                    Some(correction(&state.tasks.status(&bus.brain().await)))
                                }
                                Verdict::ClaimedWithoutTask => {
                                    // يُحكم بعد المهلة إن لم يصل تفويض (انظر الفرع الدوري)
                                    state.unstarted_since = Some(Instant::now());
                                    None
                                }
                                Verdict::Fine => None,
                            };
                            if let Some(fix) = fix {
                                tx.send(send(serde_json::json!({ "realtimeInput": { "text": fix } }))).await.map_err(|e| e.to_string())?;
                            }
                        }
                        GeminiEvent::SetupComplete | GeminiEvent::SpeechEnded => {}
                    }
                }
            }
            Some(event) = task_events.recv() => {
                // النتيجة تُعطى لـ Gemini نصاً فيعلنها بصوته
                let note = match event {
                    TaskEvent::Finished { id, result } => {
                        let brain = state.tasks.brain_of(id);
                        let took = state.tasks.finish(id, "succeeded", &result);
                        let _ = out.send(GeminiOut::Outcome { id, ok: true, text: result.clone() });
                        Some(task_note(id, true, &result, took, brain.as_deref()))
                    }
                    TaskEvent::Failed { id, error } => {
                        let brain = state.tasks.brain_of(id);
                        let took = state.tasks.finish(id, "failed", &error);
                        let _ = out.send(GeminiOut::Outcome { id, ok: false, text: error.clone() });
                        Some(task_note(id, false, &error, took, brain.as_deref()))
                    }
                    // كل خطوة تُحفظ للسجل؛ الإبلاغ الصوتي دوري (UPDATE_EVERY) كي لا يقاطع الحوار بكل خطوة
                    TaskEvent::Progress { id, note } => {
                        state.tasks.progress(id, &note);
                        note.starts_with(super::live_guard::APPROVAL_WAIT).then(|| super::live_guard::approval_note(id, &note))
                    }
                    _ => None,
                };
                if let Some(text) = note {
                    state.spoken.acted();
                    tx.send(send(serde_json::json!({ "realtimeInput": { "text": text } }))).await.map_err(|e| e.to_string())?;
                }
            }
        }
    }
    let _ = tx.send(Message::Close(None)).await;
    Ok(ended)
}

/// Gemini يرسل JSON أحياناً في إطارات ثنائية؛ نقبل النوعين.
fn frame_text(msg: &async_tungstenite::tungstenite::Message) -> Option<String> {
    use async_tungstenite::tungstenite::Message;
    match msg {
        Message::Text(t) => Some(t.as_str().to_string()),
        Message::Binary(b) => String::from_utf8(b.to_vec()).ok(),
        _ => None,
    }
}

/// يحذف المفتاح من أي رسالة خطأ قد تتضمن العنوان.
fn redact(text: &str) -> String {
    match text.find("key=") {
        Some(i) => {
            let end = text[i..].find(|c: char| c == '&' || c.is_whitespace()).map_or(text.len(), |j| i + j);
            format!("{}key=***{}", &text[..i], &text[end..])
        }
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests;
