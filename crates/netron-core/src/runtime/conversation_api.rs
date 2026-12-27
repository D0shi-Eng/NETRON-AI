/**
 * واجهة المحادثات والمشاريع ودورة الوكيل.
 * كل محادثة قد ترتبط بمشروع (مجلد): الوكيل يعمل داخله، وذاكرته مقيّدة بنطاقه،
 * وعمّال السرب (swarm) يرثون نفس المجلد والبوابة والذاكرة والمهارات والنموذج.
 */
use super::{turns, Gate, Runtime};
use crate::agent::{AgentRun, address_instructions, run_agent, system_prompt, working_rules, Situation};
use crate::conversations::{fit_history, fit_history_tokens, ConversationStore};
use crate::providers::ChatMessage;
use crate::settings::NetronSettings;
use crate::system::{format_sample, format_weather};
use crate::tools::{default_cwd, project_scope_key, Approver, ProjectScope, Spawner, ToolHost};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

type Emit = Arc<dyn Fn(Value) + Send + Sync>;

/// سقف أحرف السجل المرسل للنموذج (≈ 30 ألف رمز)؛ الحد الفعلي يُحسب من نافذة النموذج.
const HISTORY_BUDGET: usize = 120_000;
/// المهام والروتينات أطول من سؤال محادثة: حد خطوات أدنى أعلى من إعداد المحادثة.
pub const JOB_MIN_STEPS: u32 = 24;

/// أثر الدورة المتوقفة في المحادثة، ونص الرد عليها.
const STOPPED: &str = "⏹ Stopped before it finished.";

/// مكان العمل المحسوب لمحادثة.
#[derive(Clone)]
struct Place {
    cwd: PathBuf,
    project: Option<ProjectScope>,
    /// مسار المشروع كما حفظه المستخدم (للتعليمات).
    path: Option<String>,
    /// الطلب يمنع تعديل الملفات (يرثه عمّال السرب).
    read_only: bool,
}

impl Runtime {
    /// مجلد ومشروع المحادثة. مشروع أُزيل من القائمة = مجلد المستخدم؛ أما مشروع مجلده غير موجود الآن
    /// (قرص مفصول، مجلد نُقل) فخطأ: العمل بدلاً منه في مجلد المستخدم كله يعدّل ملفات لا علاقة لها بالطلب.
    async fn place_for(&self, project_id: Option<&str>) -> Result<Place, String> {
        let desk = self.desk.lock().await;
        let found = project_id.and_then(|id| desk.workspaces.iter().find(|w| w.id == id)).cloned();
        drop(desk);
        match found {
            Some(w) if PathBuf::from(&w.path).is_dir() => Ok(Place {
                read_only: false,
                cwd: PathBuf::from(&w.path),
                project: Some(ProjectScope { id: w.id.clone(), name: w.name.clone() }),
                path: Some(w.path.clone()),
            }),
            Some(w) => Err(format!("The folder of project \"{}\" is not available: {}. Reconnect the drive or fix the project's folder, then try again. Nothing was run.", w.name, w.path)),
            None => Ok(Place { cwd: default_cwd(), project: None, path: None, read_only: false }),
        }
    }

    fn tool_host(&self, settings: NetronSettings, approver: Arc<dyn Approver>, place: &Place, skills: crate::skills::SkillRegistry, spawner: Option<Spawner>, swarm: Option<crate::swarm::Seat>) -> ToolHost {
        ToolHost { images: Default::default(), trust: Default::default(),
            read_only: place.read_only,
            cwd: place.cwd.clone(),
            project: place.project.clone(),
            settings,
            memory: self.memory.clone(),
            tasks: self.tasks.clone(),
            desk: self.desk.clone(),
            skills: Arc::new(Mutex::new(skills)),
            approver,
            allow_swarm: spawner.is_some(),
            spawner,
            swarm,
            notices: self.ambient.notices.clone(),
            youtube: self.ambient.youtube.clone(),
            home: self.home.clone(),
            mcp: Some(self.mcp.clone()),
            plan: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub async fn chat<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, input: &str, session_id: Option<String>, emit: E) -> String {
        self.chat_steps(input, session_id, None, emit).await
    }

    /// محادثة مع صور مرفقة (رفع من الشاشة الرئيسية أو المحادثة).
    pub async fn chat_images<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, input: &str, session_id: Option<String>, images: Vec<crate::providers::ImagePart>, emit: E) -> String {
        let images = match crate::providers::checked_images(images) {
            Ok(images) => images,
            Err(message) => {
                emit(json!({ "type": "error", "message": message }));
                return message;
            }
        };
        self.chat_inner(input, session_id, None, None, images, emit).await
    }

