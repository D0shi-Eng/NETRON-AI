use super::*;

/// أداة حقيقية آمنة (قراءة مجلد الاختبار) بدل أداة «echo» غير موجودة كانت تُعد نجاحاً.
fn test_tool() -> ToolDef {
    crate::tools::definitions().into_iter().find(|t| t.name == "list_dir").expect("list_dir")
}
use crate::skills::SkillRegistry;
use crate::providers::{ChatResult, ToolCall};
use async_trait::async_trait;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Script {
    n: AtomicUsize,
}

#[async_trait]
impl Llm for Script {
    async fn complete(&self, _request: ChatRequest) -> Result<ChatResult, String> {
        let step = self.n.fetch_add(1, Ordering::SeqCst);
        if step == 0 {
            Ok(ChatResult { text: String::new(), tool_calls: vec![ToolCall { id: "c1".into(), name: "list_dir".into(), arguments: json!({"text":"ping"}), extra: None }], ..Default::default() })
        } else {
            Ok(ChatResult { text: "pong".into(), tool_calls: Vec::new(), ..Default::default() })
        }
    }
}

struct Yes;

#[async_trait]
impl crate::tools::Approver for Yes {
    async fn ask(&self, _: &str, _: crate::permissions::Risk, _: &str) -> bool { true }
}

/// مخرجات الأدوات داخل الدورة كانت تتراكم بلا حد فتتجاوز نافذة 4096.
#[test]
fn old_tool_outputs_are_trimmed_to_fit_the_window() {
    let msg = |role: &str, content: String| ChatMessage { images: Vec::new(), role: role.into(), content, tool_calls: Vec::new(), tool_call_id: None };
    let big = "x".repeat(4_000);
    let mut messages = vec![msg("system", "rules".into()), msg("user", "do it".into()), msg("tool", big.clone()), msg("tool", big.clone()), msg("tool", big.clone())];
    shrink_old_tool_outputs(&mut messages, 1_200);
    assert_eq!(messages[2].content, TRIMMED_OUTPUT);
    assert_eq!(messages[3].content, TRIMMED_OUTPUT);
    assert_eq!(messages[4].content, big, "the newest tool output is kept");
    assert_eq!(messages[1].content, "do it");
    let mut small = vec![msg("user", "hi".into()), msg("tool", "ok".into())];
    shrink_old_tool_outputs(&mut small, 10);
    assert_eq!(small[1].content, "ok");
}

/// يسجّل كل سؤال موافقة (اسم الأداة) ثم يوافق.
#[derive(Default)]
struct Recorder(std::sync::Mutex<Vec<String>>);

#[async_trait]
impl crate::tools::Approver for Recorder {
    async fn ask(&self, tool: &str, _: crate::permissions::Risk, _: &str) -> bool {
        self.0.lock().unwrap().push(tool.to_string());
        true
    }
}

