/**
 * المحادثة الحية داخل التطبيق (Gemini Live): تشغيل وإيقاف من الواجهة، والأحداث تصل كقناة "live".
 * عقل المهام هو وكيل نترون نفسه: ما يفوّضه Gemini يُنفَّذ فعلاً بأدوات نترون ثم يُقرأ ناتجه بالصوت.
 * الصوت (cpal) لا يعبر بين الخيوط، فالجلسة تعمل في خيط مستقل بمشغّل tokio خاص.
 */
use super::Runtime;
use crate::duplex::bus::TaskWorker;
use crate::duplex::gemini_session::VisionInput;
use crate::duplex::live::{run_gemini, GeminiLiveConfig, LiveEvent, LiveVision};
use crate::providers::ImagePart;
use crate::duplex::persona::{build, PersonaContext};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::{mpsc, Notify};

/// قناة أحداث الواجهة.
pub type Emit = Arc<dyn Fn(Value) + Send + Sync>;

/// مقبض الجلسة الحية الجارية: إيقاف + رؤية (صور وبث الشاشة).
#[derive(Clone)]
pub struct LiveHandle {
    stop: Arc<Notify>,
    vision: LiveVision,
}

/// حجز خانة الجلسة الحية: يُحرَّر عند الإسقاط ما لم يُستدعَ `keep` بعد إنشاء الخيط.
pub(crate) struct LiveReservation<'a> {
    slot: &'a std::sync::Mutex<Option<LiveHandle>>,
    stop: Arc<Notify>,
    kept: bool,
}

impl LiveReservation<'_> {
    /// الخيط بدأ: الخانة صارت ملكه (يمسحها عند انتهائه).
    pub(crate) fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for LiveReservation<'_> {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        // لا نمسح جلسة غيرنا
        if slot.as_ref().is_some_and(|h| Arc::ptr_eq(&h.stop, &self.stop)) {
            *slot = None;
        }
    }
}

/// فحص وحجز في خطوة واحدة تحت القفل: كان الفحص ثم الحجز بعد عدة await فيبدأ طلبان جلستين.
pub(crate) fn reserve_live(slot: &std::sync::Mutex<Option<LiveHandle>>, handle: LiveHandle) -> Result<LiveReservation<'_>, String> {
    let mut guard = slot.lock().map_err(|_| "live state poisoned".to_string())?;
    if guard.is_some() {
        return Err("A live conversation is already running.".into());
    }
    let stop = handle.stop.clone();
    *guard = Some(handle);
    Ok(LiveReservation { slot, stop, kept: false })
}

/// المدة التي تبقى فيها صورة مشاركة «حديثة» فتُرفق بالمهام المفوَّضة.
const LIVE_IMAGE_TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// وكيل نترون كعقل مهام للصوت الحي.
struct AgentWorker {
    runtime: Arc<Runtime>,
    emit: Emit,
    /// محادثة الجلسة الحية المفتوحة: المهام تُنفَّذ فيها فترى الأوامر السابقة ومجلد مشروعها
    /// (كانت كل مهمة صوتية تفتح محادثة «Voice · …» جديدة بلا سياق).
    session: String,
}

#[async_trait]
impl TaskWorker for AgentWorker {
    async fn run(&self, goal: String, progress: mpsc::UnboundedSender<String>) -> Result<String, String> {
        // العقل يُقرأ لحظة التنفيذ: كان يُثبَّت عند بدء الجلسة فيبقى القديم بعد أن يغيّره المستخدم
        let route = self.runtime.ready_task_brain().await?;
        let emit = self.emit.clone();
        // خطأ المزوّد (حد الاستخدام، 429، انقطاع) يُلتقط من أحداثه: كان نصه يعود رداً عادياً فيُسجَّل «نجحت»
        let provider_error = Arc::new(std::sync::Mutex::new(None::<String>));
        let seen = provider_error.clone();
        let text = self
            .runtime
            .chat_with(&super::jobs::task_goal(&goal), Some(self.session.clone()), route, move |event| {
                if let Some(note) = progress_note(&event) {
                    let _ = progress.send(note);
                }
                if event["type"] == "error" {
                    if let Ok(mut e) = seen.lock() {
                        e.get_or_insert_with(|| event["message"].as_str().unwrap_or("provider error").to_string());
                    }
                }
                emit(event)
            })
            .await;
        let error = provider_error.lock().ok().and_then(|e| e.clone());
        judge_task(text, error)
    }