    /// محادثة ينفذها مزوّد/نموذج محدد (عقل المهام للصوت) بدل مزوّد المحادثة.
    pub async fn chat_with<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, input: &str, session_id: Option<String>, route: crate::settings::RouteChoice, emit: E) -> String {
        // مهمة مفوَّضة من الصوت الحي: ترى آخر صورة شاركها المستخدم في الجلسة (إن كانت حديثة)
        let images = self.recent_live_images().await;
        // مهمة صوتية = مهمة كاملة: نفس حد المهام المجدولة (كان حد المحادثة 8 يقطعها)
        self.chat_inner(input, session_id, Some(JOB_MIN_STEPS), Some(route), images, emit).await
    }

    /// مثل `chat` مع حد خطوات أدنى اختياري (للمهام الطويلة).
    pub async fn chat_steps<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, input: &str, session_id: Option<String>, min_steps: Option<u32>, emit: E) -> String {
        self.chat_inner(input, session_id, min_steps, None, Vec::new(), emit).await
    }

    /// دورة كاملة قابلة للإيقاف. ما اكتمل منها محفوظ أولاً بأول، والإيقاف يُسقط أدواتها وعمّالها وبطاقاتها.
    async fn chat_inner<E: Fn(Value) + Send + Sync + 'static>(self: &Arc<Self>, input: &str, session_id: Option<String>, min_steps: Option<u32>, route: Option<crate::settings::RouteChoice>, images: Vec<crate::providers::ImagePart>, emit: E) -> String {
        // أدوات غيّرت ما تعرضه الواجهة (المهام، الروتينات، الذاكرة…): تُنبَّه مرة في النهاية
        let changed = Arc::new(AtomicBool::new(false));
        let seen = changed.clone();
        let emit: Emit = Arc::new(move |event: Value| {
            if event["type"] == "tool-end" && event["ok"] == true && changes_lists(event["name"].as_str().unwrap_or("")) {
                seen.store(true, Ordering::Relaxed);
            }
            emit(event)
        });
        let session = {
            let mut store = self.conversations.lock().await;
            match session_id.filter(|id| store.get(id).is_some()) {
                Some(id) => id,
                None => store.create(None, "").id,
            }
        };
        let work = crate::undo::in_session(session.clone(), Box::pin(self.run_chat(input, &session, min_steps, route, images, emit.clone(), changed.clone())));
        let text = match self.turns.track(turns::Kind::Turn, &session, work).await {
            Some(text) => text,
            None => {
                emit(json!({ "type": "cancelled", "sessionId": session }));
                if crate::quick::unwrap_goal(input).1 { format!("{STOPPED}\nSTATUS: BLOCKED") } else { STOPPED.to_string() }
            }
        };
        if changed.load(Ordering::Relaxed) {
            emit(json!({ "type": "changed" }));
        }
        text
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_chat(self: &Arc<Self>, input: &str, session: &str, min_steps: Option<u32>, route: Option<crate::settings::RouteChoice>, images: Vec<crate::providers::ImagePart>, emit: Emit, changed: Arc<AtomicBool>) -> String {
        let session = session.to_string();
        let mut settings = self.settings().await;
        // مسار مفروض: كأن المزوّد النشط هو عقل المهام (لا يغيّر إعدادات المستخدم المحفوظة)
        if let Some(route) = route {
            settings.providers.active = route;
        }
        let keep_text = settings.privacy.store_transcripts;
        let (project_id, history, summary, skill) = {
            let store = self.conversations.lock().await;
            store.get(&session).map(|c| (c.project_id.clone(), c.messages.clone(), c.summary.clone(), c.skill.clone())).unwrap_or_default()
        };
        let (goal, wrapped) = crate::quick::unwrap_goal(input);
        let attached = images.len();
        // ما يُحفظ من كلام المستخدم: الطلب نفسه لا تعليمات التنفيذ التي غُلّف بها، وأثر الصور لا الصور
        let shown = if wrapped { format!("⟶ {goal}") } else { input.to_string() };
        let shown = if attached > 0 { attachment_note(&shown, attached) } else { shown };
        let recorder = Recorder::new(self.conversations.clone(), &session, keep_text);

        let mut place = match self.place_for(project_id.as_deref()).await {
            Ok(place) => place,
            Err(message) => {
                emit(json!({ "type": "session", "sessionId": session, "projectId": project_id }));
                emit(json!({ "type": "error", "message": message }));
                recorder.finish(vec![ChatMessage::text("user", shown), ChatMessage::text("assistant", message.clone())]).await;
                return message;
            }
        };
        let earlier: Vec<&str> = history.iter().filter(|m| m.role == "user").map(|m| m.content.as_str()).collect();
        place.read_only = crate::constraints::read_only_request(goal, &earlier);
        emit(json!({ "type": "session", "sessionId": session, "projectId": place.project.as_ref().map(|p| p.id.clone()) }));
        // مهارات هذه المحادثة: نسخة مستقلة، وما يفعّله الوكيل فيها لا يغيّر غيرها
        let mut skills = self.skills.lock().await.clone();
        if let Some(name) = &skill {
            skills.active = None;
            skills.activate(name);
        }
        let gate = Arc::new(Gate::new(self.pending.clone(), emit.clone(), &settings.privacy.mode, &session));
        // أوامر الفتح البسيطة تُنفَّذ فوراً بلا نموذج ولا تهيئة مزوّد (نفس الأداة ونفس بوابة الأذونات)
        if let Some(action) = crate::quick::parse(goal).filter(|_| images.is_empty()) {
            let host = self.tool_host(settings.clone(), gate.clone(), &place, skills.clone(), None, None);
            host.trust.user_text(goal);
            if let Some(text) = self.run_quick(&action, goal, wrapped, &host, &shown, &recorder, keep_text, emit.as_ref()).await {
                return text;
            }
        }
        recorder.start(ChatMessage::text("user", shown)).await;
        let (provider, model, client) = self.client_for(&settings).await;
        emit(json!({ "type": "route", "providerId": provider, "model": model }));

        let memories = self.recall_for(&settings, goal, &place, client.as_ref(), &model).await;
        let mut system = self.compose_system(&settings, &memories, &place, goal, &skills).await;
        // السجل يُقاس بنافذة النموذج الحقيقية (Ollama المحلي قد يعمل بـ 4096 رمزاً فقط):
        // التعليمات + الأدوات + السجل ≤ 75% من النافذة، والباقي يلخَّص بمسار الضغط نفسه
        let window = crate::providers::context_window(&settings, &provider, &model).await;
        // سرب هذه الدورة: لوحة جديدة، والجذر وحده يُنشئ عمّالاً
        let (spawner, seat) = if settings.agents.swarm_enabled {
            let notify_emit = emit.clone();
            let notify: crate::swarm::board::Notifier = Arc::new(move |event| notify_emit(event));
            let limits = crate::swarm::Limits { max_concurrent: settings.agents.swarm_max_concurrent as usize, stall_secs: settings.agents.swarm_stall_secs };
            let board = Arc::new(crate::swarm::Board::new(limits, Some(notify)));
            (Some(self.spawner(settings.clone(), gate.clone(), &place, skills.clone(), window, goal, &session, changed)), Some(crate::swarm::Seat::root(board)))
        } else {
            (None, None)
        };
        // لا عمّال يتامى: يتوقفون عند انتهاء الدورة أو إيقافها أو انهيارها
        let _workers = seat.as_ref().map(|seat| crate::swarm::StopOnDrop(seat.board.clone()));
        let host = self.tool_host(settings.clone(), gate, &place, skills.clone(), spawner, seat);
        host.trust.user_text(goal);
        // ما قُرئ في دورات سابقة ما زال في السياق
        if !memories.is_empty() || history.iter().any(|m| m.role == "tool") {
            host.trust.note_private();
        }
        host.images.lock().await.extend(images);
        let trace = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let turn_audit = TurnAudit::new(self.desk.clone(), trace.clone(), &provider, &model, keep_text);
        // نافذة صغيرة: مجموعة أدوات بالأولوية تتسع لها (كانت المخططات وحدها تتجاوز النافذة فيُقص الموجّه)
        let tools = crate::tools::fit_tools_to_window(self.all_tools().await, window, goal);
        let budget = crate::compaction::history_budget(window, crate::compaction::estimate_tokens(&system) + crate::compaction::estimate_tokens(input), crate::compaction::tools_tokens(&tools));
        let sent = fit_history_tokens(&fit_history(&history, HISTORY_BUDGET), budget);
        let dropped = history.len() - sent.len();
        // ما خرج من الميزانية لا يُنسى: ملخص محفوظ يُحدَّث على دفعات ويُحقن في التعليمات
        if dropped > 0 {
            let mut current = summary.filter(|s| s.covers <= history.len());
            if crate::compaction::needs_refresh(current.as_ref(), dropped) {
                if let Some(fresh) = crate::compaction::refresh(client.as_ref(), &model, current.as_ref(), &history, dropped).await {
                    if keep_text {
                        let mut store = self.conversations.lock().await;
                        store.set_summary(&session, fresh.clone());
                        store.save();
                    }
                    emit(json!({ "type": "compaction", "covers": fresh.covers }));
                    current = Some(fresh);
                }
            }
            if let Some(s) = current.as_ref() {
                system.push_str(&crate::compaction::system_section(s));
            }
            system.push_str(&crate::compaction::uncovered_section(current.as_ref(), &history, dropped));
        }
        let provider_failed = AtomicBool::new(false);
        let (trace_emit, emit_step) = (trace.clone(), emit.clone());
        let mut stored = run_agent(AgentRun { client: client.as_ref(), model: &model, provider_id: &provider, input, history: &sent, tools: &tools, host: &host, system: &system, max_steps: settings.agents.max_steps.max(min_steps.unwrap_or(1)).max(1), temperature: settings.agents.temperature, context_window: Some(window), checkpoint: Some(&recorder) }, |event| {
            if matches!(event, crate::agent::AgentEvent::Error { .. }) {
                provider_failed.store(true, Ordering::Relaxed);
            }
            let value = stamped(serde_json::to_value(event).unwrap_or(json!({})));
            if let Ok(mut guard) = trace_emit.lock() {
                guard.push(value.clone());
            }
            emit_step(value);
        })
        .await;
        // سطر STATUS لآلة الحكم فقط: يُفصل قبل أي ترجمة، ولا يُحفظ في المحادثة فيُقرأ للمستخدم أو يردده الصوت
        let mut status = None;
        if let Some(last) = stored.last_mut().filter(|m| wrapped && m.role == "assistant") {
            let (clean, found) = super::jobs::read_status(&last.content);
            status = found;
            if !clean.is_empty() {
                last.content = clean;
            }
        }
        // رد بلغة غير مسموحة: يُعاد كتابته مرة واحدة (لا يُترجم نص خطأ المزوّد)
        if !provider_failed.load(Ordering::Relaxed) {
            enforce_language(client.as_ref(), &model, &settings.reply_languages(), &mut stored, emit.as_ref()).await;
        }
        let mut final_text = stored.last().filter(|m| m.role == "assistant").map(|m| m.content.clone()).unwrap_or_default();
        // رسالة المستخدم والخطوات المكتملة حُفظت أثناء الدورة؛ يبقى ما بعدها
        let rest = stored.split_off((sent.len() + 1 + recorder.steps_saved()).min(stored.len()));
        recorder.finish(rest).await;
        self.keep_skill(&session, skills.active, &host).await;
        self.audit_turn(&provider, &model, &final_text, &trace, keep_text).await;
        turn_audit.finish();
        // المُعاد للمستدعي بسطر STATUS: منه يحكم منفذ المهام بـ DONE/BLOCKED
        if let Some(done) = status {
            final_text.push_str(if done { "\nSTATUS: DONE" } else { "\nSTATUS: BLOCKED" });
        }
        final_text
    }

    /// مهارة فعّلها الوكيل أو ألغاها أثناء الدورة تبقى لهذه المحادثة وحدها.
    async fn keep_skill(&self, session: &str, before: Option<String>, host: &ToolHost) {
        let after = host.skills.lock().await.active.clone();
        if after != before {
            let mut store = self.conversations.lock().await;
            store.set_skill(session, Some(after.unwrap_or_default()));
            store.save();
        }
    }

    /// ينفذ أمراً فورياً. None = فشلت الأداة لسبب غير الرفض، فيكمل الوكيل الكامل كما كان.
    #[allow(clippy::too_many_arguments)]
    async fn run_quick(&self, action: &crate::quick::QuickAction, goal: &str, wrapped: bool, host: &ToolHost, shown: &str, recorder: &Recorder, keep_text: bool, emit: &(dyn Fn(Value) + Send + Sync)) -> Option<String> {
        use crate::agent::{AgentEvent, StopReason};
        use crate::quick::QuickAction;
        let arabic = crate::language::guess(goal) == Some("ar");
        let (tool, args, label) = match action {
            QuickAction::Site { label, url, chrome } => ("open_url", json!({ "url": url, "browser": if *chrome { "chrome" } else { "default" } }), *label),
            QuickAction::App { label, app } => ("computer", json!({ "action": "open_app", "app": app }), *label),
        };
        let trace = std::sync::Mutex::new(Vec::<Value>::new());
        let send = |event: AgentEvent| {
            let value = stamped(serde_json::to_value(&event).unwrap_or(json!({})));
            if let Ok(mut guard) = trace.lock() {
                guard.push(value.clone());
            }
            emit(value);
        };
        send(AgentEvent::Route { provider_id: "netron".into(), model: "instant".into() });
        send(AgentEvent::ToolStart { name: tool.into(), detail: String::new() });
        let result = crate::tools::execute_result(host, tool, &args).await;
        let output = match &result { Ok(text) | Err(text) => text.clone() };
        send(AgentEvent::ToolEnd { name: tool.into(), ok: result.is_ok(), output: output.clone() });
        let refused = matches!(&result, Err(err) if err.starts_with("User denied") || err.starts_with("Policy denied") || err.starts_with("Refused:") || err.starts_with("Approval timed out"));
        if result.is_err() && !refused {
            return None;
        }
        let mut text = match (&result, arabic) {
            (Ok(_), true) => format!("تم فتح {label}."),
            (Ok(_), false) => format!("{label} is open."),
            (Err(_), true) => format!("لم أفتح {label}: {output}"),
            (Err(_), false) => format!("I did not open {label}: {output}"),
        };
        if output.starts_with("Google Chrome was not found") {
            text.push_str(if arabic { " (لم أجد Google Chrome فاستخدمت المتصفح الافتراضي.)" } else { " (Google Chrome was not found, so the default browser was used.)" });
        }
        send(AgentEvent::Text { text: text.clone() });
        send(AgentEvent::Done { text: text.clone() });
        let (errors, denied) = if refused { (0, 1) } else { (0, 0) };
        send(AgentEvent::TurnStop { reason: StopReason::Normal, steps: 1, tool_calls: 1, tool_errors: errors, denied, needs_investigation: false });
        recorder.finish(vec![ChatMessage::text("user", shown), ChatMessage::text("assistant", text.clone())]).await;
        self.audit_turn("netron", "instant", &text, &trace, keep_text).await;
        if wrapped {
            text.push_str(if result.is_ok() { "\nSTATUS: DONE" } else { "\nSTATUS: BLOCKED" });
        }
        Some(text)
    }

    /// الذكريات المحقونة: تطابق كلمات مقيّد بالنطاق، ثم (اختيارياً) يحكم النموذج أيها يخص الرسالة فعلاً.
    /// كان خيار «اطلب من النموذج تقييم الاسترجاع» في الواجهة بلا أي أثر في النواة.
    async fn recall_for(&self, settings: &NetronSettings, input: &str, place: &Place, client: &dyn crate::providers::Llm, model: &str) -> Vec<crate::memory::MemoryNode> {
        if !(settings.memory.enabled && settings.memory.auto_inject) {
            return Vec::new();
        }
        let scope = place.project.as_ref().map(|p| project_scope_key(&p.id));
        let limit = settings.memory.max_injected as usize;
        let wide = if settings.memory.use_model_judge { limit * 3 } else { limit };
        let candidates = self.memory.lock().await.recall_in(input, wide, scope.as_deref());
        if !settings.memory.use_model_judge || candidates.len() <= 1 {
            return candidates.into_iter().take(limit).collect();
        }
        match judge_memories(client, model, input, &candidates).await {
            Some(keep) => candidates.into_iter().filter(|m| keep.contains(&m.id)).take(limit).collect(),
            // فشل الحكم لا يُسقط الذاكرة: نعود لترتيب التطابق
            None => candidates.into_iter().take(limit).collect(),
        }
    }

    /// تعليمات النظام: الهوية، المخاطبة، الوضع، الذكريات المقيدة بالنطاق، المشروع، وقواعد العمل.
    async fn compose_system(&self, settings: &NetronSettings, memories: &[crate::memory::MemoryNode], place: &Place, input: &str, skills: &crate::skills::SkillRegistry) -> String {
        let sample = self.sample().await;
        let weather = self.weather().await;
        let situation = Situation {
            time: chrono::Local::now().format("%A %d %B %Y at %H:%M (local)").to_string(),
            weather: format_weather(weather.as_ref()),
            system: format_sample(&sample),
            now_playing: self.ambient.youtube.lock().await.clone().unwrap_or_else(|| "silence".into()),
        };
        let mut skill = skills.overlay(input);
        // مهارات مجلد المشروع (.netron/skills أو .claude/skills) تُفعَّل تلقائياً داخله
        if place.project.is_some() {
            let (project_skills, _) = crate::skills::project_skills(&place.cwd);
            let extra = crate::skills::project_overlay(&project_skills);
            if !extra.is_empty() {
                skill = if skill.is_empty() { extra } else { format!("{skill}\n\n{extra}") };
            }
        }
        let address = address_instructions(&settings.voice.language, &settings.general.address_mode, &settings.general.user_name, &settings.general.user_title, &settings.general.formality);
        let lang_name = crate::settings::language_name(&settings.voice.language);
        let base = system_prompt(settings.assistant_name(), &settings.general.persona, &address, lang_name, &settings.general.formality, &skill, memories, &situation);
        let project = place.project.as_ref().zip(place.path.as_ref()).map(|(p, path)| (p.name.as_str(), path.as_str()));
        let rule = crate::language::rule(&settings.reply_languages());
        let inventory = self.inventory(settings, skills).await;
        crate::prompt::compose(&base, &rule, &working_rules(project, &place.cwd.display().to_string()), &inventory)
    }

    /// ما هو موصول فعلاً الآن (للتعليمات): الإضافات، البريد، المهارات، النموذج، الصوت.
    async fn inventory(&self, settings: &NetronSettings, registry: &crate::skills::SkillRegistry) -> crate::prompt::Inventory {
        let extensions = self.mcp.list().await.into_iter().map(|s| (s.name, s.tools.len())).collect();
        let mailboxes = crate::email::accounts(&self.home).into_iter().map(|a| (a.kind, crate::prompt::mail_domain(&a.address))).collect();
        let (skills, active_skill) = (registry.list().iter().map(|s| (s.name.clone(), s.description.chars().take(90).collect())).collect(), registry.active.clone());
        let active = &settings.providers.active;
        let brain = match settings.task_brain_route() {
            Some(r) => format!("tasks go to {}{}", r.provider_id, if r.model.is_empty() { String::new() } else { format!(" / {}", r.model) }),
            None => "no task brain set".into(),
        };
        let voice = format!("live voice Gemini Live ({}), speech {}, {brain}", settings.live.gemini_model, settings.voice.tts_engine);
        crate::prompt::Inventory { extensions, mailboxes, skills, active_skill, model: format!("{} / {}", active.provider_id, active.model), voice }
    }

    /// منفّذ عمّال السرب: نفس المجلد والبوابة والذاكرة والأدوات والنموذج ونافذته، ونسخة من مهارات الدورة،
    /// ومسار مهام مُعبّأ مسبقاً، ولا يُنشئ العامل جيلاً آخر (تفريع بمستوى واحد).
    #[allow(clippy::too_many_arguments)]
    fn spawner(self: &Arc<Self>, settings: NetronSettings, gate: Arc<Gate>, place: &Place, skills: crate::skills::SkillRegistry, window: usize, request: &str, session: &str, changed: Arc<AtomicBool>) -> Spawner {
        let runtime = self.clone();
        let (place, request) = (place.clone(), request.to_string());
        // معرّفات العمّال (w1…) تتكرر بين الدورات: سجل تراجعهم خاص بهذه الدورة
        let scope = format!("{session}/{}", uuid::Uuid::new_v4().simple());
        Arc::new(move |order: crate::swarm::SpawnOrder| {
            let (runtime, settings, gate, place, skills, request, changed) = (runtime.clone(), settings.clone(), gate.clone(), place.clone(), skills.clone(), request.clone(), changed.clone());
            Box::pin(crate::undo::in_session(scope.clone(), async move {
                let board = order.board.clone();
                board.running(&order.id);
                let (provider, model, client) = runtime.client_for(&settings).await;
                if provider == "reflex" {
                    return crate::swarm::SpawnOutcome { report: "No AI model is connected, so this worker did nothing.".into(), failed: true };
                }
                let seat = crate::swarm::Seat { board: board.clone(), me: order.id.clone() };
                let host = runtime.tool_host(settings.clone(), gate, &place, skills, None, Some(seat));
                host.trust.user_text(&request);
                // مسار العامل يصبح خطته (أداة todo + تذكير الإكمال)
                *host.plan.lock().await = order.lane.iter().enumerate().map(|(i, title)| crate::tools::PlanItem { id: i + 1, title: title.clone(), status: "pending".into() }).collect();
                let project = place.project.as_ref().map(|p| (p.name.as_str(), place.path.as_deref().unwrap_or("")));
                let system = crate::swarm::worker_brief(&order.id, &order.label, &order.lane, &working_rules(project, &place.cwd.display().to_string()));
                let tools = crate::tools::fit_tools_to_window(runtime.all_tools().await, window, &order.task);
                let unfinished = std::sync::Mutex::new(None::<String>);
                let steps = settings.agents.swarm_worker_steps.max(1);
                let id = order.id.clone();
                let stored = run_agent(AgentRun { client: client.as_ref(), model: &model, provider_id: &provider, input: &order.task, history: &[], tools: &tools, host: &host, system: &system, max_steps: steps, temperature: settings.agents.temperature, context_window: Some(window), checkpoint: None }, |event| {
                    use crate::agent::{AgentEvent, StopReason};
                    match event {
                        AgentEvent::ToolStart { name, .. } => board.activity(&id, &format!("tool {name} started")),
                        AgentEvent::ToolEnd { name, output, ok } => {
                            if *ok && changes_lists(name) {
                                changed.store(true, Ordering::Relaxed);
                            }
                            board.activity(&id, &format!("tool {name}: {}", output.lines().next().unwrap_or("")));
                        }
                        AgentEvent::Text { text } => board.activity(&id, &format!("said: {text}")),
                        AgentEvent::Error { message } => board.activity(&id, &format!("error: {message}")),
                        // عامل بلغ حد خطواته أو أنهى بلا رد لم يُكمل عمله: لا يُبلَّغ «completed»
                        AgentEvent::TurnStop { reason, .. } if *reason != StopReason::Normal => {
                            if let Ok(mut slot) = unfinished.lock() {
                                *slot = Some(match reason {
                                    StopReason::Limit => "it reached its limit before finishing".into(),
                                    StopReason::Unknown => "it stopped without an answer".into(),
                                    _ => "its model failed".into(),
                                });
                            }
                        }
                        _ => {}
                    }
                })
                .await;
                let report = stored.iter().rev().find(|m| m.role == "assistant").map(|m| m.content.clone()).unwrap_or_else(|| "The worker returned nothing.".into());
                let why = unfinished.lock().ok().and_then(|mut slot| slot.take());
                match why {
                    Some(why) => crate::swarm::SpawnOutcome { report: format!("NOT finished: {why}. Its last report:\n{report}"), failed: true },
                    None => crate::swarm::SpawnOutcome { report, failed: false },
                }
            }))
        })
    }

    async fn audit_turn(&self, provider: &str, model: &str, final_text: &str, trace: &std::sync::Mutex<Vec<Value>>, keep_text: bool) {
        let events = trace.lock().map(|e| e.clone()).unwrap_or_default();
        let mut desk = self.desk.lock().await;
        desk.record("chat", &format!("{provider}/{model}"), &kept(final_text, keep_text));
        write_trace(&mut desk, &events, provider, model, keep_text);
        let _ = desk.save();
    }

    /* ------------------------------------------------ الذاكرة من الواجهة */

    /// يضيف ذكرى يدوياً (عامة أو لمشروع).
    pub async fn memory_add(&self, content: &str, project_id: Option<&str>) -> Result<Value, String> {
        let content = content.trim();
        if content.is_empty() {
            return Err("Write something to remember.".into());
        }
        let scope = project_id.map(project_scope_key).unwrap_or_else(|| "global".into());
        let mut memory = self.memory.lock().await;
        let node = memory.remember(content, &[], &scope);
        memory.save().map_err(|err| err.to_string())?;
        serde_json::to_value(node).map_err(|err| err.to_string())
    }

    pub async fn memory_forget(&self, id: &str) -> Result<bool, String> {
        let mut memory = self.memory.lock().await;
        let removed = memory.forget(id);
        memory.save().map_err(|err| err.to_string())?;
        Ok(removed)
    }

    /* ------------------------------------------------ إدارة المحادثات */

    pub async fn conversation_new(&self, project_id: Option<String>, title: &str) -> Value {
        let mut store = self.conversations.lock().await;
        let item = store.create(project_id, title);
        store.save();
        json!({ "id": item.id, "title": item.title, "projectId": item.project_id, "count": 0, "updatedAt": item.updated_at })
    }

    /// محادثة لتشغيل تلقائي (مهمة أو روتين).
    pub(super) async fn conversation_for(&self, project_id: Option<String>, title: &str, kind: &str) -> String {
        let mut store = self.conversations.lock().await;
        let id = store.create_kind(project_id, title, kind).id;
        store.save();
        id
    }

    pub async fn conversation_open(&self, id: &str) -> Value {
        let store = self.conversations.lock().await;
        match store.get(id) {
            Some(c) => json!({ "id": c.id, "title": c.title, "projectId": c.project_id, "messages": store.transcript(id) }),
            None => Value::Null,
        }
    }

    pub async fn conversation_rename(&self, id: &str, title: &str) -> bool {
        let mut store = self.conversations.lock().await;
        let ok = store.rename(id, title);
        store.save();
        ok
    }

    /// يحذف محادثة ويوقف ما يعمل فيها.
    pub async fn conversation_delete(&self, id: &str) -> bool {
        self.turns.cancel(turns::Kind::Turn, id);
        let mut store = self.conversations.lock().await;
        let ok = store.delete(id);
        store.save();
        ok
    }

    pub async fn conversations(&self) -> Value {
        json!(self.conversations.lock().await.heads())
    }
}