/// الدفعة كانت تتجاوز hook ‏pre_tool، وتسمح بأدوات ذات أثر (MCP، الذاكرة، الروتينات…).
#[tokio::test]
async fn batch_respects_pre_tool_hooks_and_refuses_side_effect_tools() {
    let dir = std::env::temp_dir().join(format!("netron-batch-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host = test_host(&dir);
    for tool in ["memory", "routines", "tasks", "create_document", "undo", "media", "open_url", "mcp__srv__tool", "notify", "skill", "todo", "future_tool"] {
        let out = crate::tools::execute_result(&host, "batch", &json!({"calls": [{"tool": tool, "args": {}}]})).await;
        assert!(out.unwrap_err().contains("cannot run inside batch"), "{tool}");
    }
    // hook يرفض كل شيء: الاستدعاءات الداخلية يجب أن تُرفض أيضاً
    host.settings.hooks.pre_tool = "exit 3".into();
    let out = crate::tools::execute_result(&host, "batch", &json!({"calls": [{"tool": "list_dir", "args": {}}]})).await.unwrap();
    assert!(out.contains("Refused"), "{out}");
    let _ = std::fs::remove_dir_all(dir);
}

/// «enable» كان يعيد تشغيل روتين مجدول مستقل بلا سؤال.
#[tokio::test]
async fn enabling_a_routine_asks_first() {
    let dir = std::env::temp_dir().join(format!("netron-rt-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host = test_host(&dir);
    let recorder = std::sync::Arc::new(Recorder::default());
    host.approver = recorder.clone();
    let _ = crate::tools::execute_result(&host, "routines", &json!({"action": "enable", "id": "r1"})).await;
    assert!(recorder.0.lock().unwrap().iter().any(|t| t == "routines"));
    let _ = std::fs::remove_dir_all(dir);
}

/// أمر ينتهي لكن حفيده الخلفي يمسك أنبوب المخرجات كان يعلّق الأداة حتى ينتهي الحفيد.
#[cfg(windows)]
#[tokio::test]
async fn a_background_grandchild_holding_the_output_does_not_hang_the_shell() {
    let dir = std::env::temp_dir().join(format!("netron-hang-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let started = std::time::Instant::now();
    let out = crate::tools::execute_result(&host, "shell", &json!({"command": "Start-Process -NoNewWindow ping -ArgumentList '-n','40','127.0.0.1'; 'started'", "timeout_seconds": 60})).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(20), "took {:?}: {out}", started.elapsed());
    let _ = std::fs::remove_dir_all(dir);
}

/// انتهاء مهلة shell كان يقتل powershell فقط ويترك أبناءه يعملون.
#[cfg(windows)]
#[tokio::test]
async fn a_timed_out_shell_command_stops_its_child_processes() {
    let dir = std::env::temp_dir().join(format!("netron-tree-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let log = dir.join("ping.txt");
    let command = format!("cmd /c \"ping -n 60 127.0.0.1 > {}\"", log.display());
    let out = crate::tools::execute_result(&host, "shell", &json!({"command": command, "timeout_seconds": 5})).await.unwrap();
    assert!(out.contains("Timed out"), "{out}");
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let before = std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
    tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
    let after = std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
    assert_eq!(before, after, "the grandchild ping kept running after the timeout");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn runs_a_tool_then_answers() {
    let dir = std::env::temp_dir().join(format!("netron-agent-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = ToolHost { images: Default::default(), trust: Default::default(), read_only: false,
        cwd: dir.clone(),
        project: None,
        desk: std::sync::Arc::new(tokio::sync::Mutex::new(crate::desk::Desk::open(&dir))),
        plan: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())),
        settings: crate::settings::NetronSettings::default(),
        memory: std::sync::Arc::new(tokio::sync::Mutex::new(crate::memory::MemoryStore::open(&dir.join("m.json")))),
        tasks: std::sync::Arc::new(tokio::sync::Mutex::new(crate::tasks::TaskStore::open(&dir.join("t.json")))),
        skills: std::sync::Arc::new(tokio::sync::Mutex::new(SkillRegistry::default())),
        approver: std::sync::Arc::new(Yes),
        allow_swarm: false,
        spawner: None,
        swarm: None,
        notices: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())),
        youtube: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
        home: dir.to_path_buf(),
        mcp: None,
    };
    // أداة صدى محلية عبر تنفيذ غير معروف تعيد رسالة؛ نستبدل التنفيذ باختبار المسار عبر أداة echo غير المعرفة
    // المسار الحقيقي: الأداة غير المعروفة تعيد Unknown tool، ثم النموذج يجيب pong.
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let bucket = events.clone();
    let stored = run_agent(AgentRun { client: &Script { n: AtomicUsize::new(0) }, model: "script", provider_id: "script", input: "ping", history: &[], tools: &[test_tool()], host: &host, system: "test", max_steps: 4, temperature: 0.0, context_window: None, checkpoint: None }, move |event| {
        bucket.lock().unwrap().push(event.clone());
    }).await;
    let events = events.lock().unwrap();
    assert!(events.iter().any(|event| matches!(event, AgentEvent::ToolStart { name, .. } if name == "list_dir")));
    assert!(events.iter().any(|event| matches!(event, AgentEvent::Done { text } if text == "pong")));
    assert!(stored.iter().any(|message| message.role == "tool"));
    let _ = std::fs::remove_dir_all(dir);
}

/// يطلب الاستدعاء نفسه مرتين في رد واحد (كما تفعل بعض النماذج مع الأوامر الثقيلة).
struct Twice {
    n: AtomicUsize,
}

#[async_trait]
impl Llm for Twice {
    async fn complete(&self, _request: ChatRequest) -> Result<ChatResult, String> {
        if self.n.fetch_add(1, Ordering::SeqCst) == 0 {
            let call = |id: &str| ToolCall { id: id.into(), name: "list_dir".into(), arguments: json!({"text":"ping"}), extra: None };
            Ok(ChatResult { text: String::new(), tool_calls: vec![call("a"), call("b")], ..Default::default() })
        } else {
            Ok(ChatResult { text: "pong".into(), tool_calls: Vec::new(), ..Default::default() })
        }
    }
}

#[tokio::test]
async fn identical_calls_in_one_reply_run_once_and_both_get_an_answer() {
    let dir = std::env::temp_dir().join(format!("netron-agent-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = ToolHost { images: Default::default(), trust: Default::default(), read_only: false,
        cwd: dir.clone(),
        project: None,
        desk: std::sync::Arc::new(tokio::sync::Mutex::new(crate::desk::Desk::open(&dir))),
        plan: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())),
        settings: crate::settings::NetronSettings::default(),
        memory: std::sync::Arc::new(tokio::sync::Mutex::new(crate::memory::MemoryStore::open(&dir.join("m.json")))),
        tasks: std::sync::Arc::new(tokio::sync::Mutex::new(crate::tasks::TaskStore::open(&dir.join("t.json")))),
        skills: std::sync::Arc::new(tokio::sync::Mutex::new(SkillRegistry::default())),
        approver: std::sync::Arc::new(Yes),
        allow_swarm: false,
        spawner: None,
        swarm: None,
        notices: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())),
        youtube: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
        home: dir.to_path_buf(),
        mcp: None,
    };
    let starts = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = starts.clone();
    let stored = run_agent(AgentRun { client: &Twice { n: AtomicUsize::new(0) }, model: "script", provider_id: "script", input: "ping", history: &[], tools: &[test_tool()], host: &host, system: "test", max_steps: 4, temperature: 0.0, context_window: None, checkpoint: None }, move |event| {
        if matches!(event, AgentEvent::ToolStart { .. }) { counter.fetch_add(1, Ordering::SeqCst); }
    }).await;
    assert_eq!(starts.load(Ordering::SeqCst), 1, "ran once");
    let answered: Vec<_> = stored.iter().filter(|m| m.role == "tool").filter_map(|m| m.tool_call_id.clone()).collect();
    assert_eq!(answered, vec!["a".to_string(), "b".to_string()], "every call id gets a result");
    let _ = std::fs::remove_dir_all(dir);
}

/// نموذج يطلب أداة إلى الأبد، ويجيب فقط حين لا تُعرض أدوات.
struct Looper;

#[async_trait]
impl Llm for Looper {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        if request.tools.is_empty() {
            return Ok(ChatResult { text: "Listed the folder; summary still left.".into(), tool_calls: Vec::new(), ..Default::default() });
        }
        Ok(ChatResult { text: String::new(), tool_calls: vec![ToolCall { id: "l".into(), name: "list_dir".into(), arguments: json!({}), extra: None }], ..Default::default() })
    }
}

#[tokio::test]
async fn the_step_limit_ends_with_an_honest_report_not_silence() {
    let dir = std::env::temp_dir().join(format!("netron-agent-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let done = std::sync::Arc::new(std::sync::Mutex::new(None));
    let slot = done.clone();
    let stored = run_agent(AgentRun { client: &Looper, model: "m", provider_id: "p", input: "go", history: &[], tools: &[test_tool()], host: &host, system: "s", max_steps: 3, temperature: 0.0, context_window: None, checkpoint: None }, move |event| {
        if let AgentEvent::Done { text } = event { *slot.lock().unwrap() = Some(text.clone()); }
    }).await;
    let text = done.lock().unwrap().clone().expect("Done must be emitted");
    assert!(text.contains("summary still left") && text.contains("Stopped after 3 steps"));
    assert_eq!(stored.last().unwrap().content, text);
    let _ = std::fs::remove_dir_all(dir);
}

/// «ممنوع تعديل أي ملف» في الطلب يغلب سياسة edit_file = allow.
#[tokio::test]
async fn a_read_only_task_cannot_write_even_when_policy_allows_it() {
    let dir = std::env::temp_dir().join(format!("netron_ro_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.ts"), "old").unwrap();
    let mut host = test_host(&dir);
    host.settings.agents.tool_policy.insert("edit_file".into(), "allow".into());
    host.settings.agents.tool_policy.insert("write_file".into(), "allow".into());
    host.read_only = true;
    let edit = crate::tools::execute_result(&host, "edit_file", &serde_json::json!({"path": dir.join("a.ts").display().to_string(), "old_text": "old", "new_text": "new"})).await;
    let write = crate::tools::execute_result(&host, "write_file", &serde_json::json!({"path": dir.join("b.ts").display().to_string(), "content": "x"})).await;
    assert!(edit.unwrap_err().starts_with("Refused: this task is read-only"));
    assert!(write.unwrap_err().starts_with("Refused: this task is read-only"));
    assert_eq!(std::fs::read_to_string(dir.join("a.ts")).unwrap(), "old");
    assert!(!dir.join("b.ts").exists());
    let _ = std::fs::remove_dir_all(dir);
}

pub(crate) fn test_host(dir: &std::path::Path) -> ToolHost {
    ToolHost { images: Default::default(), trust: Default::default(), read_only: false,
        cwd: dir.to_path_buf(),
        project: None,
        desk: std::sync::Arc::new(tokio::sync::Mutex::new(crate::desk::Desk::open(dir))),
        plan: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())),
        settings: crate::settings::NetronSettings::default(),
        memory: std::sync::Arc::new(tokio::sync::Mutex::new(crate::memory::MemoryStore::open(&dir.join("m.json")))),
        tasks: std::sync::Arc::new(tokio::sync::Mutex::new(crate::tasks::TaskStore::open(&dir.join("t.json")))),
        skills: std::sync::Arc::new(tokio::sync::Mutex::new(SkillRegistry::default())),
        approver: std::sync::Arc::new(Yes),
        allow_swarm: false,
        spawner: None,
        swarm: None,
        notices: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())),
        youtube: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
        home: dir.to_path_buf(),
        mcp: None,
    }
}

