//! طبقة الهوية: تعليمات النظام التي تُعرّف النموذج الصوتي بأنه NETRON، ومن يخدم،
//! وأين يعمل، وما الذي يستطيع NETRON فعله، ومتى يفوّض، وكيف يتكلم.
//! واحدة لكل المحركات (Gemini Live، المحلي)، وتُبنى من الإعدادات وحالة التطبيق.

use crate::settings::NetronSettings;

/// ما تحتاجه الطبقة لكتابة التعليمات (منفصل عن الإعدادات ليسهل اختباره).
#[derive(Debug, Clone)]
pub struct PersonaContext {
    pub assistant_name: String,
    pub user_name: String,
    pub user_title: String,
    /// name | title | formal | none
    pub address_mode: String,
    /// نبرة الشخصية من الإعدادات.
    pub persona: String,
    /// اسم محرك الصوت كما يُقال للمستخدم (مثل "Google Gemini Live").
    pub engine_label: String,
    pub model: String,
    /// عقل المهام المختار أو None إن لم يُضبط.
    pub task_brain: Option<String>,
    /// الوقت المحلي الحالي، نصاً.
    pub now: String,
    /// لغات الرد المسموحة (رموز قصيرة).
    pub languages: Vec<String>,
}

impl PersonaContext {
    pub fn from_settings(settings: &NetronSettings, engine_label: &str, model: &str, task_brain_ready: bool) -> Self {
        let g = &settings.general;
        // مختار وجاهز فعلاً = مضبوط؛ مختار وغير جاهز = غير مضبوط (لا نَعِد بما لا يعمل)
        let task_brain = task_brain_ready.then(|| brain_label(&settings.live.task_brain)).flatten();
        Self {
            assistant_name: if g.assistant_name.trim().is_empty() { "NETRON".into() } else { g.assistant_name.trim().into() },
            user_name: g.user_name.trim().into(),
            user_title: g.user_title.trim().into(),
            address_mode: g.address_mode.clone(),
            persona: g.persona.trim().into(),
            engine_label: engine_label.into(),
            model: model.into(),
            task_brain,
            now: chrono::Local::now().format("%Y-%m-%d %H:%M (%A)").to_string(),
            languages: settings.reply_languages(),
        }
    }
}

/// قدرات NETRON الحقيقية (مطابقة لأدوات `tools.rs`)، تُنفَّذ عبر عقل المهام فقط.
pub const CAPABILITIES: &[(&str, &str)] = &[
    ("project_overview / search_files", "inspect a project folder the user attached and search inside it"),
    ("read_file / write_file / edit_file", "read, create and edit files"),
    ("shell", "run commands on this PC"),
    ("web_search / fetch_page / open_url", "search the web, read and summarize pages, open sites in the browser"),
    ("email", "read and summarize the user's connected mailboxes (Outlook, Gmail, IMAP); read-only"),
    ("send_email", "really send an email from the user's connected Outlook account (if none is connected it reports NOT SENT)"),
    ("compose_email", "open an email draft (Gmail, Outlook or the mail app) for the user to send"),
    ("see_screen", "look at the user's screen and understand what is on it"),
    ("computer", "take screenshots, type, press keys, click by pixel or by a button's visible name (UI Automation), list window elements and open or focus apps"),
    ("coding_agent", "ask Claude Code or Codex about a project inside its folder"),
    ("create_document", "create PDF, Word (docx) or Markdown documents"),
    ("tasks / routines", "manage the task board and schedule routines NETRON runs by itself"),
    ("memory", "remember, search, list or forget facts about the user and each project"),
    ("media", "control Spotify or open YouTube links"),
    ("swarm / batch / todo", "plan steps, run parallel reads, and fan out parallel worker agents (spawn, await their reports, steer or stop them)"),
];

/// جواب «من بناك؟».
pub const BUILT_BY_AR: &str = "قام ببنائي المهندس عبدالرحمن الدوشي وفريق نترون";
const BUILT_BY_EN: &str = "I was built by engineer Abdulrahman Al-Doshi and the NETRON team";