/// يحفظ الدورة في محادثتها أثناء جريانها: رسالة المستخدم أولاً، ثم كل خطوة مكتملة، ثم الرد.
/// دورة أُلغيت أو انقطعت يبقى سجل ما نفّذته، فلا يُعاد تنفيذه عند الاستئناف.
struct Recorder {
    store: Arc<Mutex<ConversationStore>>,
    session: String,
    /// المستخدم سمح بحفظ المحادثات.
    enabled: bool,
    steps: AtomicUsize,
    open: AtomicBool,
}

impl Recorder {
    fn new(store: Arc<Mutex<ConversationStore>>, session: &str, enabled: bool) -> Self {
        Self { store, session: session.to_string(), enabled, steps: AtomicUsize::new(0), open: AtomicBool::new(false) }
    }

    async fn write(&self, messages: Vec<ChatMessage>) {
        if self.enabled && !messages.is_empty() {
            let mut store = self.store.lock().await;
            if store.extend(&self.session, messages) {
                store.save();
            }
        }
    }

    async fn start(&self, message: ChatMessage) {
        self.open.store(true, Ordering::Relaxed);
        self.write(vec![message]).await;
    }

    /// رسائل الخطوات التي سُلّمت للحفظ أثناء الدورة.
    fn steps_saved(&self) -> usize {
        self.steps.load(Ordering::Relaxed)
    }