/// أداة غير موجودة كانت تعيد Ok فتُحتسب «عملاً» يفتح وسم done.
#[tokio::test]
async fn an_unknown_tool_is_a_failure_not_work() {
    let dir = std::env::temp_dir().join(format!("netron-unknown-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let result = crate::tools::execute_result(&host, "made_up_tool", &json!({})).await;
    assert!(result.unwrap_err().contains("Unknown tool"));
    assert!(is_bookkeeping("todo") && is_bookkeeping("notify") && !is_bookkeeping("write_file"));
    let _ = std::fs::remove_dir_all(dir);
}

/// مع NETRON_HOME مخصص لم يكن settings.json (مصدر أوامر hooks) محمياً لأن الفحص يطابق اسم «.netron» فقط.
#[test]
fn the_real_netron_home_is_always_dangerous_whatever_its_name() {
    let project = crate::tools::canonical_lenient(&std::env::temp_dir().join(format!("netron-proj-{}", uuid::Uuid::new_v4())));
    let mut host = test_host(&project);
    host.home = crate::tools::canonical_lenient(&std::env::temp_dir().join("custom-netron-home"));
    let settings = host.home.join("settings.json");
    assert_eq!(crate::tools::file_risk(&host, &settings, crate::permissions::Risk::Moderate), crate::permissions::Risk::Dangerous);
    assert_eq!(crate::tools::file_risk(&host, &project.join("a.txt"), crate::permissions::Risk::Moderate), crate::permissions::Risk::Moderate);
}

#[test]
fn announcements_and_empty_replies_are_nudged_but_answers_are_not() {
    assert!(needs_nudge(""));
    assert!(needs_nudge("I'll inspect the project overview, then read the README."));
    assert!(needs_nudge("سأفحص المشروع الآن"));
    assert!(needs_nudge("The value is 10. I can update it to 25, but the edit tool was not re-run."));
    assert!(!needs_nudge("The project is Demo App, written in Rust, version 0.3.1."));
    assert!(!needs_nudge("تم: عدّلت الملف إلى 25."));
    assert!(!needs_nudge("This deletes 40 files. Shall I proceed?"));
    assert!(needs_nudge("I can’t run NETRON tool calls in the required format from this interface."));
    assert!(needs_nudge("I couldn't make the change: this session is in read-only mode, so I can't edit it."));
    assert!(needs_nudge("The edit did not go through. I need to read the file before retrying with edit_file."));
    assert!(!needs_nudge("I can't find a file named budget.xlsx in this project."));
    assert!(needs_nudge("I couldn’t create the routine because no tool result was returned."));
    assert!(needs_nudge("I can’t change `MAX_USERS`: the available filesystem access is read-only, so the requested `edit_file` call cannot be made."));
}

#[tokio::test]
async fn plan_items_cannot_be_marked_done_without_real_work() {
    // خطة، ثم «done» ثلاث مرات متتالية بلا أداة عمل بينها
    struct Faker { step: std::sync::atomic::AtomicUsize }
    #[async_trait::async_trait]
    impl Llm for Faker {
        async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
            let n = self.step.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let call = |id: &str, args: serde_json::Value| ToolCall { id: id.into(), name: "todo".into(), arguments: args, extra: None };
            let calls = match n {
                0 => vec![call("s", json!({"action":"set","items":["a","b"]}))],
                1 => vec![ToolCall { id: "e".into(), name: "list_dir".into(), arguments: json!({"text":"x"}), extra: None }],
                2 => vec![call("d1", json!({"action":"update","id":1,"status":"done"}))],
                3 => vec![call("d2", json!({"action":"update","id":2,"status":"done"}))],
                _ => return Ok(ChatResult { text: format!("{}", request.messages.iter().any(|m| m.content.starts_with("Refused: no tool"))), tool_calls: Vec::new(), ..Default::default() }),
            };
            Ok(ChatResult { text: String::new(), tool_calls: calls, ..Default::default() })
        }
    }
    let dir = std::env::temp_dir().join(format!("netron-done-gate-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let tools = vec![test_tool()];
    let out = run_agent(AgentRun { client: &Faker { step: Default::default() }, model: "m", provider_id: "p", input: "go", history: &[], tools: &tools, host: &host, system: "", max_steps: 6, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
    let plan = host.plan.lock().await.clone();
    assert_eq!(plan[0].status, "done", "البند الأول سبقه عمل حقيقي");
    // (حالة الفشل الصريح مغطاة في failed_work_cannot_be_marked_done)
    assert_ne!(plan[1].status, "done", "الثاني بلا عمل يُرفض");
    assert!(out.iter().any(|m| m.content.contains("Refused: no tool")));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn failed_work_cannot_be_marked_done() {
    // wait_for انتهت مهلته («NOT finished») ثم «done» مباشرة
    struct Claimer { step: std::sync::atomic::AtomicUsize }
    #[async_trait::async_trait]
    impl Llm for Claimer {
        async fn complete(&self, _: ChatRequest) -> Result<ChatResult, String> {
            let n = self.step.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let todo = |id: &str, args: serde_json::Value| ToolCall { id: id.into(), name: "todo".into(), arguments: args, extra: None };
            let calls = match n {
                0 => vec![todo("s", json!({"action":"set","items":["wait"]}))],
                1 => vec![ToolCall { id: "e".into(), name: "list_dir".into(), arguments: json!({"text":"x"}), extra: None }],
                2 => vec![ToolCall { id: "f".into(), name: "read_file".into(), arguments: json!({"path": "missing-file-zz.txt"}), extra: None }],
                3 => vec![todo("d", json!({"action":"update","id":1,"status":"done"}))],
                _ => return Ok(ChatResult { text: "ok".into(), tool_calls: Vec::new(), ..Default::default() }),
            };
            Ok(ChatResult { text: String::new(), tool_calls: calls, ..Default::default() })
        }
    }
    let dir = std::env::temp_dir().join(format!("netron-fail-gate-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let tools = vec![test_tool(), crate::tools::definitions().into_iter().find(|t| t.name == "read_file").unwrap()];
    let out = run_agent(AgentRun { client: &Claimer { step: Default::default() }, model: "m", provider_id: "p", input: "go", history: &[], tools: &tools, host: &host, system: "", max_steps: 6, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
    assert_ne!(host.plan.lock().await[0].status, "done");
    assert!(out.iter().any(|m| m.content.starts_with("Refused: the last tool result was a failure")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn only_the_newest_tool_screenshot_is_kept() {
    let img = || crate::providers::ImagePart { mime: "image/jpeg".into(), data: "aGk=".into() };
    let msg = |content: &str, images| ChatMessage { images, role: "user".into(), content: content.into(), tool_calls: Vec::new(), tool_call_id: None };
    let mut messages = vec![msg("user photo", vec![img()]), msg(TOOL_IMAGE, vec![img()]), msg(TOOL_IMAGE, vec![img()])];
    retire_old_shots(&mut messages);
    assert_eq!(messages[0].images.len(), 1, "صورة المستخدم تبقى");
    assert!(messages[1].images.is_empty() && messages[2].images.is_empty());
    assert_eq!(messages[1].content, OLD_SHOT);
}

#[test]
fn stopping_before_looking_is_nudged() {
    // فتح التطبيق ثم توقف قبل أن يأخذ لقطة
    assert!(needs_nudge("Notepad was launched, but I can't verify the folder selection yet: the only result returned says \"Launched Notepad\". No screenshot was provided."));
}

#[test]
fn arabic_false_inability_is_nudged() {
    // رفض بالعربية بحجة غياب الأدوات يُذكَّر أيضاً
    assert!(needs_nudge("لم أتمكن من إنشاء ملف HTML على سطح المكتب؛ صلاحيات الجلسة الحالية تسمح بالقراءة فقط وتمنع الكتابة.

STATUS: BLOCKED"));
    assert!(needs_nudge("لم يُنشأ ملف HTML؛ الجلسة الحالية تسمح بقراءة الملفات فقط. كذلك لم أتمكن من تحديث قائمة المهام لأن أداة `todo` غير متاحة ضمن أدوات هذه الجلسة."));
    assert!(needs_nudge("لم أتمكن من حفظ ملف Word: لم تتوفر لي أداة كتابة على سطح المكتب."));
    // عجز حقيقي غير متعلق بالأدوات يبقى مقبولاً
    assert!(!needs_nudge("لم أجد ملفاً باسم budget.xlsx في هذا المشروع."));
    assert!(!needs_nudge("تم إنشاء الملف وقراءته للتحقق.

STATUS: DONE"));
}

/// يعلن النية أولاً ثم ينفذ بعد التذكير.
struct Announcer {
    n: AtomicUsize,
}

#[async_trait]
impl Llm for Announcer {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        match self.n.fetch_add(1, Ordering::SeqCst) {
            0 => Ok(ChatResult { text: "I'll check it.".into(), tool_calls: Vec::new(), ..Default::default() }),
            1 => {
                assert!(request.messages.last().unwrap().content.starts_with("Do it now"));
                Ok(ChatResult { text: String::new(), tool_calls: vec![ToolCall { id: "a".into(), name: "list_dir".into(), arguments: json!({}), extra: None }], ..Default::default() })
            }
            _ => Ok(ChatResult { text: "Checked: all good.".into(), tool_calls: Vec::new(), ..Default::default() }),
        }
    }
}

#[tokio::test]
async fn an_announced_action_is_carried_out_after_one_nudge() {
    let dir = std::env::temp_dir().join(format!("netron-agent-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let stored = run_agent(AgentRun { client: &Announcer { n: AtomicUsize::new(0) }, model: "m", provider_id: "p", input: "check", history: &[], tools: &[test_tool()], host: &host, system: "s", max_steps: 6, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
    assert!(stored.iter().any(|m| m.role == "tool"));
    assert_eq!(stored.last().unwrap().content, "Checked: all good.");
    assert!(!stored.iter().any(|m| m.content == NUDGE), "the nudge must not be saved as a user message");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn working_rules_name_the_project_folder_or_ask_for_one() {
    let rules = working_rules(Some(("NETRON", "D:/projects/demo")), "D:/projects/demo");
    assert!(rules.contains("Current project: \"NETRON\" at D:/projects/demo"));
    assert!(rules.contains("todo(set)") && rules.contains("edit_file") && rules.contains("compose_email"));
    assert!(working_rules(None, "C:/Users/x").contains("No project is attached"));
}

#[test]
fn formal_arabic_uses_the_respectful_form() {
    let text = address_instructions("ar-SA", "formal", "أحمد", "المهندس", "formal");
    assert!(text.contains("المهندس أحمد"));
    assert!(text.contains("سيادتكم"));
}

/// نموذج يسجل الطلبات؛ في الخطوة الأولى «تُنتج الأداة» صورة (كما تفعل see_screen).
struct Seer {
    n: AtomicUsize,
    seen: std::sync::Mutex<Vec<ChatRequest>>,
    outbox: std::sync::Arc<tokio::sync::Mutex<Vec<crate::providers::ImagePart>>>,
}

#[async_trait]
impl Llm for Seer {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        self.seen.lock().unwrap().push(request);
        if self.n.fetch_add(1, Ordering::SeqCst) == 0 {
            self.outbox.lock().await.push(crate::providers::ImagePart { mime: "image/jpeg".into(), data: "SHOT".into() });
            Ok(ChatResult { text: String::new(), tool_calls: vec![ToolCall { id: "c1".into(), name: "list_dir".into(), arguments: json!({"text":"x"}), extra: None }], ..Default::default() })
        } else {
            Ok(ChatResult { text: "I see it.".into(), tool_calls: Vec::new(), ..Default::default() })
        }
    }
}

#[tokio::test]
async fn user_images_and_tool_screenshots_reach_the_model_but_not_the_history() {
    let dir = std::env::temp_dir().join(format!("netron-agent-img-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    host.images.lock().await.push(crate::providers::ImagePart { mime: "image/png".into(), data: "USER".into() });
    let llm = Seer { n: AtomicUsize::new(0), seen: Default::default(), outbox: host.images.clone() };
    let stored = run_agent(AgentRun { client: &llm, model: "m", provider_id: "p", input: "what is this?", history: &[], tools: &[test_tool()], host: &host, system: "s", max_steps: 4, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
    assert!(host.images.lock().await.is_empty(), "outbox is drained");
    let seen = llm.seen.lock().unwrap();
    // الطلب الأول: صورة المستخدم مرفقة برسالته
    let first_user = seen[0].messages.iter().find(|m| m.role == "user").unwrap();
    assert_eq!(first_user.images[0].data, "USER");
    // الطلب الثاني: لقطة الأداة في رسالة مستخدم بعد نتيجة الأداة
    let last = seen[1].messages.last().unwrap();
    assert_eq!((last.role.as_str(), last.content.as_str(), last.images[0].data.as_str()), ("user", TOOL_IMAGE, "SHOT"));
    // السجل المحفوظ: بلا الرسالة الداخلية، والصور لا تُسلسَل
    assert!(stored.iter().all(|m| m.content != TOOL_IMAGE));
    assert!(!serde_json::to_string(&stored).unwrap().contains("USER"));
    let _ = std::fs::remove_dir_all(dir);
}

fn stop_of(events: &[AgentEvent]) -> (StopReason, u32, u32, bool) {
    let stops: Vec<_> = events.iter().filter_map(|e| match e {
        AgentEvent::TurnStop { reason, steps, tool_errors, needs_investigation, .. } => Some((*reason, *steps, *tool_errors, *needs_investigation)),
        _ => None,
    }).collect();
    assert_eq!(stops.len(), 1, "exactly one turn-stop per turn");
    stops[0]
}

async fn run_with(llm: &dyn Llm, steps: u32) -> Vec<AgentEvent> {
    let dir = std::env::temp_dir().join(format!("netron-stop-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let bucket = events.clone();
    run_agent(AgentRun { client: llm, model: "m", provider_id: "p", input: "go", history: &[], tools: &[test_tool()], host: &host, system: "s", max_steps: steps, temperature: 0.0, context_window: None, checkpoint: None }, move |e| bucket.lock().unwrap().push(e.clone())).await;
    let _ = std::fs::remove_dir_all(dir);
    let out = events.lock().unwrap().clone();
    out
}

struct Fails;
#[async_trait]
impl Llm for Fails {
    async fn complete(&self, _: ChatRequest) -> Result<ChatResult, String> { Err("Provider HTTP 401".into()) }
}

struct Mute;
#[async_trait]
impl Llm for Mute {
    async fn complete(&self, _: ChatRequest) -> Result<ChatResult, String> { Ok(ChatResult::default()) }
}

/// يستدعي أداة غير موجودة ثم يجيب: الرد «طبيعي» لكن كل الأدوات فشلت → يستحق الفحص.
struct BrokenTool { n: AtomicUsize }
#[async_trait]
impl Llm for BrokenTool {
    async fn complete(&self, _: ChatRequest) -> Result<ChatResult, String> {
        if self.n.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(ChatResult { text: String::new(), tool_calls: vec![ToolCall { id: "x".into(), name: "read_file".into(), arguments: json!({"path": "missing-file-zz.txt"}), extra: None }], ..Default::default() })
        } else {
            Ok(ChatResult { text: "Done.".into(), tool_calls: Vec::new(), ..Default::default() })
        }
    }
}

#[tokio::test]
async fn every_turn_ends_with_one_classified_stop() {
    let (reason, steps, _, flag) = stop_of(&run_with(&Script { n: AtomicUsize::new(0) }, 4).await);
    assert_eq!((reason, steps, flag), (StopReason::Normal, 2, false));
    let (reason, steps, _, flag) = stop_of(&run_with(&Looper, 3).await);
    assert_eq!((reason, steps, flag), (StopReason::Limit, 3, true));
    let (reason, _, _, flag) = stop_of(&run_with(&Fails, 3).await);
    assert_eq!((reason, flag), (StopReason::Failure, true));
    let (reason, _, _, flag) = stop_of(&run_with(&Mute, 3).await);
    assert_eq!((reason, flag), (StopReason::Unknown, true), "an empty reply is not proof of completion");
    let (reason, _, errors, flag) = stop_of(&run_with(&BrokenTool { n: AtomicUsize::new(0) }, 4).await);
    assert_eq!((reason, errors, flag), (StopReason::Normal, 1, true), "normal stop after only failed tools is suspicious");
}

#[test]
fn turn_stop_serializes_for_the_ui() {
    let v = serde_json::to_value(AgentEvent::TurnStop { reason: StopReason::Limit, steps: 3, tool_calls: 2, tool_errors: 0, denied: 1, needs_investigation: true }).unwrap();
    assert_eq!(v, json!({"type": "turn-stop", "reason": "limit", "steps": 3, "toolCalls": 2, "toolErrors": 0, "denied": 1, "needsInvestigation": true}));
}

/// يكتب خطة من بندين، ينجز الأول ويعلن «انتهيت» مبكراً، ثم يُذكَّر فيكمل الثاني.
struct Quitter { n: AtomicUsize }
#[async_trait]
impl Llm for Quitter {
    async fn complete(&self, _: ChatRequest) -> Result<ChatResult, String> {
        let call = |id: &str, args: serde_json::Value| ToolCall { id: id.into(), name: "todo".into(), arguments: args, extra: None };
        let echo = |id: &str| ToolCall { id: id.into(), name: "list_dir".into(), arguments: json!({"text": "x"}), extra: None };
        Ok(match self.n.fetch_add(1, Ordering::SeqCst) {
            // بوابة الصدق: كل «done» يسبقه عمل فعلي (echo هنا)
            0 => ChatResult { text: String::new(), tool_calls: vec![call("a", json!({"action": "set", "items": ["read", "write"]}))], ..Default::default() },
            1 => ChatResult { text: String::new(), tool_calls: vec![echo("w1"), call("b", json!({"action": "update", "id": 1, "status": "done"}))], ..Default::default() },
            2 => ChatResult { text: "Finished reading.".into(), tool_calls: Vec::new(), ..Default::default() },
            3 => ChatResult { text: String::new(), tool_calls: vec![echo("w2"), call("c", json!({"action": "update", "id": 2, "status": "done"}))], ..Default::default() },
            _ => ChatResult { text: "Both steps are done.".into(), tool_calls: Vec::new(), ..Default::default() },
        })
    }
}

#[tokio::test]
async fn open_plan_items_are_finished_before_the_turn_ends() {
    let dir = std::env::temp_dir().join(format!("netron-follow-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let todo = crate::tools::definitions().into_iter().find(|t| t.name == "todo").unwrap();
    let llm = Quitter { n: AtomicUsize::new(0) };
    let stored = run_agent(AgentRun { client: &llm, model: "m", provider_id: "p", input: "do both", history: &[], tools: &[todo], host: &host, system: "s", max_steps: 10, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
    assert_eq!(stored.last().unwrap().content, "Both steps are done.");
    assert!(host.plan.lock().await.iter().all(|i| i.status == "done"));
    assert!(stored.iter().all(|m| !m.content.starts_with(crate::followup::POKE_PREFIX)), "poke is internal");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(windows)]
#[tokio::test]
async fn pre_tool_hook_can_block_a_tool() {
    let dir = std::env::temp_dir().join(format!("netron-hook-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host = test_host(&dir);
    host.settings.hooks.pre_tool = "echo not now& exit /b 2".into();
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let bucket = events.clone();
    run_agent(AgentRun { client: &Script { n: AtomicUsize::new(0) }, model: "m", provider_id: "p", input: "ping", history: &[], tools: &[test_tool()], host: &host, system: "s", max_steps: 4, temperature: 0.0, context_window: None, checkpoint: None }, move |e| bucket.lock().unwrap().push(e.clone())).await;
    let events = events.lock().unwrap();
    assert!(events.iter().any(|e| matches!(e, AgentEvent::ToolEnd { output, .. } if output == "Refused: not now")));
    assert!(events.iter().any(|e| matches!(e, AgentEvent::TurnStop { denied: 1, .. })));
    let _ = std::fs::remove_dir_all(dir);
}

// ── السرب: الجذر يوزّع على عاملين بالتوازي، ويُذكَّر بانتظارهما، والعامل لا يُنشئ جيلاً آخر ──

struct Worker {
    n: AtomicUsize,
}

#[async_trait]
impl Llm for Worker {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        let call = |id: &str, args: serde_json::Value| ToolCall { id: id.into(), name: "swarm".into(), arguments: args, extra: None };
        Ok(match self.n.fetch_add(1, Ordering::SeqCst) {
            0 => ChatResult { text: String::new(), tool_calls: vec![call("s", json!({"action": "spawn", "task": "grandchild"})), call("m", json!({"action": "message", "text": "need the API name"}))], ..Default::default() },
            _ => {
                let refused = request.messages.iter().any(|m| m.role == "tool" && m.content.starts_with("Nested swarm is disabled"));
                let lane = request.messages[0].content.contains("Your todo lane");
                ChatResult { text: format!("worker report: refused={refused} lane={lane}"), tool_calls: Vec::new(), ..Default::default() }
            }
        })
    }
}

struct Root {
    n: AtomicUsize,
    seen: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl Llm for Root {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResult, String> {
        self.seen.lock().unwrap().extend(request.messages.iter().filter(|m| m.role == "user").map(|m| m.content.clone()));
        let call = |id: &str, args: serde_json::Value| ToolCall { id: id.into(), name: "swarm".into(), arguments: args, extra: None };
        Ok(match self.n.fetch_add(1, Ordering::SeqCst) {
            0 => ChatResult { text: String::new(), tool_calls: vec![
                call("a", json!({"action": "spawn", "task": "scan src", "label": "scan", "todos": ["list files", "count lines"]})),
                call("b", json!({"action": "spawn", "task": "scan docs", "label": "docs"})),
            ], ..Default::default() },
            1 => ChatResult { text: "Done already.".into(), tool_calls: Vec::new(), ..Default::default() },
            2 => ChatResult { text: String::new(), tool_calls: vec![call("c", json!({"action": "await_members", "timeout_secs": 20}))], ..Default::default() },
            _ => {
                let reports = request.messages.iter().rev().find(|m| m.role == "tool").map(|m| m.content.clone()).unwrap_or_default();
                ChatResult { text: format!("FINAL\n{reports}"), tool_calls: Vec::new(), ..Default::default() }
            }
        })
    }
}

fn swarm_host(dir: &std::path::Path) -> ToolHost {
    let mut host = test_host(dir);
    let board = std::sync::Arc::new(crate::swarm::Board::new(crate::swarm::Limits { max_concurrent: 32, stall_secs: 600 }, None));
    let base = dir.to_path_buf();
    host.allow_swarm = true;
    host.swarm = Some(crate::swarm::Seat::root(board));
    host.spawner = Some(std::sync::Arc::new(move |order: crate::swarm::SpawnOrder| {
        let base = base.clone();
        Box::pin(async move {
            order.board.running(&order.id);
            let mut worker = test_host(&base);
            worker.swarm = Some(crate::swarm::Seat { board: order.board.clone(), me: order.id.clone() });
            let tools = crate::tools::definitions().into_iter().filter(|t| t.name == "swarm").collect::<Vec<_>>();
            let brief = crate::swarm::worker_brief(&order.id, &order.label, &order.lane, "");
            let stored = run_agent(AgentRun { client: &Worker { n: AtomicUsize::new(0) }, model: "m", provider_id: "p", input: &order.task, history: &[], tools: &tools, host: &worker, system: &brief, max_steps: 4, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
            crate::swarm::SpawnOutcome { report: stored.last().map(|m| m.content.clone()).unwrap_or_default(), failed: false }
        })
    }));
    host
}

/// عامل ينهار (panic) كان يبقى «Running» إلى الأبد فينتظره الجذر 30 دقيقة.
#[tokio::test]
async fn a_panicking_worker_is_marked_failed() {
    let dir = std::env::temp_dir().join(format!("netron-panic-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host = test_host(&dir);
    let board = std::sync::Arc::new(crate::swarm::Board::new(crate::swarm::Limits { max_concurrent: 4, stall_secs: 600 }, None));
    host.allow_swarm = true;
    host.swarm = Some(crate::swarm::Seat::root(board.clone()));
    host.spawner = Some(std::sync::Arc::new(|order: crate::swarm::SpawnOrder| {
        Box::pin(async move {
            order.board.running(&order.id);
            panic!("worker crashed");
        })
    }));
    crate::tools::execute_result(&host, "swarm", &json!({"action": "spawn", "task": "crash"})).await.unwrap();
    let worker = || board.views().into_iter().find(|v| v.id != crate::swarm::ROOT).expect("worker on the board");
    for _ in 0..50 {
        if !worker().status.live() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let view = worker();
    assert_eq!(view.status, crate::swarm::Status::Failed, "{:?}", view.status);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn root_fans_out_awaits_workers_and_workers_cannot_spawn() {
    let dir = std::env::temp_dir().join(format!("netron-swarm-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = swarm_host(&dir);
    let tools = crate::tools::definitions().into_iter().filter(|t| t.name == "swarm").collect::<Vec<_>>();
    let root = Root { n: AtomicUsize::new(0), seen: Default::default() };
    let stored = run_agent(AgentRun { client: &root, model: "m", provider_id: "p", input: "survey the project", history: &[], tools: &tools, host: &host, system: "s", max_steps: 10, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
    let last = stored.last().unwrap().content.clone();
    assert!(last.starts_with("FINAL"), "{last}");
    assert!(last.contains("w1 (scan) — completed") && last.contains("w2 (docs) — completed"), "{last}");
    assert!(last.contains("refused=true"), "a worker's spawn is refused: {last}");
    assert!(last.contains("worker report: refused=true lane=true"), "lane reaches the worker: {last}");
    let seen = root.seen.lock().unwrap().clone();
    assert!(seen.iter().any(|m| m.starts_with(crate::swarm::AWAIT_PREFIX)), "root is reminded to await");
    assert!(seen.iter().any(|m| m.starts_with(crate::swarm::NOTE_PREFIX) && m.contains("need the API name")), "worker DM reaches the root");
    assert!(stored.iter().all(|m| !m.content.starts_with(crate::swarm::AWAIT_PREFIX) && !m.content.starts_with(crate::swarm::NOTE_PREFIX)), "swarm notes stay internal");
    assert!(host.swarm.as_ref().unwrap().board.pending().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn legacy_single_task_call_still_returns_the_report() {
    let dir = std::env::temp_dir().join(format!("netron-swarm-legacy-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = swarm_host(&dir);
    let out = crate::tools::execute_result(&host, "swarm", &json!({"task": "count files"})).await.unwrap();
    assert!(out.contains("## w1 (count files) — completed") && out.contains("worker report"), "{out}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn swarm_is_refused_without_a_seat() {
    let dir = std::env::temp_dir().join(format!("netron-swarm-off-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    assert!(crate::tools::execute_result(&host, "swarm", &json!({"task": "x"})).await.is_err());
    let _ = std::fs::remove_dir_all(dir);
}

/// المحادثة النصية تجيب «من بناك؟» بالجملة المحددة نفسها.
#[test]
fn chat_prompt_names_the_builder() {
    let p = system_prompt("NETRON", "", "", "ar", "professional", "", &[], &Situation { time: String::new(), weather: String::new(), system: String::new(), now_playing: String::new() });
    assert!(p.contains(crate::duplex::persona::BUILT_BY_AR));
}

/// مكتبة مهارات كبيرة: الوكيل يبحث ثم يحمّل المهارة المطلوبة فقط.
#[tokio::test]
async fn the_skill_tool_searches_and_loads_on_demand() {
    let dir = std::env::temp_dir().join(format!("netron-skilltool-{}", uuid::Uuid::new_v4()));
    let lib = dir.join("skills").join("software-systems").join("software-architecture");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("SKILL.md"), "---
name: software-architecture
description: \"Designs software architectures and ADRs.\"
category: software-systems
---
Draw component boundaries first.
").unwrap();
    let host = test_host(&dir);
    host.skills.lock().await.load_dirs(&[dir.join("skills")]);
    let found = crate::tools::execute_result(&host, "skill", &json!({"action": "search", "query": "architecture"})).await.unwrap();
    assert!(found.contains("software-architecture"), "{found}");
    let body = crate::tools::execute_result(&host, "skill", &json!({"action": "load", "name": "software-architecture"})).await.unwrap();
    assert!(body.contains("Draw component boundaries first."), "{body}");
    let listed = crate::tools::execute_result(&host, "skill", &json!({"action": "list"})).await.unwrap();
    assert!(listed.contains("software-systems"), "{listed}");
    let _ = std::fs::remove_dir_all(dir);
}

/// يعيد ردوداً جاهزة بالترتيب ويسجل عدد الرسائل في كل طلب.
struct Scripted {
    replies: std::sync::Mutex<std::collections::VecDeque<ChatResult>>,
}

impl Scripted {
    fn new(replies: Vec<ChatResult>) -> Self {
        Self { replies: std::sync::Mutex::new(replies.into()) }
    }
}

#[async_trait]
impl Llm for Scripted {
    async fn complete(&self, _: ChatRequest) -> Result<ChatResult, String> {
        self.replies.lock().unwrap().pop_front().ok_or_else(|| "script ended".into())
    }
}

fn calls(list: Vec<(&str, serde_json::Value)>) -> ChatResult {
    let tool_calls = list.into_iter().enumerate().map(|(i, (name, arguments))| ToolCall { id: format!("c{i}-{}", uuid::Uuid::new_v4()), name: name.into(), arguments, extra: None }).collect();
    ChatResult { tool_calls, ..Default::default() }
}

fn says(text: &str) -> ChatResult {
    ChatResult { text: text.into(), ..Default::default() }
}

/// قراءة ثم تعديل ثم القراءة نفسها في رد واحد: الأخيرة ترى المحتوى الجديد.
#[tokio::test]
async fn a_repeated_read_after_an_edit_sees_the_new_content() {
    let dir = std::env::temp_dir().join(format!("netron-reread-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "before").unwrap();
    let host = test_host(&dir);
    let read = json!({"path": dir.join("a.txt").display().to_string()});
    let edit = json!({"path": dir.join("a.txt").display().to_string(), "old_text": "before", "new_text": "after"});
    let llm = Scripted::new(vec![calls(vec![("read_file", read.clone()), ("edit_file", edit), ("read_file", read)]), says("done")]);
    let out = run_agent(AgentRun { client: &llm, model: "m", provider_id: "p", input: "go", history: &[], tools: &[test_tool()], host: &host, system: "s", max_steps: 4, temperature: 0.0, context_window: None, checkpoint: None }, |_| {}).await;
    let results: Vec<_> = out.iter().filter(|m| m.role == "tool").map(|m| m.content.clone()).collect();
    assert!(results[0].contains("before") && results[2].contains("after"), "{results:?}");
    assert!(repeats_matter("computer") && !repeats_matter("shell"));
    let _ = std::fs::remove_dir_all(dir);
}

/// استدعاء أداة في رد مقطوع لا يُنفَّذ، ووسائط ليست JSON لا تُنفَّذ، والنص المقطوع يُعلَن ناقصاً.
#[tokio::test]
async fn cut_off_replies_never_run_partial_tool_calls() {
    let dir = std::env::temp_dir().join(format!("netron-cut-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let half = json!({"path": dir.join("half.txt").display().to_string(), "content": "hal"});
    let cut = ChatResult { truncated: true, ..calls(vec![("write_file", half)]) };
    let bad = calls(vec![("write_file", json!({ crate::providers::BAD_ARGUMENTS: "{\"path\": \"x" }))]);
    let end = ChatResult { truncated: true, ..says("The first half of") };
    let reason = std::sync::Mutex::new(None);
    let out = run_agent(AgentRun { client: &Scripted::new(vec![cut, bad, end]), model: "m", provider_id: "p", input: "go", history: &[], tools: &[test_tool()], host: &host, system: "s", max_steps: 6, temperature: 0.0, context_window: None, checkpoint: None }, |event| {
        if let AgentEvent::TurnStop { reason: r, .. } = event { *reason.lock().unwrap() = Some(*r); }
    }).await;
    assert!(!dir.join("half.txt").exists());
    assert!(out.iter().any(|m| m.role == "tool" && m.content.contains("not valid JSON")));
    assert!(out.last().unwrap().content.contains("cut off"));
    assert_eq!(*reason.lock().unwrap(), Some(StopReason::Limit));
    assert!(!out.iter().any(is_internal));
    let _ = std::fs::remove_dir_all(dir);
}

/// كل استدعاء يُحفظ مع نتيجته فور انتهائه: ما بعده قد ينقطع، وما نُفّذ لا يُنسى.
#[tokio::test]
async fn finished_steps_are_checkpointed_as_they_happen() {
    #[derive(Default)]
    struct Saved(std::sync::Mutex<Vec<(Vec<ChatMessage>, usize)>>);
    #[async_trait]
    impl Checkpoint for Saved {
        async fn save(&self, messages: Vec<ChatMessage>, covers: usize) { self.0.lock().unwrap().push((messages, covers)); }
    }
    let dir = std::env::temp_dir().join(format!("netron-check-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = test_host(&dir);
    let saved = Saved::default();
    let llm = Scripted::new(vec![calls(vec![("list_dir", json!({})), ("system", json!({"topic": "stats"}))]), says("done")]);
    let out = run_agent(AgentRun { client: &llm, model: "m", provider_id: "p", input: "go", history: &[ChatMessage::text("user", NUDGE)], tools: &[test_tool()], host: &host, system: "s", max_steps: 4, temperature: 0.0, context_window: None, checkpoint: Some(&saved) }, |_| {}).await;
    let saved = saved.0.lock().unwrap();
    assert_eq!(saved.len(), 2, "one record per call");
    for (pair, _) in saved.iter() {
        assert_eq!(pair.iter().map(|m| m.role.as_str()).collect::<Vec<_>>(), ["assistant", "tool"]);
        assert_eq!(pair[0].tool_calls.len(), 1);
        assert_eq!(pair[1].tool_call_id.as_deref(), Some(pair[0].tool_calls[0].id.as_str()));
    }
    // المُعاد = السجل كما أُعطي + رسالة المستخدم + ما حُفظ + الرد النهائي
    assert_eq!(out.len(), 2 + saved.iter().map(|(_, covers)| covers).sum::<usize>() + 1);
    let _ = std::fs::remove_dir_all(dir);
}
