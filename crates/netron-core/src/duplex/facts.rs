//! حقائق مقاسة عن NETRON تُحقن في تعليمات طبقة الصوت.
//! السبب: بلا حقائق يرتجل Gemini Live عن المعمارية والأدوات والذاكرة
//! والنماذج («لا سجل ثابت للأدوات»، «كلها مختبرة وتعمل»، «لا يعمل دون اتصال») .
//! هنا تُبنى الأرقام من الكود والإعدادات والسجل لحظة بدء الجلسة، مع تصنيف صريح:
//! منفّذ في الكود / مُثبت بالسجل / غير مُتحقق.

/// لقطة واحدة؛ كل حقل مصدره الكود أو الإعدادات أو سجل التدقيق، لا تقدير.
#[derive(Debug, Clone, Default)]
pub struct SystemFacts {
    /// أسماء أدوات الوكيل المسجلة فعلاً (`tools::definitions`).
    pub tools: Vec<String>,
    pub skills_total: usize,
    pub skills_active: usize,
    pub memory_entries: usize,
    pub memory_enabled: bool,
    pub swarm_enabled: bool,
    pub swarm_max_concurrent: u32,
    pub swarm_worker_steps: u32,
    pub swarm_stall_secs: u64,
    pub max_steps: u32,
    /// «مزوّد / نموذج» لعقل المهام إن كان جاهزاً.
    pub task_brain: Option<String>,
    /// المزوّد النشط للمحادثة النصية.
    pub active_provider: String,
    pub voice_model: String,
    /// عناوين النماذج المحلية المضبوطة (لم يُفحص اتصالها).
    pub local_endpoints: Vec<String>,
    /// دورات الوكيل المسجلة (سطور `stop`) وما انتهى منها طبيعياً وما عُلّم ⚠.
    pub turns_logged: usize,
    pub turns_normal: usize,
    pub turns_flagged: usize,
    /// استدعاءات الأدوات المسجلة في تلك الدورات.
    pub tool_calls_logged: u64,
    pub tool_failures_logged: u64,
}

impl SystemFacts {
    /// يقرأ سطور «لماذا توقف الوكيل» من السجل (العنوان `[⚠ ]reason · N step(s)`،
    /// التفصيل `provider/model · tools N · failed N · denied N`).
    pub fn count_turns(&mut self, stops: &[(String, String)]) {
        for (title, detail) in stops {
            self.turns_logged += 1;
            if title.starts_with('⚠') {
                self.turns_flagged += 1;
            } else if title.starts_with("normal") {
                self.turns_normal += 1;
            }
            self.tool_calls_logged += number_after(detail, "tools ");
            self.tool_failures_logged += number_after(detail, "failed ");
        }
    }
}