    async fn finish(&self, rest: Vec<ChatMessage>) {
        self.open.store(false, Ordering::Relaxed);
        self.write(rest).await;
    }
}

#[async_trait::async_trait]
impl crate::agent::Checkpoint for Recorder {
    async fn save(&self, messages: Vec<ChatMessage>, covers: usize) {
        self.steps.fetch_add(covers, Ordering::Relaxed);
        self.write(messages).await;
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if !self.enabled || !self.open.load(Ordering::Relaxed) {
            return;
        }
        let close = |store: &mut ConversationStore, session: &str| {
            if store.extend(session, vec![ChatMessage::text("assistant", STOPPED)]) {
                store.save();
            }
        };
        if let Ok(mut store) = self.store.try_lock() {
            return close(&mut store, &self.session);
        }
        let (store, session) = (self.store.clone(), self.session.clone());
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move { close(&mut *store.lock().await, &session) });
        }
    }
}

/// أدوات تغيّر قوائم تعرضها الواجهة.
fn changes_lists(tool: &str) -> bool {
    matches!(tool, "tasks" | "routines" | "memory" | "skill" | "notify")
}

/// نص السجل: كامل، أو طوله فقط حين يمنع المستخدم حفظ المحادثات.
fn kept(text: &str, keep_text: bool) -> String {
    if keep_text || text.is_empty() { text.to_string() } else { format!("({} characters, not stored)", text.chars().count()) }
}