    async fn brain(&self) -> Result<String, String> {
        self.runtime.ready_task_brain().await.map(|r| brain_name(&r))
    }
}

/// اسم العقل كما يُقال للمستخدم: «المزوّد / النموذج».
fn brain_name(r: &crate::settings::RouteChoice) -> String {
    let model = if r.model.is_empty() { "the provider's default model" } else { r.model.as_str() };
    format!("provider {}, model {model}", r.provider_id)
}

/// خطوة أداة من الوكيل كسطر تقدّم قصير للصوت (كانت المهام الطويلة صامتة حتى نهايتها).
fn progress_note(event: &Value) -> Option<String> {
    // بطاقة موافقة تنتظر المستخدم: تُعلن فوراً، وكان الصوت يقول «يضغط المفاتيح» والمهمة معلقة عليها
    if event["type"] == "approval" && event["id"] != "blocked" {
        let tool = event["tool"].as_str().unwrap_or("a tool");
        let what: String = event["summary"].as_str().unwrap_or("").chars().take(160).collect();
        return Some(format!("{}{tool}: {what}", crate::duplex::live_guard::APPROVAL_WAIT));
    }
    if event["type"] != "tool-start" {
        return None;
    }
    let name = event["name"].as_str().filter(|n| !n.is_empty())?;
    // التفصيل الفعلي (الأمر/المسار/مهمة الوكيل): كان الصوت يملأ الفراغ بعبارات من عنده
    Some(match event["detail"].as_str().filter(|d| !d.is_empty()) {
        Some(detail) => format!("using {name}: {detail}"),
        None => format!("using {name}"),
    })
}

/// مهمة توقفت قبل اكتمالها لا تُعلَن «انتهت»: كان Gemini يقول «بدأت/أنجزت» بينما الوكيل
/// بلغ حد الخطوات ولم يختر المجلد أصلاً.
fn judge_task(text: String, provider_error: Option<String>) -> Result<String, String> {
    // task_goal يطلب سطر STATUS؛ يُقرأ هنا كما في المهام الكتابية ولا يُمرَّر لـ Gemini
    let (report, status) = super::jobs::read_status(&text);
    if let Some(error) = provider_error.filter(|_| status != Some(true)) {
        // المزوّد أخطأ ولم يُعلن العقل اكتمالاً: فشل بسبب المزوّد الحرفي
        return Err(format!("The task brain's provider failed: {error}"));
    }
    if report.trim().is_empty() {
        Err("The task produced no answer.".into())
    } else if report.contains(crate::agent::STOP_MARKER) {
        Err(format!("NOT finished (stopped at the step limit). Report exactly this to the user, do not claim success: {report}"))
    } else if status == Some(false) {
        Err(format!("NOT finished (the task brain reported it is blocked). Report exactly this to the user, do not claim success: {report}"))
    } else {
        Ok(report)
    }
}

/// سطر نتيجة مهمة في المحادثة: بعلامة واضحة ونص العقل كما هو.
/// بلغة الواجهة.
fn task_result_line(id: u64, ok: bool, text: &str, arabic: bool) -> String {
    match (ok, arabic) {
        (true, true) => format!("✔ NETRON · مهمة #{id} انتهت: {text}"),
        (false, true) => format!("✖ NETRON · مهمة #{id} فشلت: {text}"),
        (true, false) => format!("✔ NETRON · task #{id} finished: {text}"),
        (false, false) => format!("✖ NETRON · task #{id} failed: {text}"),
    }
}

/// سطر تصحيح حين ينطق الصوت حالة مهمة لم تحدث، بلغة الواجهة.
fn fabricated_line(arabic: bool) -> &'static str {
    if arabic { "⚠ NETRON: الصوت نطق حالة مهمة غير حقيقية، وصُحّح بالحالة الفعلية." } else { "⚠ NETRON: the voice stated a task status that was not real; it was corrected with the actual status." }
}