fn number_after(text: &str, key: &str) -> u64 {
    text.split(key).nth(1).and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// قسم التعليمات: الحقائق + قواعد الإجابة عن NETRON نفسه.
pub fn render(f: &SystemFacts) -> String {
    let brain = f.task_brain.clone().unwrap_or_else(|| "not configured (tasks cannot run)".into());
    let local = if f.local_endpoints.is_empty() { "none configured".to_string() } else { f.local_endpoints.join(", ") };
    let swarm_cap = if f.swarm_max_concurrent == 0 { "hard cap 1000".to_string() } else { f.swarm_max_concurrent.to_string() };
    let stall = if f.swarm_stall_secs == 0 { "off".to_string() } else { format!("{} s", f.swarm_stall_secs) };
    format!(
        "# Verified facts about NETRON (measured from code, settings and logs when this session started)
- Agent tools registered in code: {count} — {names}. Count only these as tools. Tools can be denied or require approval per the user's tool policy; a registered tool is \"implemented\", not automatically \"verified\".
- Skills: {skills_total} installed, {skills_active} active (Markdown expert instruction packs from the skills folders, including any installed skill libraries, and the project's .netron/skills or .claude/skills). The task brain finds them with the skill tool (search, then load) on demand; they are not all read at once. NETRON cannot train new tools by itself; new tools are added by developers in code.
- Agents: one root task agent (max {max_steps} steps per turn). It may spawn parallel swarm workers: swarm {swarm_on}, up to {swarm_cap} live workers, {worker_steps} steps each, stall watchdog {stall}. Workers cannot spawn workers; they report to the root, message peers and share findings on a board; the root awaits, steers or stops them. There are no permanently named specialist agents. When a worker fails or stalls it is reported to the root, which decides what to do; there is no automatic reassignment.
- Voice layer: {voice} (Google, cloud; needs internet). Task brain at session start: {brain} (it can change during the session; the current one is taskBrainNow in task_status). Active text-chat provider at session start: {active}. Local model endpoints configured (reachability not checked now): {local}. NETRON supports local providers (Ollama, LM Studio, llama.cpp server) and cloud/CLI providers (Claude Code, Codex, OpenAI-compatible); the task agent can run fully offline only when its provider is local — the live voice layer itself cannot.
- Model choice: one model per role chosen by the user in Settings (voice, task brain, chat routing). No automatic multi-model voting. If a provider fails, the task fails with its error; there is no silent switch to another model.
- Memory: {mem_on}, {memory} stored facts in a local JSON file (memory.json) with user/project scopes, source (user or agent) and supersede/replace for corrected facts; retrieval is keyword scoring with Arabic normalization, NOT a vector database or embeddings. Conversations are saved locally and survive restarts; long ones are compacted into a summary. Model weights are never updated: improvement comes from memory, skills and settings only.
- Safety: per-tool policy (allow / ask / deny), approval cards for risky actions, shell blast-radius check (catastrophic commands always denied), email reading is read-only and sending an email needs the user's approval.
- Execution log: {turns} agent turns recorded, {normal} ended normally, {flagged} flagged for investigation; {calls} tool calls, {fails} failed. These are the only measured success numbers you have.
- Not measured: tokens per second, GPU memory, latency benchmarks. Say they were not measured instead of giving numbers.

# Questions about NETRON itself
Answer architecture, agents, tools, skills, memory, models, performance and security questions ONLY from the facts above, with the exact numbers. For each capability say which level it is: implemented in code, verified by the execution log or by a task in this conversation, or not verified. Never say \"fully operational\" or \"successfully tested\" without such evidence. If a fact is missing, say you do not have it. When the user asks for proof or a demonstration, delegate a real task and report the actual result, the tool the result names, and the measured duration from the task note; never claim success before that note arrives.",
        count = f.tools.len(),
        names = f.tools.join(", "),
        skills_total = f.skills_total,
        skills_active = f.skills_active,
        max_steps = f.max_steps,
        swarm_on = if f.swarm_enabled { "enabled" } else { "disabled" },
        worker_steps = f.swarm_worker_steps,
        voice = f.voice_model,
        active = if f.active_provider.is_empty() { "none" } else { f.active_provider.as_str() },
        mem_on = if f.memory_enabled { "enabled" } else { "disabled" },
        memory = f.memory_entries,
        turns = f.turns_logged,
        normal = f.turns_normal,
        flagged = f.turns_flagged,
        calls = f.tool_calls_logged,
        fails = f.tool_failures_logged,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> SystemFacts {
        SystemFacts {
            tools: vec!["read_file".into(), "open_url".into(), "swarm".into()],
            skills_total: 4,
            skills_active: 1,
            memory_entries: 17,
            memory_enabled: true,
            swarm_enabled: true,
            swarm_max_concurrent: 32,
            swarm_worker_steps: 12,
            swarm_stall_secs: 600,
            max_steps: 24,
            task_brain: Some("cli-codex / gpt-6-sol".into()),
            active_provider: "cli-codex".into(),
            voice_model: "gemini-3.8-live".into(),
            local_endpoints: vec!["llama.cpp http://127.0.0.1:8080".into()],
            ..Default::default()
        }
    }

    #[test]
    fn gives_exact_counts_instead_of_vague_claims() {
        let p = render(&facts());
        // كان يقول «لا سجل ثابت للأدوات»
        assert!(p.contains("Agent tools registered in code: 3 — read_file, open_url, swarm"));
        assert!(p.contains("Skills: 4 installed, 1 active"));
        assert!(p.contains("17 stored facts"));
        assert!(p.contains("up to 32 live workers"));
    }

    #[test]
    fn forbids_unproven_operational_claims_and_unmeasured_numbers() {
        let p = render(&facts());
        assert!(p.contains("Never say \"fully operational\" or \"successfully tested\" without such evidence"));
        assert!(p.contains("tokens per second") && p.contains("not measured"));
        assert!(p.contains("measured duration"));
    }

    #[test]
    fn separates_cloud_voice_from_possibly_local_task_agent() {
        let p = render(&facts());
        // كان يقول إن النظام كله لا يعمل دون اتصال
        assert!(p.contains("cloud; needs internet"));
        assert!(p.contains("fully offline only when its provider is local"));
        assert!(p.contains("llama.cpp http://127.0.0.1:8080"));
    }

    #[test]
    fn memory_is_described_as_it_really_is() {
        let p = render(&facts());
        assert!(p.contains("NOT a vector database"));
        assert!(p.contains("Model weights are never updated"));
    }

    #[test]
    fn counts_logged_turns_from_stop_entries() {
        let mut f = facts();
        f.count_turns(&[
            ("normal · 2 step(s)".into(), "cli-codex/gpt · tools 3 · failed 0 · denied 0".into()),
            ("⚠ limit · 24 step(s)".into(), "cli-codex/gpt · tools 9 · failed 2 · denied 1".into()),
        ]);
        assert_eq!((f.turns_logged, f.turns_normal, f.turns_flagged), (2, 1, 1));
        assert_eq!((f.tool_calls_logged, f.tool_failures_logged), (12, 2));
        assert!(render(&f).contains("2 agent turns recorded, 1 ended normally, 1 flagged"));
    }

    #[test]
    fn missing_brain_is_stated() {
        let mut f = facts();
        f.task_brain = None;
        assert!(render(&f).contains("not configured (tasks cannot run)"));
    }
}