/// يسأل النموذج أي الذكريات تخص الرسالة. يعيد المعرّفات المختارة، أو None إن فشل الطلب أو تعذر فهمه.
async fn judge_memories(client: &dyn crate::providers::Llm, model: &str, input: &str, candidates: &[crate::memory::MemoryNode]) -> Option<Vec<String>> {
    let notes = candidates.iter().map(|m| format!("{}: {}", m.id, m.content.chars().take(300).collect::<String>())).collect::<Vec<_>>().join("\n");
    let ask = format!(
        "User message:\n{input}\n\nSaved notes:\n{notes}\n\nWhich notes are useful for answering this message? Reply with only their ids separated by commas, or NONE."
    );
    let request = crate::providers::ChatRequest {
        model: model.into(),
        messages: vec![ChatMessage { images: Vec::new(), role: "user".into(), content: ask, tool_calls: Vec::new(), tool_call_id: None }],
        tools: Vec::new(),
        temperature: 0.0,
    };
    let reply = tokio::time::timeout(std::time::Duration::from_secs(45), client.complete(request)).await.ok()?.ok()?;
    parse_judgement(&reply.text, candidates)
}

/// يفهم رد الحكم: معرّفات معروفة فقط؛ «NONE» = لا شيء؛ رد بلا أي معرّف ولا NONE = غير مفهوم.
pub(crate) fn parse_judgement(text: &str, candidates: &[crate::memory::MemoryNode]) -> Option<Vec<String>> {
    let keep: Vec<String> = candidates.iter().filter(|m| text.contains(&m.id)).map(|m| m.id.clone()).collect();
    if !keep.is_empty() {
        Some(keep)
    } else if text.to_uppercase().contains("NONE") {
        Some(Vec::new())
    } else {
        None
    }
}

