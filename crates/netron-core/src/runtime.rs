/**
 * جذر التشغيل الذي تستخدمه النافذة وسطر الأوامر معاً.
 * المحادثات والمشاريع ودورة الوكيل في `runtime/conversation_api.rs`.
 */
mod conversation_api;
pub(crate) mod jobs;
mod email_api;
mod mcp_api;
pub mod hands_free;
mod hearing_api;
mod live_api;
mod turns;
use crate::conversations::ConversationStore;
use crate::desk::Desk;
use crate::listen;
use crate::memory::MemoryStore;
use crate::permissions::Risk;
use crate::providers::{account_status, base_url, detect_local, key_account, list_models, suggested_models, Anthropic, Llm, OpenAiCompatible, Reflex};
use crate::secrets::SecretStore;
use crate::settings::{checked_merge, NetronSettings};
use crate::skills::SkillRegistry;
use crate::speech::{self, looks_like_audio, sample_phrase};
use crate::system::{fetch_weather, sample_system, SystemSample, WeatherReport};
use crate::tasks::TaskStore;
use crate::tools::{definitions, Approval, Approver};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use sysinfo::System;
use tokio::sync::{oneshot, Mutex};

pub struct Runtime {
    /// منظومة الصوت: النطق والجلسة الحية والخادم المقيم والاستماع الدائم.
    voice: VoiceState,
    /// حالة محيطة للعرض: النظام والطقس والإشعارات والوسائط وفحص أدوات سطر الأوامر.
    ambient: Ambient,
    pub home: PathBuf,
    settings: Mutex<NetronSettings>,
    secrets: Mutex<SecretStore>,
    memory: Arc<Mutex<MemoryStore>>,
    tasks: Arc<Mutex<TaskStore>>,
    /// المهارات والمهارة المفعّلة لكل المحادثات؛ ما يفعّله الوكيل يخص محادثته وحدها.
    skills: Arc<Mutex<SkillRegistry>>,
    pending: Pending,
    conversations: Arc<Mutex<ConversationStore>>,
    desk: Arc<Mutex<Desk>>,
    /// المهام قيد التنفيذ الآن (لا تُشغَّل مهمة مرتين).
    running: jobs::RunningSet,
    /// كل ما يجري الآن ويمكن إيقافه.
    turns: turns::Turns,
    /// خوادم MCP المربوطة (الإضافات).
    pub(crate) mcp: Arc<crate::mcp::Hub>,
}

/// حقول منظومة الصوت (كانت مبعثرة في Runtime).
struct VoiceState {
    /// اتصال Edge الدائم للنطق (المصافحة مرة واحدة لا مع كل جملة).
    edge: crate::duplex::tts::EdgeSynth,
    /// آخر صورة شاركها المستخدم في الجلسة الحية: تراها المهام المفوَّضة أيضاً.
    live_image: std::sync::Mutex<Option<(std::time::Instant, crate::providers::ImagePart)>>,
    /// إشارة إيقاف المحادثة الحية الجارية (None = لا جلسة).
    live: std::sync::Mutex<Option<live_api::LiveHandle>>,
    /// خادم الهمس المقيم للاستماع الدائم (يُشغَّل عند أول حاجة).
    ear: Mutex<Option<Arc<crate::duplex::stt::WhisperServer>>>,
    /// الاستماع الحي الدائم.
    hands: Arc<hands_free::HandsFree>,
}

/// حالة محيطة لا تخص المحادثة (كانت مبعثرة في Runtime).
struct Ambient {
    system: Mutex<System>,
    weather: Arc<Mutex<WeatherCache>>,
    /// صندوق وارد تكتب فيه الأدوات، يُنقل إلى `posted` بمعرّف فريد لكل إشعار.
    notices: Arc<Mutex<Vec<(String, String)>>>,
    posted: std::sync::Mutex<Vec<Notice>>,
    youtube: Arc<Mutex<Option<String>>>,
    /// نتيجة فحص أدوات سطر الأوامر (مكلف: ~8 عمليات) مع وقتها.
    clis: Arc<CliCache>,
}

#[derive(Default)]
struct WeatherCache {
    report: Option<WeatherReport>,
    place: String,
    /// لا جلب قبل هذا الوقت (None = الآن).
    next: Option<std::time::Instant>,
    busy: bool,
}

/// يُجدَّد الطقس كل نصف ساعة، ويُعاد بعد دقيقتين إن فشل.
const WEATHER_EVERY: std::time::Duration = std::time::Duration::from_secs(30 * 60);
const WEATHER_RETRY: std::time::Duration = std::time::Duration::from_secs(120);

#[derive(Debug, Clone, serde::Serialize)]
struct Notice {
    id: String,
    title: String,
    body: String,
    at: String,
}

/// أحدث الإشعارات المحفوظة.
const MAX_NOTICES: usize = 50;

/// طلب موافقة ينتظر المستخدم: أين يُرسل القرار، والحدث كما عُرض (تستعيده الواجهة بعد إعادة التحميل).
struct Waiting {
    answer: oneshot::Sender<bool>,
    event: Value,
}

type Pending = Arc<std::sync::Mutex<HashMap<String, Waiting>>>;

fn waiting(pending: &Pending) -> std::sync::MutexGuard<'_, HashMap<String, Waiting>> {
    pending.lock().unwrap_or_else(|p| p.into_inner())
}

/// يزيل الطلب من الانتظار كيفما انتهى السؤال؛ دورة أُلغيت أثناءه تُغلق بطاقتها في الواجهة.
struct Card<'a> {
    gate: &'a Gate,
    id: String,
    tool: String,
    answered: bool,
}

impl Drop for Card<'_> {
    fn drop(&mut self) {
        waiting(&self.gate.pending).remove(&self.id);
        if !self.answered {
            (self.gate.emit)(json!({ "type": "approval_expired", "id": self.id, "sessionId": self.gate.session, "tool": self.tool }));
        }
    }
}

struct Gate {
    pending: Pending,
    emit: Arc<dyn Fn(Value) + Send + Sync>,
    mode: String,
    /// المحادثة/المهمة صاحبة الطلب: تُعرض على البطاقة فلا تُخلط موافقات المهام المتوازية.
    session: String,
    /// مهلة الإجابة (الوضع الصوتي يحتاج وقتاً: المستخدم قد لا ينظر للشاشة).
    timeout: std::time::Duration,
}

