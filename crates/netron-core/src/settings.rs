/**
 * إعدادات نترون على القرص. الشكل يطابق واجهة العرض.
 */
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WidgetLayout {
    pub id: String,
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RouteChoice {
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct NetronSettings {
    pub general: General,
    pub appearance: Appearance,
    pub voice: Voice,
    /// المحادثة الحية (Duplex): محرك الصوت وخياراته.
    pub live: LiveVoice,
    pub wake: Wake,
    pub providers: Providers,
    pub agents: Agents,
    pub memory: MemoryCfg,
    pub integrations: Integrations,
    pub privacy: Privacy,
    /// خطّافات دورة الحياة (معطّلة افتراضياً).
    pub hooks: crate::hooks::HookSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct General {
    pub assistant_name: String,
    pub user_name: String,
    pub user_title: String,
    pub weather_place: String,
    pub address_mode: String,
    pub formality: String,
    pub persona: String,
    pub language: String,
    /// لغات الرد المسموحة (رموز قصيرة: ar, en, ...). الأولى هي الافتراضية.
    pub reply_languages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    pub theme: String,
    pub accent: String,
    pub accent2: String,
    pub bloom: f64,
    pub scanlines: bool,
    pub particles: bool,
    pub reduced_motion: bool,
    pub layout: Vec<WidgetLayout>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Voice {
    pub language: String,
    pub gender: String,
    pub tts_engine: String,
    pub edge_voice: String,
    /// معرّف صوت ElevenLabs (من «أصواتي» أو مكتبة الأصوات).
    pub eleven_voice_id: String,
    /// eleven_flash_v2_5 (أسرع، 32 لغة) أو eleven_multilingual_v2 (أعلى جودة).
    pub eleven_model: String,
    pub rate: f64,
    pub pitch: f64,
    pub stt_engine: String,
    pub whisper_command: String,
    pub piper_command: String,
    /// صوت OpenAI (gpt-4o-mini-tts): ash، ballad، coral، echo، sage، verse، onyx…
    pub openai_voice: String,
    /// نبرة الشخصية تُرسل كتعليمات لمحرك OpenAI.
    pub voice_style: String,
}

/// إعدادات المحادثة الحية (Gemini Live) وعقل المهام الذي ينفذ ما يفوّضه.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveVoice {
    pub gemini_model: String,
    pub gemini_voice: String,
    /// عقل المهام: none | claude-cli | codex-cli | hermes | provider | route
    pub task_brain: String,
    /// عند task_brain = route: المزوّد والنموذج اللذان ينفذان المهام (مستقلان عن الصوت وعن المحادثة).
    pub task_route: RouteChoice,
}

impl Default for LiveVoice {
    fn default() -> Self {
        Self {
            gemini_model: "gemini-3.1-flash-live-preview".into(),
            gemini_voice: "Charon".into(),
            task_brain: "none".into(),
            task_route: RouteChoice::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wake {
    pub wake_word: bool,
    pub extra_phrases: Vec<String>,
    pub double_clap: bool,
    pub hotkey: String,
    pub push_to_talk: bool,
    pub clap_sensitivity: f64,
    pub autostart: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Providers {
    pub active: RouteChoice,
    pub routing: HashMap<String, RouteChoice>,
    pub ollama_url: String,
    pub lm_studio_url: String,
    pub nous_base_url: String,
    pub compatible_base_url: String,
    pub compatible_name: String,
    pub llama_url: String,
    pub scan_lan: bool,
    /// نافذة سياق النموذج بالرموز يدوياً (0 = تلقائي: يُسأل Ollama وإلا قيم افتراضية لكل مزوّد).
    pub context_window: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Agents {
    pub max_steps: u32,
    pub temperature: f64,
    pub tool_policy: HashMap<String, String>,
    pub allow_dangerous_shell: bool,
    pub workspace_only: bool,
    pub swarm_enabled: bool,
    /// أقصى عدد عمّال أحياء في السرب الواحد (0 = السقف المطلق 1000 فقط).
    pub swarm_max_concurrent: u32,
    /// حد خطوات كل عامل.
    pub swarm_worker_steps: u32,
    /// عامل بلا نشاط لهذه المدة يُعلَّم متعطلاً (0 = معطّل).
    pub swarm_stall_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MemoryCfg {
    pub enabled: bool,
    pub auto_inject: bool,
    pub max_injected: u32,
    pub use_model_judge: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Integrations {
    pub telegram_enabled: bool,
    pub telegram_allowed_user_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Privacy {
    pub store_transcripts: bool,
    #[serde(default = "guarded_mode")]
    pub mode: String,
}

fn guarded_mode() -> String {
    "guarded".into()
}

impl Default for General {
    fn default() -> Self {
        Self {
            assistant_name: "NETRON".into(),
            user_name: String::new(),
            user_title: String::new(),
            weather_place: String::new(),
            address_mode: "name".into(),
            formality: "professional".into(),
            persona: "Calm, precise, and quietly confident. Speak like a chief engineer who already checked the numbers.".into(),
            language: "en".into(),
            reply_languages: vec!["ar".into(), "en".into()],
        }
    }
}

pub fn default_layout() -> Vec<WidgetLayout> {
    vec![
        w("actions", true, 0.0, 0.0, 1.0, 1.0),
        w("providers", true, 0.0, 1.0, 1.0, 1.0),
        w("voiceLog", true, 0.0, 2.0, 1.0, 1.0),
        w("halt", true, 0.0, 3.0, 1.0, 1.0),
        w("hero", true, 1.0, 0.0, 1.0, 1.0),
        w("tasks", true, 1.0, 1.0, 1.0, 1.0),
        w("operations", true, 1.0, 2.0, 1.0, 1.0),
        w("approvals", true, 1.0, 3.0, 1.0, 1.0),
        w("activity", true, 1.0, 4.0, 1.0, 1.0),
        w("overview", true, 2.0, 0.0, 1.0, 1.0),
        w("links", true, 2.0, 1.0, 1.0, 1.0),
        w("schedule", true, 2.0, 2.0, 1.0, 1.0),
        w("alerts", true, 2.0, 3.0, 1.0, 1.0),
    ]
}

fn w(id: &str, visible: bool, x: f64, y: f64, width: f64, height: f64) -> WidgetLayout {
    WidgetLayout { id: id.into(), visible, x, y, w: width, h: height }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "jarvis".into(),
            accent: "#3ee0ff".into(),
            accent2: "#ff7a18".into(),
            bloom: 1.15,
            scanlines: true,
            particles: true,
            reduced_motion: false,
            layout: default_layout(),
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            language: "en-GB".into(),
            gender: "male".into(),
            tts_engine: "edge".into(),
            edge_voice: String::new(),
            eleven_voice_id: String::new(),
            eleven_model: "eleven_flash_v2_5".into(),
            rate: 1.0,
            pitch: 0.0,
            stt_engine: "whisper".into(),
            whisper_command: "whisper".into(),
            piper_command: "piper".into(),
            openai_voice: "ash".into(),
            voice_style: "Calm, confident, warm AI assistant. Measured pace, crisp diction, subtle dry wit.".into(),
        }
    }
}

impl Default for Wake {
    fn default() -> Self {
        Self {
            wake_word: true,
            extra_phrases: Vec::new(),
            double_clap: true,
            hotkey: "Ctrl+Shift+Space".into(),
            push_to_talk: true,
            clap_sensitivity: 0.55,
            autostart: false,
        }
    }
}

impl Default for Providers {
    fn default() -> Self {
        Self {
            active: RouteChoice::default(),
            routing: HashMap::new(),
            ollama_url: "http://127.0.0.1:11434".into(),
            lm_studio_url: "http://127.0.0.1:1234/v1".into(),
            nous_base_url: "https://inference-api.nousresearch.com/v1".into(),
            compatible_base_url: String::new(),
            compatible_name: "Compatible".into(),
            llama_url: "http://127.0.0.1:8080/v1".into(),
            scan_lan: false,
            context_window: 0,
        }
    }
}

impl Default for Agents {
    fn default() -> Self {
        Self {
            max_steps: 16,
            temperature: 0.4,
            tool_policy: HashMap::new(),
            allow_dangerous_shell: false,
            workspace_only: false,
            swarm_enabled: true,
            swarm_max_concurrent: 32,
            swarm_worker_steps: 12,
            swarm_stall_secs: 600,
        }
    }
}

impl Default for MemoryCfg {
    fn default() -> Self {
        Self { enabled: true, auto_inject: true, max_injected: 5, use_model_judge: false }
    }
}

impl Default for Privacy {
    fn default() -> Self {
        Self { store_transcripts: true, mode: "guarded".into() }
    }
}

impl NetronSettings {
    pub fn load(path: &Path) -> Self {
        let value: Value = crate::fsx::load_json(path);
        if value.is_null() {
            return Self::default();
        }
        match checked_merge(&value) {
            Ok(settings) => settings,
            Err(why) => {
                // حقل واحد خاطئ لا يُسقط الباقي (وضع الخصوصية، سياسات الأدوات، الخطّافات)
                crate::fsx::set_aside(path, &why, false);
                merge_with_defaults(&value)
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        crate::fsx::write_atomic(path, &bytes)
    }

    pub fn assistant_name(&self) -> &str {
        let name = self.general.assistant_name.trim();
        if name.is_empty() { "NETRON" } else { name }
    }
}

/// يدمج ملفاً ناقصاً فوق القيم الافتراضية حتى لا تسقط الحقول الجديدة. الحقل غير الصالح وحده يعود لقيمته الافتراضية.
pub fn merge_with_defaults(partial: &Value) -> NetronSettings {
    if let Ok(settings) = checked_merge(partial) {
        return settings;
    }
    let mut good = serde_json::to_value(NetronSettings::default()).unwrap_or(Value::Null);
    adopt_valid(&mut good, partial, &mut Vec::new());
    serde_json::from_value(good).unwrap_or_default()
}

/// الدمج الصارم: خطأ صريح لأي قيمة بنوع خاطئ أو خارج المسموح.
pub fn checked_merge(partial: &Value) -> Result<NetronSettings, String> {
    if !partial.is_object() {
        return Err("Settings must be an object.".into());
    }
    let mut base = serde_json::to_value(NetronSettings::default()).map_err(|err| err.to_string())?;
    deep_merge(&mut base, partial);
    let settings: NetronSettings = serde_json::from_value(base).map_err(|err| format!("Invalid settings: {err}"))?;
    if !matches!(settings.privacy.mode.as_str(), "guarded" | "strict" | "relaxed") {
        return Err(format!("Invalid settings: unknown privacy mode \"{}\".", settings.privacy.mode));
    }
    if let Some((tool, value)) = settings.agents.tool_policy.iter().find(|(_, v)| !matches!(v.as_str(), "allow" | "ask" | "deny" | "default" | "")) {
        return Err(format!("Invalid settings: unknown policy \"{value}\" for {tool}."));
    }
    Ok(settings)
}

/// يعتمد من `patch` كل قيمة تبقى الإعدادات معها صالحة، قيمةً قيمة.
fn adopt_valid(good: &mut Value, patch: &Value, path: &mut Vec<String>) {
    let Value::Object(src) = patch else { return };
    for (key, value) in src.iter().filter(|(_, v)| !v.is_null()) {
        path.push(key.clone());
        let mut single = value.clone();
        for name in path.iter().rev() {
            single = Value::Object([(name.clone(), single)].into_iter().collect());
        }
        let mut candidate = good.clone();
        deep_merge(&mut candidate, &single);
        if checked_merge(&candidate).is_ok() {
            *good = candidate;
        } else {
            adopt_valid(good, value, path);
        }
        path.pop();
    }
}

fn deep_merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(dst), Value::Object(src)) => {
            for (key, value) in src {
                if value.is_null() {
                    continue;
                }
                if let Some(slot) = dst.get_mut(key) {
                    if slot.is_object() && value.is_object() {
                        deep_merge(slot, value);
                    } else {
                        *slot = value.clone();
                    }
                } else {
                    dst.insert(key.clone(), value.clone());
                }
            }
        }
        (dst, src) => *dst = src.clone(),
    }
}

/// اللغات الصوتية المدعومة: (الرمز، الاسم بالإنجليزية للنموذج).
pub const VOICE_LANGUAGES: &[(&str, &str)] = &[
    ("ar-SA", "Arabic (Saudi)"),
    ("en-US", "English (US)"),
    ("en-GB", "English (UK)"),
    ("de-DE", "German"),
    ("fr-FR", "French"),
    ("es-ES", "Spanish"),
    ("it-IT", "Italian"),
    ("nl-NL", "Dutch"),
    ("zh-CN", "Chinese (Mandarin)"),
    ("ja-JP", "Japanese"),
    ("ko-KR", "Korean"),
];

/// اسم لغة الرد كما يُقال للنموذج؛ رمز غير معروف يعود كما هو.
/// اسم حساب مفتاح الصوت المنفصل لخدمة («gemini» ← «gemini-voice»).
pub fn voice_account(service: &str) -> String {
    format!("{service}-voice")
}

impl NetronSettings {
    /// من ينفذ المهام المفوَّضة من الصوت. None = لا عقل مهام مضبوط.
    /// كان هذا الإعداد يُتجاهل: الصوت الحي يستخدم مزوّد المحادثة دائماً مهما اختار المستخدم.
    pub fn task_brain_route(&self) -> Option<RouteChoice> {
        let active = &self.providers.active;
        let route = |provider: &str, model: &str| Some(RouteChoice { provider_id: provider.into(), model: model.into() });
        match self.live.task_brain.as_str() {
            "claude-cli" => route("cli-claude", if active.provider_id == "cli-claude" { &active.model } else { "" }),
            "codex-cli" => route("cli-codex", if active.provider_id == "cli-codex" { &active.model } else { "" }),
            "hermes" => route("cli-hermes", ""),
            "provider" if !active.provider_id.is_empty() && active.provider_id != "reflex" => Some(active.clone()),
            "route" if !self.live.task_route.provider_id.is_empty() => Some(self.live.task_route.clone()),
            _ => None,
        }
    }

    /// لغات الرد الفعلية بعد التنظيف.
    pub fn reply_languages(&self) -> Vec<String> {
        crate::language::effective(&self.general.reply_languages, &self.voice.language)
    }
}

pub fn language_name(code: &str) -> &str {
    VOICE_LANGUAGES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .or_else(|| VOICE_LANGUAGES.iter().find(|(c, _)| c.split('-').next() == code.split('-').next()))
        .map(|(_, name)| *name)
        .unwrap_or(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_provider_brain_follows_whatever_model_the_models_page_chose() {
        let mut s = NetronSettings::default();
        s.live.task_brain = "provider".into();
        for (p, m) in [("gemini", "gemini-3.5-flash-lite"), ("groq", "llama-4"), ("ollama", "qwen3:4b"), ("llamacpp", "bonsai"), ("cli-claude", ""), ("anthropic", "claude-x"), ("openrouter", "a/b")] {
            s.providers.active = RouteChoice { provider_id: p.into(), model: m.into() };
            assert_eq!(s.task_brain_route(), Some(s.providers.active.clone()), "{p}");
        }
        s.providers.active = RouteChoice { provider_id: "reflex".into(), model: String::new() };
        assert_eq!(s.task_brain_route(), None);
        assert!(crate::providers::needs_key("gemini") && !crate::providers::needs_key("ollama") && !crate::providers::needs_key("cli-claude"));
    }

    #[test]
    fn the_task_brain_is_independent_of_the_voice_and_the_chat_provider() {
        let mut s = NetronSettings::default();
        s.providers.active = RouteChoice { provider_id: "cli-codex".into(), model: "gpt-6-luna".into() };
        assert_eq!(s.task_brain_route(), None, "none = no task brain");
        s.live.task_brain = "claude-cli".into();
        // المستخدم اختار Claude للمهام بينما المحادثة على Codex: Claude هو من ينفذ
        assert_eq!(s.task_brain_route().unwrap().provider_id, "cli-claude");
        s.live.task_brain = "codex-cli".into();
        assert_eq!(s.task_brain_route().unwrap(), RouteChoice { provider_id: "cli-codex".into(), model: "gpt-6-luna".into() });
        s.live.task_brain = "route".into();
        assert_eq!(s.task_brain_route(), None, "empty route is not configured");
        s.live.task_route = RouteChoice { provider_id: "gemini".into(), model: "gemini-3-pro".into() };
        assert_eq!(s.task_brain_route().unwrap().model, "gemini-3-pro");
        assert_eq!(voice_account("gemini"), "gemini-voice");
    }

    #[test]
    fn old_settings_without_live_get_defaults() {
        let parsed: NetronSettings = serde_json::from_str(r#"{"general":{"assistantName":"NETRON"}}"#).unwrap();
        assert_eq!(parsed.live, LiveVoice::default());
        assert_eq!(parsed.live.task_brain, "none");
    }

    /// حقول محذوفة (محرك محلي، صمت النهاية...) في ملف إعدادات قديم لا تكسر القراءة.
    #[test]
    fn old_live_fields_are_ignored() {
        let parsed: NetronSettings = serde_json::from_str(r#"{"live":{"engine":"local","endSilenceMs":640,"localVoiceUrl":"http://127.0.0.1:8081","geminiVoice":"Puck"}}"#).unwrap();
        assert_eq!(parsed.live.gemini_voice, "Puck");
    }

    #[test]
    fn live_roundtrips_in_camel_case() {
        let mut settings = NetronSettings::default();
        settings.live.gemini_voice = "Puck".into();
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(json["live"]["geminiVoice"], "Puck");
        let back: NetronSettings = serde_json::from_value(json).unwrap();
        assert_eq!(back.live.gemini_voice, "Puck");
    }

    #[test]
    fn keeps_a_renamed_assistant_and_fills_the_rest() {
        let raw = serde_json::json!({ "general": { "assistantName": "سدرة", "language": "ar" } });
        let settings = merge_with_defaults(&raw);
        assert_eq!(settings.general.assistant_name, "سدرة");
        assert_eq!(settings.general.language, "ar");
        assert_eq!(settings.voice.language, "en-GB");
        assert_eq!(language_name("ko-KR"), "Korean");
        assert_eq!(language_name("ar"), "Arabic (Saudi)");
        assert_eq!(language_name("xx-YY"), "xx-YY");
        assert_eq!(settings.appearance.layout.len(), default_layout().len());
        assert!(!settings.wake.autostart);
    }

    /// قيمة واحدة بنوع خاطئ كانت تعيد كل الإعدادات لقيمها الافتراضية: الوضع الصارم وسياسات المنع والخطّافات تضيع بصمت.
    #[test]
    fn one_bad_value_never_resets_the_security_settings() {
        let raw = serde_json::json!({
            "privacy": { "mode": "strict" },
            "hooks": { "preTool": "guard.exe" },
            "agents": { "toolPolicy": { "shell": "deny" }, "maxSteps": 2.5 },
        });
        assert!(checked_merge(&raw).unwrap_err().contains("Invalid settings"));
        let settings = merge_with_defaults(&raw);
        assert_eq!((settings.privacy.mode.as_str(), settings.hooks.pre_tool.as_str()), ("strict", "guard.exe"));
        assert_eq!(settings.agents.tool_policy.get("shell").map(String::as_str), Some("deny"));
        assert_eq!(settings.agents.max_steps, Agents::default().max_steps);
        assert!(checked_merge(&serde_json::json!({ "privacy": { "mode": "off" } })).is_err());
        assert!(checked_merge(&serde_json::json!([])).is_err());
    }

    #[test]
    fn a_damaged_settings_file_is_kept_before_it_can_be_overwritten() {
        let dir = std::env::temp_dir().join(format!("netron-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"privacy":{"mode":"strict"},"agents":{"maxSteps":"many"}}"#).unwrap();
        assert_eq!(NetronSettings::load(&path).privacy.mode, "strict");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "a copy of the damaged file is kept");
        let _ = std::fs::remove_dir_all(dir);
    }
}