/// يعيد كتابة آخر رد إن كان بلغة خارج القائمة المسموحة، ويبث النص المصحح.
async fn enforce_language(client: &dyn crate::providers::Llm, model: &str, allowed: &[String], stored: &mut [ChatMessage], emit: &(dyn Fn(Value) + Send + Sync)) {
    let Some(last) = stored.iter_mut().rev().find(|m| m.role == "assistant") else { return };
    let Some(found) = crate::language::violates(&last.content, allowed) else { return };
    let target = crate::language::name(allowed.first().map(String::as_str).unwrap_or("en"));
    let message = |role: &str, content: String| ChatMessage { images: Vec::new(), role: role.into(), content, tool_calls: Vec::new(), tool_call_id: None };
    let request = crate::providers::ChatRequest {
        model: model.to_string(),
        messages: vec![
            message("system", format!("Translate the text into {target}. Keep meaning, names, numbers, paths and code exactly. Output only the translation.")),
            message("user", last.content.clone()),
        ],
        tools: Vec::new(),
        temperature: 0.0,
    };
    match client.complete(request).await {
        Ok(result) if !result.text.trim().is_empty() && crate::language::violates(&result.text, allowed).is_none() => {
            last.content = result.text.trim().to_string();
            emit(json!({ "type": "text", "text": last.content, "languageFixed": found }));
        }
        // فشل التصحيح: نقول ذلك بدل تمرير رد بلغة خاطئة بصمت
        _ => emit(json!({ "type": "error", "message": format!("The model answered in a language you did not allow ({found}).") })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str) -> crate::memory::MemoryNode {
        crate::memory::MemoryNode { id: id.into(), content: "c".into(), tags: Vec::new(), scope: "global".into(), strength: 1, active: true, created_at: String::new(), updated_at: String::new(), source: String::new(), superseded_by: None }
    }

    #[test]
    fn the_judgement_keeps_only_known_ids_and_understands_none() {
        let list = vec![node("mem_a1"), node("mem_b2")];
        assert_eq!(parse_judgement("mem_b2", &list), Some(vec!["mem_b2".to_string()]));
        assert_eq!(parse_judgement("NONE", &list), Some(Vec::new()));
        assert_eq!(parse_judgement("mem_zz, maybe", &list), None);
    }
}

/// نص رسالة المستخدم المحفوظة مع أثر الصور المرفقة.
pub fn attachment_note(input: &str, count: usize) -> String {
    let mark = if count == 1 { "[🖼 image]".to_string() } else { format!("[🖼 {count} images]") };
    if input.trim().is_empty() { mark } else { format!("{input}\n{mark}") }
}

/// سطر سجل «لماذا توقف الوكيل»: العنوان يبدأ بـ ⚠ لما يستحق الفحص.
/// يكتب خطوات الدور في السجل كلٌّ بوقتها الحقيقي.
fn write_trace(desk: &mut crate::desk::Desk, events: &[Value], provider: &str, model: &str, keep_text: bool) {
    for event in events {
        let at = event["at"].as_str();
        if event["type"] == "tool-start" {
            desk.record_at("tool", event["name"].as_str().unwrap_or("tool"), "started", at);
        }
        if event["type"] == "tool-end" {
            desk.record_at("tool", event["name"].as_str().unwrap_or("tool"), &kept(event["output"].as_str().unwrap_or(""), keep_text), at);
        }
        if event["type"] == "turn-stop" {
            let (title, detail) = stop_entry(event, provider, model);
            desk.record_at("stop", &title, &detail, at);
        }
    }
}

/// يحمي سجل الدور من الضياع: إلغاء المهمة يُسقط مستقبل الدورة قبل `audit_turn`
/// فلا يبقى لها أثر. عند الإسقاط يُكتب ما جرى + «cancelled».
pub(crate) struct TurnAudit {
    desk: Arc<tokio::sync::Mutex<crate::desk::Desk>>,
    trace: Arc<std::sync::Mutex<Vec<Value>>>,
    provider: String,
    model: String,
    keep_text: bool,
    finished: bool,
}

impl TurnAudit {
    pub(crate) fn new(desk: Arc<tokio::sync::Mutex<crate::desk::Desk>>, trace: Arc<std::sync::Mutex<Vec<Value>>>, provider: &str, model: &str, keep_text: bool) -> Self {
        Self { desk, trace, provider: provider.into(), model: model.into(), keep_text, finished: false }
    }

    /// كُتب السجل بالمسار العادي.
    pub(crate) fn finish(mut self) {
        self.finished = true;
    }
}

impl Drop for TurnAudit {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let events = self.trace.lock().map(|e| e.clone()).unwrap_or_default();
        // متزامن حين يكون السجل حراً: لا يعتمد على بقاء وقت التشغيل بعد الإسقاط
        if let Ok(mut desk) = self.desk.try_lock() {
            write_cancelled(&mut desk, &events, &self.provider, &self.model, self.keep_text);
            return;
        }
        let (desk, provider, model, keep_text) = (self.desk.clone(), self.provider.clone(), self.model.clone(), self.keep_text);
        let write = async move {
            let mut desk = desk.lock().await;
            write_cancelled(&mut desk, &events, &provider, &model, keep_text);
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(write);
        }
    }
}