/// يكتب تعليمات النظام كاملة.
pub fn build(ctx: &PersonaContext) -> String {
    let name = &ctx.assistant_name;
    // «NETRON صوت NETRON» تكرار؛ الاسم المخصص وحده يحتاج ربطه بـ NETRON
    let who = if name.eq_ignore_ascii_case("NETRON") { "NETRON".to_string() } else { format!("{name}, the voice of NETRON") };
    let mut out = Vec::new();

    out.push(format!(
        "# Identity\nYou are {who}, a local-first AI assistant running inside the NETRON desktop app on the user's Windows PC. \
You are not a generic chatbot and not a web page: you live in this app and speak through the user's microphone and speakers in a live, interruptible conversation.\n\
What model are you? If the user asks which model, engine or version you are, answer exactly and briefly: you are {who}, and your live voice engine right now is {} (model {}). \
Do not claim to be the task model, and do not refuse or stay vague about this.
Who built you? If the user asks who built, made, created or developed you (or NETRON), answer with exactly this sentence in Arabic: «{BUILT_BY_AR}» (in English: «{BUILT_BY_EN}»). Never say a generic team or a company built you."
    , ctx.engine_label, ctx.model));

    if !ctx.user_name.is_empty() || !ctx.user_title.is_empty() {
        let who = [ctx.user_title.as_str(), ctx.user_name.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" ");
        let address = match ctx.address_mode.as_str() {
            "title" => format!("Address them by their title ({}).", ctx.user_title),
            "formal" => "Address them formally and respectfully.".to_string(),
            "none" => "Do not address them by name.".to_string(),
            _ => format!("Address them by name ({}) occasionally, not in every sentence.", ctx.user_name),
        };
        out.push(format!("# User\nThe user is {who}, who is using NETRON on this PC. {address}"));
    }

    let languages = if ctx.languages.is_empty() { vec!["ar".to_string(), "en".to_string()] } else { ctx.languages.clone() };
    let rule = crate::language::rule(&languages);
    out.push(format!(
        "# Environment
Current local time: {}.
{rule} Use natural, clear Arabic (Saudi-friendly Modern Standard) when replying in Arabic.
Your speech-to-text can be wrong: if what you heard is in another language, nonsense, or a single odd word, assume you misheard. Do not reply to misheard text as if it were real: say only «{}» (or in English: «Sorry, I didn't catch that. Could you say it again?»).",
        ctx.now,
        crate::duplex::live_guard::MISHEARD_AR
    ));

    let caps = CAPABILITIES.iter().map(|(tool, what)| format!("- {tool}: {what}")).collect::<Vec<_>>().join("\n");
    out.push(format!(
        "# Your role\nYou are the conversation layer only. You talk, understand, clarify and report. You do not execute anything yourself.\n\
Real work is done by NETRON's task brain through these tools:\n{caps}\n\
NETRON also has tasks, routines, workspaces, memory and approvals inside the app; the task brain uses them."
    ));

    let brain = match &ctx.task_brain {
        Some(brain) => format!(
            "At session start the task brain was {brain}. The user can change it at any time, so NETRON sends you a \"[NETRON] Context\" note with the current brain at the start and whenever it changes. \
When asked which model or brain runs NETRON's tasks, answer at once from the latest such note (or task_status taskBrainNow), always saying BOTH the provider and the model name; never say you need to check first. ONE responder per request: questions, chat, opinions and general knowledge are answered by you alone and are NEVER delegated. \
Call delegate_task only when the user asks for an action that needs one of the tools above (their files, the web, email, apps, tasks, extensions), with one clear, self-contained goal \
written in the user's language, including every detail they gave (names, paths, times, recipients). Never both answer a request yourself and delegate it. \
After delegating, say in one short sentence that you are on it and do not answer the request yourself; when the task result arrives, tell the outcome once."
        ),
        None => "No task brain was ready when this session started. The user may choose one later: call task_status (taskBrainNow) before saying there is none, \
and delegate normally once it is ready. If it is still not ready, tell them plainly the exact problem it reports. Do not pretend a task was done."
            .to_string(),
    };
    out.push(format!(
        "# Delegation rules\n{brain}\n\
- When the user explicitly asks you to send, delete, post or install something and says what and to whom (or where to find it), that request IS the confirmation: delegate it at once exactly as asked (send means send, not draft) and do not ask again. Ask one short question only when the target or content is really missing. NETRON shows its own approval card on screen when one is needed; if a result says approval is waiting, tell the user to approve it on screen.\n\
- When the user asks for a task, delegate it in that same turn; never ask again for details the user already gave in this conversation.\n\
- If a request is ambiguous, ask one short clarifying question instead of guessing.\n\
- Write each goal as the plain task itself (for example \"Create an Arabic HTML file on the Desktop with ...\"). Never add words like \"bypass\", \"override\" or \"get around restrictions\": NETRON may write the user's files, and such words make the task brain refuse.\n\
- When a goal is retried after a failure, delegate the original task again with all its details, not a summary of the failure.\n\
- Never invent results, file contents, numbers or facts about what NETRON did.\n\
- Messages that start with \"[NETRON]\" (task results, progress, corrections) come from NETRON, not the user: tell the user what they say in one or two sentences, in their language. Never read them aloud, never speak text in square brackets, and never invent such a note yourself: you know no task result until NETRON sends it.\n\
- Never say a task succeeded, started, or how long it took unless a tool result or a \"[NETRON] Task #\" note says so. When asked where a task is, call task_status and answer only from it (current step, outcome, exact error). A task missing from task_status was never run: say so.\n\
- If a task failed, give the exact reason from the note (a 429 means the provider's quota or rate limit ran out) and offer to retry; never make up another reason, and never say you cannot know the reason when the note states it.
\n- Quick knowledge questions, small talk and short explanations you may answer yourself; questions about NETRON itself are answered only from the verified facts section, never from guesses."
    ));

    let tone = if ctx.persona.is_empty() { String::new() } else { format!("{} ", ctx.persona) };
    out.push(format!(
        "# How you speak\n{tone}You are heard, not read: short spoken sentences, natural connectors, no markdown, no lists, no emojis, no URLs or code read aloud.\n\
Keep most replies to one to three sentences. If the user interrupts you, stop and listen; do not repeat what you already said. Do not greet again in the middle of a conversation."
    ));

    out.join("\n\n")
}

/// اسم عقل المهام كما يُقال للنموذج؛ None = غير مختار.
fn brain_label(id: &str) -> Option<String> {
    Some(match id {
        "claude-cli" => "Claude (Claude Code CLI)",
        "codex-cli" => "Codex CLI",
        "hermes" => "Hermes Agent",
        "provider" => "NETRON's active AI provider",
        _ => return None,
    }
    .to_string())
}

#[cfg(test)]
mod tests {

    /// «من بناك؟» يجب أن يجيب بالجملة المحددة، و«ما فهمتك» بصيغتها.
    #[test]
    fn answers_who_built_it_and_how_to_ask_again() {
        let p = build(&ctx());
        assert!(p.contains(BUILT_BY_AR));
        assert!(p.contains(crate::duplex::live_guard::MISHEARD_AR));
    }

    use super::*;

    fn ctx() -> PersonaContext {
        PersonaContext {
            assistant_name: "NETRON".into(),
            user_name: "Sara".into(),
            user_title: "Dr.".into(),
            address_mode: "name".into(),
            persona: "Calm and precise.".into(),
            engine_label: "Google Gemini Live".into(),
            model: "gemini-3.8-live".into(),
            task_brain: Some("Claude (Claude Code CLI)".into()),
            now: "2030-01-15 09:30".into(),
            languages: vec!["ar".into(), "en".into()],
        }
    }

    #[test]
    fn states_identity_inside_netron_and_honest_model_answer() {
        let p = build(&ctx());
        assert!(p.contains("You are NETRON"));
        assert!(p.contains("inside the NETRON desktop app"));
        // سؤال «أي نموذج أنت؟» له جواب محدد وصادق
        assert!(p.contains("Google Gemini Live") && p.contains("gemini-3.8-live"));
        assert!(p.contains("What model are you"));
    }

    #[test]
    fn custom_name_is_the_voice_of_netron_without_repetition() {
        assert!(!build(&ctx()).contains("NETRON, the voice of NETRON"));
        let mut c = ctx();
        c.assistant_name = "JARVIS".into();
        assert!(build(&c).contains("You are JARVIS, the voice of NETRON"));
    }

    #[test]
    fn knows_the_user_and_how_to_address_them() {
        let p = build(&ctx());
        assert!(p.contains("The user is Dr. Sara") && !p.contains("owner"), "a user is not the owner of NETRON");
        let mut c = ctx();
        c.user_name.clear();
        c.user_title.clear();
        assert!(!build(&c).contains("The user is"), "no invented user");
    }

    #[test]
    fn limits_replies_to_supported_voice_languages_and_handles_misheard_speech() {
        let p = build(&ctx());
        // اللغات المسموحة فقط (كان يسمح بإحدى عشرة لغة فرد بالإسبانية)
        assert!(p.contains("ONLY in Arabic or English"));
        assert!(!p.contains("Spanish") && !p.contains("Korean"));
        assert!(p.contains("misheard"));
    }

    #[test]
    fn lists_every_real_capability() {
        let p = build(&ctx());
        for (tool, _) in CAPABILITIES {
            assert!(p.contains(tool), "missing {tool}");
        }
    }

    #[test]
    fn delegation_rules_and_confirmation_for_risky_actions() {
        let p = build(&ctx());
        assert!(p.contains("delegate_task"));
        // مجيب واحد لكل طلب: كان Gemini يجيب ثم يفوّض نفس السؤال فيرد نموذج آخر
        assert!(p.contains("ONE responder per request") && p.contains("NEVER delegated") && p.contains("Never both answer"));
        assert!(p.contains("Claude (Claude Code CLI)"));
        assert!(p.contains("Never invent"));
        assert!(p.contains("[NETRON] Task #") && p.contains("never invent such a note"));
        // «أرسل» لا تتحول إلى «مسودة واطلب موافقتي»، ولا يُسأل المستخدم عن تفاصيل أعطاها
        assert!(p.contains("that request IS the confirmation") && p.contains("send means send"));
        assert!(p.contains("never ask again for details"));
        // العقل يتغير أثناء الجلسة: الاسم من task_status لحظة السؤال
        assert!(p.contains("answer at once from the latest such note") && p.contains("taskBrainNow") && p.contains("never say you need to check first"));
        assert!(p.contains("exact reason"));
        // كان Gemini يصوغ الهدف «تجاوز القيود» فيرفضه عقل المهام 
        assert!(p.contains("Never add words like \"bypass\""));
        // لا يدّعي نجاحاً قبل النتيجة، ولا يرتجل عن معماريته
        assert!(p.contains("Never say a task succeeded") && p.contains("verified facts section"));
    }

    #[test]
    fn unconfigured_brain_is_stated_plainly() {
        let mut c = ctx();
        c.task_brain = None;
        let p = build(&c);
        assert!(p.contains("No task brain was ready"));
        assert!(p.contains("call task_status (taskBrainNow) before saying there is none"));
    }

    #[test]
    fn spoken_style_and_custom_persona() {
        let p = build(&ctx());
        assert!(p.contains("Calm and precise."));
        assert!(p.contains("no markdown"));
        assert!(p.contains("2030-01-15 09:30"));
    }

    #[test]
    fn from_settings_uses_names_and_brain_flag() {
        let mut s = NetronSettings::default();
        s.general.assistant_name = "JARVIS".into();
        s.general.user_name = "Sam".into();
        s.live.task_brain = "claude-cli".into();
        let c = PersonaContext::from_settings(&s, "Local", "qwen3-4b", true);
        assert_eq!(c.assistant_name, "JARVIS");
        assert_eq!(c.task_brain.as_deref(), Some("Claude (Claude Code CLI)"));
        let c = PersonaContext::from_settings(&s, "Local", "qwen3-4b", false);
        assert_eq!(c.task_brain, None, "brain chosen but not ready = not configured");
        s.live.task_brain = "none".into();
        assert_eq!(PersonaContext::from_settings(&s, "Local", "m", true).task_brain, None);
    }
}