/// آخر رسائل المحادثة كسياق لـ Gemini Live (محدود الطول، الأحدث آخراً).
fn recent_context(messages: &[Value]) -> String {
    const MAX_CHARS: usize = 3_000;
    let mut lines: Vec<String> = Vec::new();
    let mut used = 0;
    for m in messages.iter().rev().take(12) {
        let who = if m["role"] == "user" { "User" } else { "NETRON" };
        let text: String = m["content"].as_str().unwrap_or("").chars().take(500).collect();
        used += text.len();
        if used > MAX_CHARS { break; }
        lines.push(format!("{who}: {text}"));
    }
    if lines.is_empty() {
        return String::new();
    }
    lines.reverse();
    format!("

[EARLIER IN THIS CONVERSATION — context only, do not repeat it]
{}", lines.join("
"))
}

/// نهاية الجلسة: تُحرَّر الخانة أولاً ثم تُعلَن، فلا يُرفض بدء جديد فور وصول «انتهت».
fn finish_live(slot: &std::sync::Mutex<Option<LiveHandle>>, result: Result<(), String>, events: &mpsc::UnboundedSender<LiveEvent>) {
    *slot.lock().unwrap_or_else(|p| p.into_inner()) = None;
    if let Err(message) = result {
        let _ = events.send(LiveEvent::Error { message });
    }
    let _ = events.send(LiveEvent::Ended);
}

impl Runtime {
    /// لقطة الحقائق من الكود والإعدادات والسجل (بلا شبكة ولا تشغيل عمليات).
    pub(crate) async fn system_facts(&self, settings: &crate::settings::NetronSettings, task_brain: Option<String>) -> crate::duplex::facts::SystemFacts {
        let (skills_total, skills_active) = {
            let registry = self.skills.lock().await;
            let list = registry.list();
            (list.len(), list.iter().filter(|s| registry.is_active(&s.name)).count())
        };
        let memory_entries = self.memory.lock().await.all().len();
        let stops: Vec<(String, String)> = self.desk.lock().await.audit.iter().filter(|e| e.kind == "stop").map(|e| (e.title.clone(), e.detail.clone())).collect();
        let p = &settings.providers;
        let local_endpoints = [("Ollama", &p.ollama_url), ("LM Studio", &p.lm_studio_url), ("llama.cpp", &p.llama_url)]
            .iter()
            .filter(|(_, url)| !url.trim().is_empty())
            .map(|(name, url)| format!("{name} {}", url.trim()))
            .collect();
        let a = &settings.agents;
        let active = &p.active;
        let mut facts = crate::duplex::facts::SystemFacts {
            tools: crate::tools::definitions().into_iter().map(|d| d.name).collect(),
            skills_total,
            skills_active,
            memory_entries,
            memory_enabled: settings.memory.enabled,
            swarm_enabled: a.swarm_enabled,
            swarm_max_concurrent: a.swarm_max_concurrent,
            swarm_worker_steps: a.swarm_worker_steps,
            swarm_stall_secs: a.swarm_stall_secs,
            max_steps: a.max_steps,
            task_brain,
            active_provider: if active.model.is_empty() { active.provider_id.clone() } else { format!("{} / {}", active.provider_id, active.model) },
            voice_model: settings.live.gemini_model.clone(),
            local_endpoints,
            ..Default::default()
        };
        facts.count_turns(&stops);
        facts
    }

    pub fn live_running(&self) -> bool {
        self.voice.live.lock().map(|slot| slot.is_some()).unwrap_or(false)
    }

    /// يبدأ Gemini Live. `emit` يستقبل أحداث الجلسة (`{"type":"live", ...}`) وأحداث المهام المفوَّضة.
    /// عقل المهام الجاهز الآن من الإعدادات الحالية، أو سبب عدم جاهزيته حرفياً.
    pub async fn ready_task_brain(&self) -> Result<crate::settings::RouteChoice, String> {
        let settings = self.settings().await;
        let Some(route) = settings.task_brain_route() else {
            return Err("No task brain is configured. Choose one in Models (press Use) or Voice → NETRON brain.".into());
        };
        if self.make_client(&route.provider_id).await.is_none() {
            return Err(format!("The chosen task brain {} is not available (not installed or not signed in).", brain_name(&route)));
        }
        // مزوّد سحابي بلا مفتاح ليس جاهزاً: كان يُعلن عقلاً لن يعمل
        if crate::providers::needs_key(&route.provider_id) && self.key_for(&route.provider_id).await.is_none() {
            return Err(format!("The chosen task brain {} has no API key stored.", brain_name(&route)));
        }
        Ok(route)
    }

    /// تعليمات Gemini Live: الهوية وقواعد التفويض والحقائق المقاسة (بلا سياق المحادثة).
    pub async fn live_persona(&self) -> String {
        let settings = self.settings().await;
        // عقل الصوت (Gemini) وعقل المهام منفصلان. هذا الاسم لبداية الجلسة فقط؛ الحقيقة اللحظية من task_status
        let brain = self.ready_task_brain().await;
        let mut context = PersonaContext::from_settings(&settings, "Google Gemini Live", &settings.live.gemini_model, brain.is_ok());
        context.task_brain = brain.as_ref().ok().map(|r| format!("NETRON's task agent ({})", brain_name(r)));
        let mut persona = build(&context);
        // حقائق مقاسة عن NETRON حتى لا يرتجل الصوت عن معماريته 
        persona.push_str("\n\n");
        persona.push_str(&crate::duplex::facts::render(&self.system_facts(&settings, context.task_brain.clone()).await));
        persona
    }

    /// منفذ مهام الصوت الحي: وكيل NETRON بعقل يُقرأ لحظة كل مهمة، في محادثة `session`.
    pub fn live_task_worker(self: &Arc<Self>, emit: Emit, session: String) -> Arc<dyn TaskWorker> {
        Arc::new(AgentWorker { runtime: self.clone(), emit, session })
    }

    pub async fn live_start(self: &Arc<Self>, emit: Emit) -> Result<(), String> {
        self.live_start_with(emit, None, None).await
    }

    /// يبدأ Gemini Live مع أمر أولي اختياري (قيل بعد كلمة التنبيه).
    /// `session` = المحادثة المفتوحة في الواجهة: ما يُسمع وما يُقال يُسجَّل فيها (وإلا محادثة جديدة)،
    /// وآخر رسائلها تُعطى لـ Gemini سياقاً — كان Live معزولاً عن المحادثات فلا يُحفظ شيء ولا يظهر في الرئيسية.
    pub async fn live_start_with(self: &Arc<Self>, emit: Emit, opening: Option<String>, session: Option<String>) -> Result<(), String> {
        let stop = Arc::new(Notify::new());
        let (vision_tx, vision_rx) = mpsc::unbounded_channel::<VisionInput>();
        let vision = LiveVision { tx: vision_tx, screen: Arc::new(std::sync::atomic::AtomicBool::new(false)) };
        // يُحرَّر تلقائياً عند أي خطأ قبل بدء الخيط
        let reservation = reserve_live(&self.voice.live, LiveHandle { stop: stop.clone(), vision: vision.clone() })?;
        let api_key = self.voice_key("gemini").await.ok_or("No Gemini voice key is stored. Paste your Google AI Studio key in Voice → Live conversation.")?;
        let settings = self.settings().await;
        let mut persona = self.live_persona().await;
        let store_transcripts = settings.privacy.store_transcripts;
        let arabic = settings.general.language == "ar";
        let session_id = {
            let mut store = self.conversations.lock().await;
            match session.as_deref().filter(|id| store.get(id).is_some()) {
                Some(id) => id.to_string(),
                None => store.create(None, "").id,
            }
        };
        let recent = self.conversations.lock().await.transcript(&session_id);
        persona.push_str(&recent_context(&recent));

        let (tx, mut rx) = mpsc::unbounded_channel::<LiveEvent>();
        let config = GeminiLiveConfig {
            api_key: api_key.trim().to_string(),
            persona,
            languages: settings.reply_languages(),
            model: settings.live.gemini_model.clone(),
            voice: settings.live.gemini_voice.clone(),
            seconds: 6.0 * 3600.0,
            events: Some(tx.clone()),
            stop: Some(stop),
            opening,
            vision: Some(vision),
            vision_rx: Some(vision_rx),
        };
        // المنفذ واحد دائماً ويقرأ العقل لحظة كل مهمة؛ بلا عقل جاهز ترفض المهمة بسببها الحرفي
        let worker = self.live_task_worker(emit.clone(), session_id.clone());

        // ناقل الأحداث إلى الواجهة + تسجيل الحوار في المحادثة
        let forward = emit.clone();
        forward(json!({ "type": "live", "kind": "session", "sessionId": session_id }));
        let recorder = self.clone();
        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                if store_transcripts {
                    let line = match &event {
                        LiveEvent::Heard { text } => Some(("user", text.clone())),
                        LiveEvent::Said { text } => Some(("assistant", text.clone())),
                        // النتيجة الحقيقية تُسجَّل في المحادثة من NETRON نفسه، فيرى المستخدم ما حدث فعلاً
                        LiveEvent::TaskResult { id, ok, text } => Some(("assistant", task_result_line(*id, *ok, text, arabic))),
                        LiveEvent::Fabricated => Some(("assistant", fabricated_line(arabic).to_string())),
                        _ => None,
                    };
                    if let Some((role, text)) = line {
                        let mut store = recorder.conversations.lock().await;
                        store.append(&session_id, role, &text);
                        store.save();
                    }
                }
                let mut value = serde_json::to_value(&event).unwrap_or(json!({}));
                value["kind"] = value["type"].clone();
                value["type"] = json!("live");
                forward(value);
            }
        });

        let runtime = self.clone();
        std::thread::Builder::new()
            .name("netron-live".into())
            .spawn(move || {
                // انهيار الجلسة لا يترك خانتها محجوزة: كان الاستماع الدائم يبقى صامتاً حتى إعادة التشغيل
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(2)
                        .enable_all()
                        .build()
                        .map_err(|err| err.to_string())
                        .and_then(|rt| rt.block_on(run_gemini(config, worker)))
                }))
                .unwrap_or_else(|_| Err("The live conversation stopped unexpectedly. Start it again.".into()));
                finish_live(&runtime.voice.live, result, &tx);
            })
            .map_err(|err| err.to_string())?;
        reservation.keep();
        Ok(())
    }

    pub fn live_stop(&self) -> bool {
        match self.voice.live.lock().ok().and_then(|slot| slot.clone()) {
            Some(handle) => {
                handle.vision.screen.store(false, std::sync::atomic::Ordering::Relaxed);
                handle.stop.notify_one();
                true
            }
            None => false,
        }
    }

    /// يرسل صورة رفعها المستخدم إلى الجلسة الحية (يراها Gemini) ويحفظها للمهام المفوَّضة.
    pub fn live_share_image(&self, image: ImagePart, caption: &str) -> Result<(), String> {
        let image = crate::providers::checked_images(vec![image])?.remove(0);
        let handle = self.voice.live.lock().ok().and_then(|slot| slot.clone()).ok_or("No live conversation is running.")?;
        let caption = caption.trim();
        let note = if caption.is_empty() {
            "[System] The user just shared an image with you (the frame you just received). Look at it and respond naturally; if a task needs it, delegate_task can see it too.".to_string()
        } else {
            format!("[System] The user just shared an image (the frame you just received) and said: {caption}")
        };
        if let Ok(mut slot) = self.voice.live_image.lock() {
            *slot = Some((std::time::Instant::now(), image.clone()));
        }
        handle.vision.tx.send(VisionInput { image: Some(image), note: Some(note) }).map_err(|_| "The live conversation has ended.".to_string())
    }

    /// يشغّل/يوقف بث الشاشة لـ Gemini Live (إطار كل ثانية). يعيد الحالة الجديدة.
    pub fn live_screen(&self, on: bool) -> Result<bool, String> {
        let handle = self.voice.live.lock().ok().and_then(|slot| slot.clone()).ok_or("No live conversation is running.")?;
        handle.vision.screen.store(on, std::sync::atomic::Ordering::Relaxed);
        Ok(on)
    }

    pub fn live_screen_on(&self) -> bool {
        self.voice.live.lock().ok().and_then(|slot| slot.clone()).map(|h| h.vision.screen.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(false)
    }

    /// آخر صورة مشاركة في الجلسة الحية إن كانت حديثة (للمهام المفوَّضة).
    pub(crate) async fn recent_live_images(&self) -> Vec<ImagePart> {
        let slot = self.voice.live_image.lock().ok().and_then(|slot| slot.clone());
        match slot {
            Some((at, image)) if at.elapsed() < LIVE_IMAGE_TTL => vec![image],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::runtime::Runtime;

    fn handle() -> super::LiveHandle {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        super::LiveHandle { stop: std::sync::Arc::new(tokio::sync::Notify::new()), vision: crate::duplex::live::LiveVision { tx, screen: Default::default() } }
    }

    /// الحجز ذري: بدآن متزامنان لا ينجحان معاً، والفشل قبل بدء الخيط يحرّر الخانة.
    #[test]
    fn live_slot_is_reserved_atomically_and_freed_on_failure() {
        let slot = std::sync::Mutex::new(None);
        let first = super::reserve_live(&slot, handle()).expect("first start");
        assert!(super::reserve_live(&slot, handle()).is_err(), "second start must fail while the first holds the slot");
        drop(first); // فشل (مفتاح مفقود، تعذّر إنشاء الخيط) = الحارس يسقط بلا keep
        assert!(slot.lock().unwrap().is_none(), "a failed start must not leave live_running() true");
        let kept = super::reserve_live(&slot, handle()).expect("retry after failure");
        kept.keep();
        assert!(slot.lock().unwrap().is_some(), "a started session keeps its slot");
    }

    /// الخانة فارغة لحظة وصول «انتهت»، والخطأ يسبقها.
    #[test]
    fn the_slot_is_free_before_ended_is_announced() {
        use crate::duplex::live::LiveEvent;
        let slot = std::sync::Mutex::new(Some(handle()));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        super::finish_live(&slot, Err("lost".into()), &tx);
        assert!(super::reserve_live(&slot, handle()).is_ok());
        assert_eq!(rx.try_recv().unwrap(), LiveEvent::Error { message: "lost".into() });
        assert_eq!(rx.try_recv().unwrap(), LiveEvent::Ended);
    }

    #[test]
    fn task_lines_follow_the_interface_language() {
        assert_eq!(super::task_result_line(3, true, "x", false), "✔ NETRON · task #3 finished: x");
        assert!(super::task_result_line(3, false, "x", true).contains("فشلت"));
        assert!(super::fabricated_line(false).is_ascii() || super::fabricated_line(false).contains("corrected"));
    }

    #[test]
    fn a_task_stopped_at_the_step_limit_is_not_reported_as_finished() {
        let err = super::judge_task("Opened the app; folder not selected.

[Stopped after 8 steps before finishing.]".into(), None).unwrap_err();
        assert!(err.starts_with("NOT finished"), "{err}");
        assert_eq!(super::judge_task("done".into(), None).unwrap(), "done");
        assert!(super::judge_task("  ".into(), None).is_err());
    }

    /// رسالة حد الاستخدام من المزوّد تعود نصاً عادياً: لا تُسجَّل المهمة «نجحت».
    #[test]
    fn a_provider_error_is_a_failure_unless_the_brain_finished() {
        let err = super::judge_task("cli-codex: You've hit your usage limit.".into(), Some("cli-codex: You've hit your usage limit.".into())).unwrap_err();
        assert!(err.contains("provider failed") && err.contains("usage limit"), "{err}");
        // خطأ عابر ثم اكتمال مُعلن: نجاح
        assert!(super::judge_task("Saved.\nSTATUS: DONE".into(), Some("429 retry".into())).is_ok());
    }

    /// خطوة أداة تصبح سطر تقدّم للصوت؛ النص والأحداث الأخرى لا.
    #[test]
    fn tool_starts_become_progress_notes() {
        assert_eq!(
            super::progress_note(&serde_json::json!({"type": "tool-start", "name": "shell", "detail": "npm run lint"})).as_deref(),
            Some("using shell: npm run lint")
        );
        assert_eq!(super::progress_note(&serde_json::json!({"type": "tool-start", "name": "browse"})).as_deref(), Some("using browse"));
        let wait = super::progress_note(&serde_json::json!({"type": "approval", "id": "apr_1", "tool": "computer", "summary": "Open Outlook"})).unwrap();
        assert!(wait.starts_with(crate::duplex::live_guard::APPROVAL_WAIT) && wait.contains("Open Outlook"));
        assert_eq!(super::progress_note(&serde_json::json!({"type": "text", "text": "hi"})), None);
    }

    /// وكيل يختم بـ STATUS: BLOCKED لم ينجز: كان Gemini يتلقاها «finished» فيعلن نجاحاً كاذباً.
    #[test]
    fn a_blocked_status_is_a_failure_and_the_status_line_is_not_spoken() {
        let err = super::judge_task("I could not open the folder.\nSTATUS: BLOCKED".into(), None).unwrap_err();
        assert!(err.contains("could not open the folder") && !err.contains("STATUS"), "{err}");
        assert_eq!(super::judge_task("Saved report.md\nSTATUS: DONE".into(), None).unwrap(), "Saved report.md");
    }

    /// Gemini Live صوت الرد المختار: لا ينطق Edge ولا غيره أبداً (كان Edge يتكلم فوق Gemini).
    #[tokio::test]
    async fn no_other_engine_speaks_when_gemini_live_is_the_voice() {
        let home = std::env::temp_dir().join(format!("netron-one-voice-{}", uuid::Uuid::new_v4()));
        let runtime = Runtime::open(home.clone());
        let mut settings = serde_json::to_value(runtime.settings().await).unwrap();
        settings["voice"]["ttsEngine"] = serde_json::json!("gemini-live");
        runtime.save_settings(settings).await.unwrap();
        assert_eq!(runtime.speak_with("مرحبا", None).await.unwrap_err(), "live-voice-selected");
        let _ = std::fs::remove_dir_all(home);
    }
}