fn write_cancelled(desk: &mut crate::desk::Desk, events: &[Value], provider: &str, model: &str, keep_text: bool) {
    write_trace(desk, events, provider, model, keep_text);
    desk.record("stop", "cancelled", &format!("{provider}/{model} · stopped before it finished · {} event(s) recorded", events.len()));
    let _ = desk.save();
}

/// يختم الحدث بوقت وقوعه.
pub(crate) fn stamped(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.insert("at".into(), Value::String(chrono::Local::now().to_rfc3339()));
    }
    value
}

pub fn stop_entry(event: &Value, provider: &str, model: &str) -> (String, String) {
    let reason = event["reason"].as_str().unwrap_or("unknown");
    let steps = event["steps"].as_u64().unwrap_or(0);
    let flag = if event["needsInvestigation"].as_bool().unwrap_or(true) { "⚠ " } else { "" };
    let title = format!("{flag}{reason} · {steps} step(s)");
    let detail = format!(
        "{provider}/{model} · tools {} · failed {} · denied {}",
        event["toolCalls"].as_u64().unwrap_or(0),
        event["toolErrors"].as_u64().unwrap_or(0),
        event["denied"].as_u64().unwrap_or(0)
    );
    (title, detail)
}

#[cfg(test)]
mod stop_entry_tests {
    #[test]
    fn flags_suspicious_stops() {
        let (title, detail) = super::stop_entry(&serde_json::json!({"reason": "limit", "steps": 24, "toolCalls": 9, "toolErrors": 2, "denied": 0, "needsInvestigation": true}), "cli-codex", "gpt");
        assert_eq!(title, "⚠ limit · 24 step(s)");
        assert_eq!(detail, "cli-codex/gpt · tools 9 · failed 2 · denied 0");
        let (title, _) = super::stop_entry(&serde_json::json!({"reason": "normal", "steps": 2, "needsInvestigation": false}), "p", "m");
        assert_eq!(title, "normal · 2 step(s)");
    }
}