/// مهلة بطاقة الموافقة الافتراضية.
pub(crate) const APPROVAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

impl Gate {
    fn new(pending: Pending, emit: Arc<dyn Fn(Value) + Send + Sync>, mode: &str, session: &str) -> Self {
        Self { pending, emit, mode: mode.to_string(), session: session.to_string(), timeout: APPROVAL_TIMEOUT }
    }
}

#[async_trait]
impl Approver for Gate {
    async fn ask(&self, tool: &str, risk: Risk, summary: &str) -> bool {
        self.decide(tool, risk, summary).await == Approval::Approved
    }

    async fn decide(&self, tool: &str, risk: Risk, summary: &str) -> Approval {
        if self.mode == "relaxed" && matches!(risk, Risk::Safe | Risk::Moderate) {
            return Approval::Approved;
        }
        if self.mode == "strict" && (matches!(risk, Risk::Dangerous | Risk::Catastrophic) || tool.starts_with("shell") || tool == "computer") {
            (self.emit)(json!({ "type": "approval", "id": "blocked", "sessionId": self.session, "tool": tool, "risk": "denied", "summary": "Strict privacy blocked this.", "detail": summary }));
            return Approval::Denied;
        }
        let risk_name = match risk { Risk::Safe => "safe", Risk::Moderate => "moderate", Risk::Dangerous => "dangerous", Risk::Catastrophic => "catastrophic" };
        let id = format!("apr_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();
        let event = json!({ "type": "approval", "id": id, "sessionId": self.session, "tool": tool, "risk": risk_name, "summary": short_summary(summary), "detail": summary, "timeoutSecs": self.timeout.as_secs() });
        waiting(&self.pending).insert(id.clone(), Waiting { answer: tx, event: event.clone() });
        let mut card = Card { gate: self, id, tool: tool.to_string(), answered: false };
        (self.emit)(event);
        match tokio::time::timeout(self.timeout, rx).await {
            Ok(answer) => {
                card.answered = true;
                if answer.unwrap_or(false) { Approval::Approved } else { Approval::Denied }
            }
            // البطاقة تُغلق في الواجهة (عند إسقاط card) ويُعرف السبب
            Err(_) => Approval::TimedOut,
        }
    }
}

/// سطر البطاقة القصير؛ ما قُص يُذكر عدده صراحة، والنص الكامل في `detail`.
fn short_summary(text: &str) -> String {
    const MAX: usize = 240;
    let total = text.chars().count();
    if total <= MAX { text.to_string() } else { format!("{}… ({} more characters)", text.chars().take(MAX).collect::<String>(), total - MAX) }
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    type Seen = Arc<std::sync::Mutex<Vec<Value>>>;

    fn gate(timeout_ms: u64) -> (Gate, Pending, Seen) {
        let pending = Pending::default();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        let emit: Arc<dyn Fn(Value) + Send + Sync> = Arc::new(move |v| sink.lock().unwrap().push(v));
        let mut g = Gate::new(pending.clone(), emit, "normal", "ses_a");
        g.timeout = std::time::Duration::from_millis(timeout_ms);
        (g, pending, seen)
    }

    /// انتهاء المهلة ليس رفضاً.
    #[tokio::test]
    async fn unanswered_card_times_out_and_is_not_a_denial() {
        let (g, pending, seen) = gate(30);
        assert_eq!(g.decide("computer", Risk::Moderate, "click").await, Approval::TimedOut);
        assert!(waiting(&pending).is_empty());
        let events = seen.lock().unwrap();
        assert_eq!(events[0]["sessionId"], "ses_a", "البطاقة تحمل المهمة صاحبة الطلب");
        assert_eq!(events[1]["type"], "approval_expired");
    }

    #[tokio::test]
    async fn approve_and_deny_are_distinct() {
        for (answer, want) in [(true, Approval::Approved), (false, Approval::Denied)] {
            let (g, pending, _) = gate(5_000);
            let p = pending.clone();
            tokio::spawn(async move {
                loop {
                    let first = { let mut map = waiting(&p); let id = map.keys().next().cloned(); id.and_then(|id| map.remove(&id)) };
                    if let Some(card) = first {
                        let _ = card.answer.send(answer);
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            });
            assert_eq!(g.decide("computer", Risk::Moderate, "x").await, want);
        }
    }

    /// دورة أُلغيت وبطاقتها معروضة: لا يبقى طلب معلّق، والبطاقة تُغلق.
    #[tokio::test]
    async fn a_cancelled_question_leaves_no_pending_card() {
        let (g, pending, seen) = gate(60_000);
        let long = "x".repeat(1_000);
        let _ = tokio::time::timeout(std::time::Duration::from_millis(30), g.decide("computer", Risk::Moderate, &long)).await;
        assert!(waiting(&pending).is_empty());
        let events = seen.lock().unwrap();
        assert_eq!(events[0]["detail"].as_str().unwrap().len(), 1_000, "the full text is in detail");
        assert!(events[0]["summary"].as_str().unwrap().ends_with("(760 more characters)"));
        assert_eq!(events[1]["type"], "approval_expired");
    }

    #[tokio::test]
    async fn strict_mode_blocks_and_relaxed_mode_still_asks_for_dangerous_actions() {
        let (mut g, pending, _) = gate(20);
        g.mode = "strict".into();
        for (tool, risk) in [("shell", Risk::Safe), ("shell-secrets", Risk::Moderate), ("computer", Risk::Moderate), ("write_file", Risk::Dangerous)] {
            assert_eq!(g.decide(tool, risk, "x").await, Approval::Denied, "{tool}");
        }
        g.mode = "relaxed".into();
        assert_eq!(g.decide("write_file", Risk::Moderate, "x").await, Approval::Approved);
        assert_eq!(g.decide("write_file", Risk::Dangerous, "x").await, Approval::TimedOut);
        assert_eq!(g.decide("write_file", Risk::Catastrophic, "x").await, Approval::TimedOut);
        assert!(waiting(&pending).is_empty());
    }

    #[test]
    fn timeout_message_is_not_a_denial() {
        let text = crate::tools::approval_timed_out("computer");
        assert!(text.starts_with("Approval timed out") && !text.starts_with("User denied"));
    }
}

impl Runtime {
    pub fn open(home: PathBuf) -> Arc<Self> {
        let _ = std::fs::create_dir_all(&home);
        let settings = NetronSettings::load(&home.join("settings.json"));
        let mut skills = SkillRegistry::default();
        let bundled = std::env::var("NETRON_SKILLS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("skills"));
        skills.load_dirs(&[bundled, home.join("skills")]);
        // المهارة التي فعّلها المستخدم تبقى بعد إعادة التشغيل
        if let Ok(name) = std::fs::read_to_string(home.join(ACTIVE_SKILL_FILE)) {
            skills.activate(name.trim());
        }
        Arc::new(Self {
            secrets: Mutex::new(SecretStore::open(&home)),
            memory: Arc::new(Mutex::new(MemoryStore::open(&home.join("memory.json")))),
            tasks: Arc::new(Mutex::new(TaskStore::open(&home.join("tasks.json")))),
            skills: Arc::new(Mutex::new(skills)),
            pending: Pending::default(),
            conversations: Arc::new(Mutex::new(ConversationStore::open(&home.join("sessions.json")))),
            desk: Arc::new(Mutex::new(Desk::open(&home))),
            running: Default::default(),
            turns: Default::default(),
            mcp: crate::mcp::Hub::open(&home),
            voice: VoiceState {
                edge: crate::duplex::tts::EdgeSynth::default(),
                live_image: std::sync::Mutex::new(None),
                live: std::sync::Mutex::new(None),
                ear: Mutex::new(None),
                hands: Arc::new(hands_free::HandsFree::default()),
            },
            ambient: Ambient {
                system: Mutex::new(System::new()),
                weather: Default::default(),
                notices: Arc::new(Mutex::new(Vec::new())),
                posted: Default::default(),
                youtube: Arc::new(Mutex::new(None)),
                clis: Default::default(),
            },
            home,
            settings: Mutex::new(settings),
        })
    }

    pub async fn settings(&self) -> NetronSettings {
        self.settings.lock().await.clone()
    }

    /// يحفظ الإعدادات كلها أو يرفضها: قيمة غير صالحة أو قرص لا يُكتب خطأ صريح، والإعدادات الحالية تبقى.
    pub async fn save_settings(&self, value: Value) -> Result<NetronSettings, String> {
        let merged = checked_merge(&value)?;
        let mut current = self.settings.lock().await;
        merged.save(&self.home.join("settings.json")).map_err(|err| format!("Settings could not be saved: {err}"))?;
        *current = merged.clone();
        drop(current);
        self.refresh_weather(&merged.general.weather_place).await;
        Ok(merged)
    }

    /// لقطة كاملة للواجهة. لا تنتظر الشبكة ولا فحص البرامج: الطقس وأدوات سطر الأوامر تظهر حين تجهز.
    pub async fn bootstrap(&self) -> Value {
        let settings = self.settings().await;
        self.refresh_weather(&settings.general.weather_place).await;
        let tasks = self.tasks.lock().await.list();
        let memories = self.memory.lock().await.all();
        let registry = self.skills.lock().await;
        let skills = registry.list().iter().map(|skill| json!({"name": skill.name, "description": skill.description, "active": registry.is_active(&skill.name)})).collect::<Vec<_>>();
        let skill_errors = registry.rejected.iter().map(|(path, why)| json!({"path": path, "reason": why})).collect::<Vec<_>>();
        drop(registry);
        let notices = self.collect_notices().await;
        let keys = self.secrets.lock().await.available();
        let (routines, folders, audit) = {
            let desk = self.desk.lock().await;
            (desk.routines.clone(), desk.workspaces.clone(), desk.audit.clone())
        };
        // git والميكروفونات وفحص الملفات عمليات حاجبة: خيوط منفصلة وخارج أقفال البيانات
        let home = self.home.clone();
        let workspaces = tokio::task::spawn_blocking(move || folders.iter().map(crate::desk::probe_workspace).collect::<Vec<_>>());
        let whisper = tokio::task::spawn_blocking(move || listen::whisper_status(&home));
        let (workspaces, whisper, microphones) = tokio::join!(workspaces, whisper, tokio::time::timeout(std::time::Duration::from_secs(2), listen::microphones()));
        let (whisper_bin, whisper_model, whisper_detail) = whisper.unwrap_or((false, false, "Whisper status is unknown.".into()));
        let sessions = self.conversations.lock().await.heads();
        let approvals = waiting(&self.pending).values().map(|w| w.event.clone()).collect::<Vec<_>>();
        let clis = self.cached_cli_probes().await;
        json!({
            "settings": settings,
            "keys": keys,
            "tasks": tasks,
            "memories": memories,
            "skills": skills,
            "skillErrors": skill_errors,
            "notices": notices,
            "runs": audit.iter().filter(|event| event.kind == "tool").take(12).cloned().collect::<Vec<_>>(),
            "approvals": approvals,
            "weather": self.weather().await,
            "sample": self.sample().await,
            "playing": Value::Null,
            "youtube": *self.ambient.youtube.lock().await,
            "secretBackend": format!("{:?}", self.secrets.lock().await.backend),
            "version": env!("CARGO_PKG_VERSION"),
            "routines": routines,
            "workspaces": workspaces.unwrap_or_default(),
            "audit": audit,
            "sessions": sessions,
            "clisReady": clis.is_some(),
            "clis": clis.unwrap_or_default(),
            "tools": definitions().into_iter().map(|tool| json!({"name": tool.name, "description": tool.description})).collect::<Vec<_>>(),
            "voice": {
                "edge": "Built in. No install.",
                "whisperBin": whisper_bin,
                "whisperModel": whisper_model,
                "whisperDetail": whisper_detail,
                "microphones": microphones.unwrap_or_default(),
                "sapi": cfg!(windows),
            },
        })
    }

    /// فحص أدوات سطر الأوامر (8 عمليات) مخزَّن 10 دقائق.
    pub async fn cli_probes(&self) -> Vec<crate::desk::CliProbe> {
        probe_clis_into(&self.ambient.clis).await
    }

    /// آخر فحص إن وُجد، ويبدأ فحصاً في الخلفية إن غاب أو تقادم. None = لم يجهز بعد.
    async fn cached_cli_probes(&self) -> Option<Vec<crate::desk::CliProbe>> {
        let cached = self.ambient.clis.last();
        if cached.as_ref().is_none_or(|(at, _)| at.elapsed() >= CLI_PROBE_TTL) {
            let slot = self.ambient.clis.clone();
            tokio::spawn(async move { probe_clis_into(&slot).await });
        }
        cached.map(|(_, list)| list)
    }

    /// ينقل إشعارات الأدوات والروتينات إلى القائمة المعروضة: لكل منها معرّف فريد، والأقدم يسقط.
    async fn collect_notices(&self) -> Vec<Notice> {
        let fresh = std::mem::take(&mut *self.ambient.notices.lock().await);
        let mut posted = self.ambient.posted.lock().unwrap_or_else(|p| p.into_inner());
        for (title, body) in fresh.into_iter().rev() {
            posted.insert(0, Notice { id: format!("ntc_{}", uuid::Uuid::new_v4().simple()), title, body, at: chrono::Local::now().to_rfc3339() });
        }
        posted.truncate(MAX_NOTICES);
        posted.clone()
    }

    /// يخفي إشعاراً نهائياً. false إن لم يوجد.
    pub async fn dismiss_notice(&self, id: &str) -> bool {
        let mut posted = self.ambient.posted.lock().unwrap_or_else(|p| p.into_inner());
        let before = posted.len();
        posted.retain(|n| n.id != id);
        posted.len() != before
    }

    async fn post_notice(&self, title: String, body: String) {
        self.ambient.notices.lock().await.insert(0, (title, body));
    }

    /// حفظ فشل: يُقال للمستخدم بدل ادعاء النجاح.
    async fn saved(&self, what: &str, result: std::io::Result<()>) {
        if let Err(err) = result {
            eprintln!("{what}: save failed: {err}");
            self.post_notice(format!("{what} could not be saved"), format!("{err}. The change is lost if NETRON closes now.")).await;
        }
    }

    /// يفتح اتصال Edge مسبقاً حتى لا يدفع أول نطق ثمن المصافحة، فقط إن كان Edge هو محرك الصوت المختار.
    pub async fn warm_voice(&self) {
        if self.settings.lock().await.voice.tts_engine == "edge" {
            let _ = self.voice.edge.warm_up().await;
        }
    }

    /// أصوات حساب ElevenLabs بالمفتاح المخزن.
    pub async fn eleven_voices(&self) -> Result<Vec<speech::ElevenVoice>, String> {
        let key = self.key_for("elevenlabs").await.ok_or("Save your ElevenLabs API key first.")?;
        speech::eleven_voices(&key).await
    }

    pub async fn sample(&self) -> SystemSample {
        let mut system = self.ambient.system.lock().await;
        sample_system(&mut system)
    }

    /// يجدّد الطقس في الخلفية إن تقادم أو تغيّرت المدينة؛ لا ينتظر الشبكة أبداً.
    async fn refresh_weather(&self, place: &str) {
        let mut cache = self.ambient.weather.lock().await;
        let moved = cache.place != place;
        let due = cache.next.is_none_or(|at| std::time::Instant::now() >= at);
        if !moved && (!due || cache.busy) {
            return;
        }
        if moved {
            // طقس مدينة أخرى لا يُعرض على أنه طقس هذه
            cache.report = None;
            cache.place = place.to_string();
        }
        cache.busy = true;
        drop(cache);
        let (slot, place) = (self.ambient.weather.clone(), place.to_string());
        tokio::spawn(async move {
            let report = fetch_weather(&place).await;
            let mut cache = slot.lock().await;
            // المدينة تغيّرت أثناء الجلب: النتيجة لا تخص الحالية
            if cache.place != place {
                return;
            }
            cache.busy = false;
            cache.next = Some(std::time::Instant::now() + if report.is_some() { WEATHER_EVERY } else { WEATHER_RETRY });
            if report.is_some() {
                cache.report = report;
            }
        });
    }

    async fn weather(&self) -> Option<WeatherReport> {
        self.ambient.weather.lock().await.report.clone()
    }

    pub async fn sensor_payload(&self) -> Value {
        let place = self.settings.lock().await.general.weather_place.clone();
        self.refresh_weather(&place).await;
        json!({ "sample": self.sample().await, "weather": self.weather().await, "playing": Value::Null })
    }

    pub async fn resolve(&self, id: &str, allow: bool) -> bool {
        let card = waiting(&self.pending).remove(id);
        card.is_some_and(|card| card.answer.send(allow).is_ok())
    }

    /// يحفظ المفتاح ثم يقرؤه فوراً: لا «محفوظ» في الواجهة إلا إن كان قابلاً للقراءة فعلاً
    /// (مخزن نظام معطّل قد يقبل الحفظ ويفقد المفتاح).
    pub async fn set_key(&self, account: &str, value: &str) -> Result<(), String> {
        let value = value.trim();
        if value.is_empty() {
            return Err("The key is empty.".into());
        }
        let secrets = self.secrets.lock().await;
        secrets.set(account, value)?;
        if secrets.get(account).as_deref() != Some(value) {
            return Err(format!("The {account} key could not be stored on this computer."));
        }
        Ok(())
    }

    /// يفعّل مهارة لكل المحادثات أو يلغي المفعّلة (None)، وتبقى بعد إعادة التشغيل. يعيد قائمة المهارات بحالتها.
    pub async fn set_skill(&self, name: Option<&str>) -> Result<Value, String> {
        let mut registry = self.skills.lock().await;
        match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) if !registry.activate(name) => return Err(format!("Skill not found: {name}")),
            Some(_) => {}
            None => registry.active = None,
        }
        crate::fsx::write_atomic(&self.home.join(ACTIVE_SKILL_FILE), registry.active.as_deref().unwrap_or("").as_bytes()).map_err(|err| format!("The skill choice could not be saved: {err}"))?;
        // اختيار المستخدم يغلب ما فعّله الوكيل في محادثات سابقة
        {
            let mut store = self.conversations.lock().await;
            if store.clear_skills() {
                store.save();
            }
        }
        Ok(json!(registry.list().iter().map(|skill| json!({"name": skill.name, "description": skill.description, "active": registry.is_active(&skill.name)})).collect::<Vec<_>>()))
    }

    pub async fn delete_key(&self, account: &str) -> Result<(), String> {
        self.secrets.lock().await.delete(account)
    }

    pub async fn detect(&self) -> Vec<crate::providers::LocalHit> {
        detect_local(&self.settings().await).await
    }

    pub async fn models(&self, provider: &str) -> Vec<crate::providers::ModelInfo> {
        if crate::cli_llm::is_cli_provider(provider) {
            return crate::cli_llm::cli_models(provider);
        }
        if provider == "anthropic" {
            if let Some(key) = self.key_for(provider).await {
                let live = crate::providers::list_anthropic_models(&key).await;
                if !live.is_empty() { return live; }
            }
            return suggested_models(provider);
        }
        if provider == "gemini" {
            if let Some(key) = self.key_for(provider).await {
                let live = crate::providers::list_gemini_models(&key).await;
                if !live.is_empty() { return live; }
            }
        }
        if let Some(url) = base_url(&self.settings().await, provider) {
            let key = self.key_for(provider).await;
            let found = list_models(&url, key.as_deref()).await;
            if !found.is_empty() { return found; }
        }
        suggested_models(provider)
    }

    pub async fn account(&self, provider: &str) -> crate::providers::AccountStatus {
        let key = self.key_for(provider).await;
        account_status(provider, key.as_deref(), "Local session estimate is not a bill.").await
    }

    pub async fn key_for(&self, provider: &str) -> Option<String> {
        let account = key_account(provider)?;
        self.secrets.lock().await.get(account)
    }

    pub async fn add_task(&self, title: &str) -> crate::tasks::TaskItem {
        let mut tasks = self.tasks.lock().await;
        let item = tasks.add(title);
        let result = tasks.save();
        drop(tasks);
        self.saved("Tasks", result).await;
        item
    }

    pub async fn update_task(&self, id: &str, done: Option<bool>) -> Option<crate::tasks::TaskItem> {
        let mut tasks = self.tasks.lock().await;
        let item = tasks.update(id, done, None)?;
        let result = tasks.save();
        drop(tasks);
        self.saved("Tasks", result).await;
        Some(item)
    }

    async fn client_for(&self, settings: &NetronSettings) -> (String, String, Box<dyn Llm>) {
        let provider = settings.providers.active.provider_id.clone();
        let mut model = settings.providers.active.model.clone();
        // أدوات سطر الأوامر تعمل بنموذجها الافتراضي بلا اسم نموذج: لا تسقط المهمة صامتة إلى نموذج محلي
        if model.is_empty() && crate::cli_llm::is_cli_provider(&provider) {
            model = "default".into();
        }
        // خادم محلي مختار بلا اسم نموذج: نأخذ النموذج المحمّل فيه (llama.cpp يحمل نموذجاً واحداً)
        if model.is_empty() {
            if let Some(url) = local_url(settings, &provider) {
                if let Some(first) = crate::providers::list_models(url, None).await.into_iter().next() {
                    model = first.id;
                }
            }
        }
        // مزوّد سحابي بلا مفتاح يعيد 401 غامضاً: السبب يُقال قبل الإرسال
        let ready = !crate::providers::needs_key(&provider) || self.key_for(&provider).await.is_some_and(|k| !k.trim().is_empty());
        if ready && !provider.is_empty() && !model.is_empty() && provider != "reflex" {
            if let Some(client) = self.make_client(&provider).await {
                return (provider, model, client);
            }
        }
        // مزوّد اختاره المستخدم لكنه غير متاح: خطأ صريح بدل رد آلي يتظاهر بالإجابة
        if !provider.is_empty() && provider != "reflex" {
            let reason = match local_url(settings, &provider) {
                Some(url) => format!("The selected model server '{provider}' at {url} is not reachable or has no model loaded. Start it, or pick another model."),
                None => format!("The selected provider '{provider}' is not available (missing key or model). Pick another model in Settings → Models."),
            };
            return (provider, model, Box::new(Unavailable(reason)));
        }
        let locals = detect_local(settings).await;
        if let Some(hit) = locals.first() {
            if let Some(found) = hit.models.first() {
                if let Some(client) = self.make_client(&hit.id).await {
                    return (hit.id.clone(), found.id.clone(), client);
                }
            }
        }
        ("reflex".into(), "reflex".into(), Box::new(Reflex))
    }

    /// فحص اتصال مزوّد ونموذج دون حفظ أي شيء: كلمة واحدة، ثم (اختيارياً) استدعاء أداة echo.
    /// يعيد (نص الرد، هل عاد استدعاء الأداة، المدة بالمللي ثانية) أو سبب الفشل الصريح.
    pub async fn probe(&self, provider: &str, model: &str, with_tool: bool) -> Result<(String, Option<bool>, u128), String> {
        let client = self.make_client(provider).await.ok_or_else(|| format!("{provider} is not configured (no key, no URL, or the CLI is not installed)."))?;
        let started = std::time::Instant::now();
        let msg = |role: &str, content: &str| crate::providers::ChatMessage { images: Vec::new(), role: role.into(), content: content.into(), tool_calls: Vec::new(), tool_call_id: None };
        let reply = client.complete(crate::providers::ChatRequest { model: model.into(), messages: vec![msg("user", "Reply with exactly one word: OK")], tools: Vec::new(), temperature: 0.0 }).await?;
        if !with_tool {
            return Ok((reply.text, None, started.elapsed().as_millis()));
        }
        let tooled = client.complete(crate::providers::ChatRequest {
            model: model.into(),
            messages: vec![msg("user", "Call the echo tool with text \"hi\". Do not answer in text.")],
            // تعريف أداة فحص فقط: يُرسل ليُعرف هل يستدعي النموذج الأدوات، ولا يُنفَّذ أبداً
            tools: vec![crate::providers::ToolDef { name: "echo".into(), description: "Echo".into(), parameters: serde_json::json!({"type":"object","properties":{"text":{"type":"string"}}}) }],
            temperature: 0.0,
        }).await?;
        let called = tooled.tool_calls.iter().any(|c| c.name == "echo");
        Ok((reply.text, Some(called), started.elapsed().as_millis()))
    }

    pub(crate) async fn make_client(&self, provider: &str) -> Option<Box<dyn Llm>> {
        // اشتراكات سطر الأوامر: تعمل إن كانت الأداة مثبتة ومسجّل الدخول فيها
        if crate::cli_llm::is_cli_provider(provider) {
            return crate::cli_llm::CliLlm::new(provider).map(|llm| Box::new(llm) as Box<dyn Llm>);
        }
        if provider == "anthropic" {
            let key = self.key_for("anthropic").await?;
            return Some(Box::new(Anthropic { api_key: key }));
        }
        let settings = self.settings().await;
        let base = base_url(&settings, provider)?;
        let key = self.key_for(provider).await;
        let mut extra = Vec::new();
        if provider == "openrouter" {
            extra.push(("HTTP-Referer".into(), "app://netron".into()));
            extra.push(("X-Title".into(), "NETRON".into()));
        }
        Some(Box::new(OpenAiCompatible { base, api_key: key, extra_headers: extra }))
    }

/// معاينة صوت محدد قبل اختياره. engine = edge أو openai.
    pub async fn preview_voice(&self, engine: &str, voice: &str, text: &str) -> Result<(String, Vec<u8>), String> {
        let settings = self.settings().await;
        if engine == "openai" {
            let key = self.voice_key("openai").await.ok_or("OpenAI voices need an OpenAI voice key (Voice → keys) or an OpenAI model key.")?;
            let spoken = crate::utter::speakable(text);
            let bytes = speech::synthesize_openai(&key, &spoken, voice, &settings.voice.voice_style).await?;
            return Ok(("audio/mpeg".into(), bytes));
        }
        if engine == "elevenlabs" {
            let key = self.key_for("elevenlabs").await.ok_or("ElevenLabs voices need a stored ElevenLabs key.")?;
            let spoken = crate::utter::speakable(text);
            let bytes = speech::synthesize_eleven(&key, &spoken, voice, &settings.voice.eleven_model).await?;
            return Ok(("audio/mpeg".into(), bytes));
        }
        // معاينة Edge بعبارة بلغة الصوت نفسه: صوت ياباني يقرأ جملة يابانية لا عربية
        let locale = voice.get(..5).unwrap_or("en-US");
        let phrase = if text.trim().is_empty() || crate::utter::detect_language(text, locale).get(..2) != locale.get(..2) {
            sample_phrase(locale).to_string()
        } else {
            text.to_string()
        };
        let bytes = self.edge_long(&phrase, voice, settings.voice.rate, settings.voice.pitch).await?;
        Ok(("audio/mpeg".into(), bytes))
    }

    /// نطق نص طويل عبر الاتصال الدائم؛ عند انقطاعه نعود لاتصال جديد مرة واحدة.
    async fn edge_long(&self, text: &str, voice: &str, rate: f64, pitch: f64) -> Result<Vec<u8>, String> {
        let mut audio = Vec::new();
        for part in crate::utter::chunks(text, crate::utter::CHUNK_CHARS) {
            let bytes = match self.voice.edge.mp3(&part, voice, rate, pitch).await {
                Ok(bytes) if looks_like_audio(&bytes) => bytes,
                _ => speech::synthesize_edge(&part, voice, rate, pitch).await?,
            };
            audio.extend(bytes);
        }
        Ok(audio)
    }

    /// زر «تجربة الصوت»: عبارة بلغة الصوت المختارة وبالمحرك والصوت المختارين.
    pub async fn voice_test(&self) -> Result<(String, Vec<u8>), String> {
        let settings = self.settings().await;
        self.speak_with(sample_phrase(&settings.voice.language), Some(&settings.voice.language)).await
    }

    /// مفتاح خدمة صوتية: مفتاح الصوت المنفصل («gemini-voice»، «openai-voice») ثم مفتاح النماذج.
    /// الصوت والمهام عقلان منفصلان، ولكل منهما مفتاحه إن أراد المستخدم.
    /// مفتاح الصوت: المحفوظ في صفحة الصوت («gemini-voice») أولاً، ثم مفتاح المزوّد العام.
    /// يُقرأ الحساب مباشرة: key_for يحوّل أسماء المزوّدين فقط فكان يعيد None لـ «gemini-voice» دائماً.
    pub async fn voice_key(&self, service: &str) -> Option<String> {
        let saved = self.secrets.lock().await.get(&crate::settings::voice_account(service));
        match saved {
            Some(key) if !key.trim().is_empty() => Some(key),
            _ => self.key_for(service).await,
        }
    }

    pub async fn speak_with(&self, text: &str, language: Option<&str>) -> Result<(String, Vec<u8>), String> {
        // أثناء Gemini Live لا يتكلم إلا Gemini (كان Edge ينطق رداً متأخراً فوق صوته)
        if self.live_running() {
            return Err("live-voice-active".into());
        }
        let settings = self.settings().await;
        // المستخدم اختار Gemini Live صوتاً للرد: لا ينطق أي محرك آخر أبداً
        if settings.voice.tts_engine == "gemini-live" {
            return Err("live-voice-selected".into());
        }
        // ما يُنطق فعلاً: بلا ماركداون أو روابط، وبصوت لغة الرد نفسها
        let spoken = crate::utter::speakable(text);
        if spoken.is_empty() {
            return Err("Nothing to speak.".into());
        }
        let language = crate::utter::detect_language(&spoken, language.unwrap_or(settings.voice.language.as_str()));
        let text = spoken.as_str();
        let voice = speech::voice_for(&language, &settings.voice.gender, &settings.voice.edge_voice);
        let engine = settings.voice.tts_engine.as_str();
        if engine == "openai" {
            if let Some(key) = self.voice_key("openai").await {
                if let Ok(bytes) = speech::synthesize_openai(&key, text, &settings.voice.openai_voice, &settings.voice.voice_style).await {
                    return Ok(("audio/mpeg".into(), bytes));
                }
            }
        }
        if engine == "elevenlabs" {
            let key = self.key_for("elevenlabs").await.ok_or("ElevenLabs is selected but no ElevenLabs API key is stored. Add it in Voice → ElevenLabs.")?;
            if settings.voice.eleven_voice_id.trim().is_empty() {
                return Err("ElevenLabs is selected but no voice is chosen. Load your voices in Voice → ElevenLabs.".into());
            }
            // خطأ ElevenLabs يُعرض كما هو بدل السقوط الصامت لصوت آخر
            let bytes = speech::synthesize_eleven(&key, text, &settings.voice.eleven_voice_id, &settings.voice.eleven_model).await?;
            return Ok(("audio/mpeg".into(), bytes));
        }
        if engine == "piper" {
            if let Some(bytes) = piper(text, &settings.voice.piper_command).await {
                return Ok(("audio/wav".into(), bytes));
            }
        }
        if engine != "system" {
            match self.edge_long(text, &voice, settings.voice.rate, settings.voice.pitch).await {
                Ok(bytes) if looks_like_audio(&bytes) => return Ok(("audio/mpeg".into(), bytes)),
                Ok(_) => {}
                Err(err) => {
                    // صوت ويندوز القديم آلي ولا يقرأ العربية؛ لا نسقط إليه لنص عربي
                    if language.starts_with("ar") {
                        return Err(err);
                    }
                }
            }
        }
        if language.starts_with("ar") {
            return Err("Arabic speech needs the Edge neural voice (internet) or a key for OpenAI/ElevenLabs.".into());
        }
        if let Ok(bytes) = speech::synthesize_sapi(text).await {
            return Ok(("audio/wav".into(), bytes));
        }
        if engine == "system" {
            return Err("system".into());
        }
        Err("Speech failed. The built-in Edge voice could not connect, and Windows speech is not available.".into())
    }

    pub async fn speak(&self, text: &str) -> Result<(String, Vec<u8>), String> {
        self.speak_with(text, None).await
    }

    pub(crate) async fn transcribe_path(&self, wav: &std::path::Path, settings: &NetronSettings) -> Result<String, String> {
        let engine = settings.voice.stt_engine.as_str();
        if engine == "openai" {
            if let Some(key) = self.voice_key("openai").await {
                return listen::transcribe_openai(&key, wav, &settings.voice.language).await;
            }
            return Err("OpenAI speech recognition needs a stored OpenAI key.".into());
        }
        if engine == "deepgram" {
            if let Some(key) = self.key_for("deepgram").await {
                return listen::transcribe_deepgram(&key, wav, &settings.voice.language).await;
            }
            return Err("Deepgram needs a stored key.".into());
        }
        // إن لم يكتمل التنزيل بعد يُستكمل هنا بدل إرجاع خطأ للمستخدم
        if !listen::whisper_status(&self.home).1 || !listen::whisper_status(&self.home).0 {
            listen::ensure_whisper(&self.home).await?;
        }
        // لغة الكلام: العربية إن كانت لغة الواجهة عربية، وإلا لغة الصوت المختارة.
        // إن جاء النص فارغاً تُعاد المحاولة باللغة الأخرى (مستخدم ثنائي اللغة).
        let (primary, secondary) = spoken_languages(settings);
        let text = listen::transcribe_file(&self.home, wav, &primary).await?;
        if !text.trim().is_empty() || secondary == primary {
            return Ok(text);
        }
        listen::transcribe_file(&self.home, wav, &secondary).await
    }

    pub async fn ensure_whisper(&self) -> Result<Value, String> {
        listen::ensure_whisper(&self.home).await?;
        let (bin, model, detail) = listen::whisper_status(&self.home);
        Ok(json!({ "bin": bin, "model": model, "detail": detail }))
    }

    pub async fn move_task(&self, id: &str, status: &str) -> Option<crate::tasks::TaskItem> {
        let mut tasks = self.tasks.lock().await;
        let item = tasks.move_to(id, status)?;
        let result = tasks.save();
        drop(tasks);
        self.saved("Tasks", result).await;
        Some(item)
    }

    pub async fn routines(&self) -> Value {
        let desk = self.desk.lock().await;
        json!(desk.routines)
    }

    pub async fn add_routine(&self, title: &str, when: &str, category: &str) -> Result<Value, String> {
        let mut desk = self.desk.lock().await;
        let item = desk.add_routine(title, when, category)?;
        desk.save().map_err(|err| format!("The routine could not be saved: {err}"))?;
        Ok(json!(item))
    }

    pub async fn set_routine(&self, id: &str, enabled: bool) -> Value {
        let mut desk = self.desk.lock().await;
        let item = desk.set_routine(id, Some(enabled));
        let result = desk.save();
        drop(desk);
        self.saved("Routines", result).await;
        json!(item)
    }

    pub async fn remove_routine(&self, id: &str) -> bool {
        let mut desk = self.desk.lock().await;
        let removed = desk.remove_routine(id);
        let result = desk.save();
        drop(desk);
        self.saved("Routines", result).await;
        removed
    }

    pub async fn add_workspace(&self, name: &str, path: &str) -> Value {
        // ملف أُفلت بدل مجلد: نرفق المجلد الذي يحويه
        let raw = std::path::PathBuf::from(path.trim());
        let folder = if raw.is_file() { raw.parent().map(|p| p.to_path_buf()).unwrap_or(raw) } else { raw };
        let path = folder.display().to_string();
        let mut desk = self.desk.lock().await;
        // نفس المجلد لا يُضاف مرتين
        if let Some(existing) = desk.workspaces.iter().find(|w| std::path::Path::new(&w.path) == folder.as_path()).cloned() {
            drop(desk);
            return json!(tokio::task::spawn_blocking(move || crate::desk::probe_workspace(&existing)).await.ok());
        }
        let item = desk.add_workspace(name, &path);
        let result = desk.save();
        drop(desk);
        self.saved("Projects", result).await;
        // فحص git خارج القفل: مجلد شبكة بطيء لا يوقف بقية التطبيق
        json!(tokio::task::spawn_blocking(move || crate::desk::probe_workspace(&item)).await.ok())
    }

    pub async fn remove_workspace(&self, id: &str) -> bool {
        let mut desk = self.desk.lock().await;
        let removed = desk.remove_workspace(id);
        let result = desk.save();
        drop(desk);
        self.saved("Projects", result).await;
        if removed {
            let mut conversations = self.conversations.lock().await;
            conversations.detach_project(id);
            conversations.save();
        }
        removed
    }

    /// يوقف كل ما يعمل الآن: المحادثات والمهام والروتينات وعمّال السرب ومهام الصوت، ويرفض الموافقات المعلّقة.
    /// يعيد عدد ما أوقفه.
    pub async fn emergency_stop(&self) -> usize {
        let cards = waiting(&self.pending).len();
        let stopped = self.turns.cancel_all();
        for (_, card) in std::mem::take(&mut *waiting(&self.pending)) {
            let _ = card.answer.send(false);
        }
        let mut desk = self.desk.lock().await;
        desk.record("system", "emergency-stop", &format!("Stopped {stopped} running job(s); denied {cards} waiting approval(s)."));
        let _ = desk.save();
        stopped.max(cards)
    }

    /// يشغّل عملاً يمكن إيقافه بهذا المعرّف (`cancel_turn`) أو بالإيقاف الطارئ. None = أُوقف قبل أن ينتهي.
    pub async fn track<F: std::future::Future>(&self, id: &str, work: F) -> Option<F::Output> {
        self.turns.track(turns::Kind::Request, id, work).await
    }

    /// يوقف دورة محادثة بمعرّف طلبها. false = لا شيء يعمل بهذا المعرّف.
    pub async fn cancel_turn(&self, request_id: &str) -> bool {
        self.turns.cancel(turns::Kind::Request, request_id) > 0
    }

    /// يوقف مهمة لوحة جارية فتُعلَّم محجوبة. false = ليست قيد التنفيذ.
    pub async fn cancel_task(&self, task_id: &str) -> bool {
        self.turns.cancel(turns::Kind::Task, task_id) > 0
    }

    pub async fn telegram_username(&self) -> Result<String, String> {
        let token = self.secrets.lock().await.get("telegram").ok_or("No Telegram token stored.")?;
        crate::telegram::get_me(&token).await
    }

    pub async fn telegram_token(&self) -> Option<String> {
        self.secrets.lock().await.get("telegram")
    }
}

async fn piper(text: &str, command: &str) -> Option<Vec<u8>> {
    use crate::job::NoWindow;
    // يُحذف الملف كيفما انتهى العمل: تسجيل نص المستخدم لا يبقى في المجلد المؤقت
    let file = speech::TempAudio::new("piper");
    let mut child = tokio::process::Command::new(command).no_window().arg("--output_file").arg(&file.0).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true).spawn().ok()?;
    let stdin = child.stdin.take();
    let speak = async {
        if let Some(mut stdin) = stdin {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(text.as_bytes()).await;
        }
        child.wait().await
    };
    let status = tokio::time::timeout(speech::LOCAL_TTS_TIMEOUT, speak).await.ok()?.ok()?;
    if !status.success() { return None; }
    tokio::fs::read(&file.0).await.ok()
}

const ACTIVE_SKILL_FILE: &str = "active-skill.txt";
const CLI_PROBE_TTL: std::time::Duration = std::time::Duration::from_secs(600);

/// آخر نتيجة تبقى معروضة أثناء إعادة الفحص؛ `probing` يمنع فحصين متزامنين.
#[derive(Default)]
struct CliCache {
    last: std::sync::Mutex<Option<(std::time::Instant, Vec<crate::desk::CliProbe>)>>,
    probing: Mutex<()>,
}

impl CliCache {
    fn last(&self) -> Option<(std::time::Instant, Vec<crate::desk::CliProbe>)> {
        self.last.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

/// يفحص الأدوات مرة واحدة مهما تزامن السائلون: القفل محجوز حتى تظهر النتيجة.
async fn probe_clis_into(slot: &CliCache) -> Vec<crate::desk::CliProbe> {
    let _probing = slot.probing.lock().await;
    if let Some((_, list)) = slot.last().filter(|(at, _)| at.elapsed() < CLI_PROBE_TTL) {
        return list;
    }
    let list = tokio::task::spawn_blocking(crate::desk::probe_clis).await.unwrap_or_default();
    *slot.last.lock().unwrap_or_else(|p| p.into_inner()) = Some((std::time::Instant::now(), list.clone()));
    list
}

/// يحدد لغتي التعرف: الأولى حسب لغة الواجهة، والثانية لغة الصوت المختارة.
pub fn spoken_languages(settings: &NetronSettings) -> (String, String) {
    let voice = settings.voice.language.clone();
    if settings.general.language == "ar" && !voice.starts_with("ar") {
        ("ar-SA".into(), voice)
    } else {
        (voice.clone(), voice)
    }
}

#[cfg(test)]
mod spoken_tests {
    use super::*;

    /// المفتاح المحفوظ في صفحة الصوت («gemini-voice») هو الذي تستخدمه المحادثة الحية.
    #[tokio::test]
    async fn the_voice_key_saved_on_the_voice_page_is_the_one_live_uses() {
        let home = std::env::temp_dir().join(format!("netron-voicekey-{}", uuid::Uuid::new_v4()));
        let runtime = Runtime::open(home.clone());
        let account = crate::settings::voice_account("gemini");
        runtime.set_key(&account, "AIza-test-voice-only").await.unwrap();
        assert_eq!(runtime.voice_key("gemini").await.as_deref(), Some("AIza-test-voice-only"));
        let _ = runtime.delete_key(&account).await;
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn arabic_ui_listens_in_arabic_first() {
        let mut settings = NetronSettings::default();
        settings.general.language = "ar".into();
        settings.voice.language = "en-GB".into();
        assert_eq!(spoken_languages(&settings), ("ar-SA".into(), "en-GB".into()));
    }
}

/// عنوان الخادم المحلي لمزوّد محلي.
fn local_url<'a>(settings: &'a NetronSettings, provider: &str) -> Option<&'a str> {
    match provider {
        "ollama" => Some(settings.providers.ollama_url.as_str()),
        "lmstudio" => Some(settings.providers.lm_studio_url.as_str()),
        "llamacpp" => Some(settings.providers.llama_url.as_str()),
        _ => None,
    }
}

/// مزوّد مختار غير متاح: كل طلب يعيد سبب عدم التوفر صريحاً.
struct Unavailable(String);

#[async_trait::async_trait]
impl crate::providers::Llm for Unavailable {
    async fn complete(&self, _request: crate::providers::ChatRequest) -> Result<crate::providers::ChatResult, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod unavailable_tests {
    use super::*;

    #[tokio::test]
    async fn a_stopped_local_server_is_reported_not_faked() {
        let mut settings = NetronSettings::default();
        settings.providers.llama_url = "http://127.0.0.1:9".into();
        settings.providers.active.provider_id = "llamacpp".into();
        settings.providers.active.model = String::new();
        let dir = std::env::temp_dir().join(format!("netron-unavail-{}", uuid::Uuid::new_v4()));
        let runtime = Runtime::open(dir.clone());
        let (provider, _model, client) = runtime.client_for(&settings).await;
        assert_eq!(provider, "llamacpp");
        let err = client.complete(crate::providers::ChatRequest { model: String::new(), messages: Vec::new(), tools: Vec::new(), temperature: 0.0 }).await.unwrap_err();
        assert!(err.contains("not reachable"), "{err}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