#[cfg(test)]
mod audit_tests {
    use super::*;

    /// الدورة الملغاة تترك أثرها في السجل.
    #[tokio::test]
    async fn a_dropped_turn_still_lands_in_the_audit_with_real_step_times() {
        let dir = std::env::temp_dir().join(format!("netron_audit_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let desk = Arc::new(tokio::sync::Mutex::new(crate::desk::Desk::open(&dir)));
        let trace = Arc::new(std::sync::Mutex::new(vec![
            json!({ "type": "tool-start", "name": "computer", "at": "2024-01-02T04:20:00+03:00" }),
            json!({ "type": "tool-end", "name": "computer", "output": "Pressed ENTER", "at": "2024-01-02T04:20:07+03:00" }),
        ]));
        drop(TurnAudit::new(desk.clone(), trace, "p", "m", true));
        let audit = serde_json::to_value(&desk.lock().await.audit).unwrap();
        let rows = audit.as_array().unwrap();
        assert_eq!(rows[0]["title"], "cancelled");
        assert!(rows.iter().any(|r| r["at"] == "2024-01-02T04:20:07+03:00"), "كل خطوة بوقتها");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stamped_events_carry_time() {
        assert!(stamped(json!({"type": "x"}))["at"].as_str().is_some());
    }
}
