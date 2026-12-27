/**
 * الأدوات الوكيلية: خطة خطوات مرئية (todo)، دفعة متوازية (batch)، وكيل برمجة خارجي داخل المشروع،
 * وكيل فرعي (swarm)، الذاكرة بنطاق المشروع، لوحة المهام، والمهارات.
 * تصميم todo وbatch ونطاقات الذاكرة مستوحى من jcode (رخصة MIT).
 */
use super::{allow, execute, project_scope_key, ToolHost};
use crate::permissions::Risk;
use crate::providers::{ChatMessage, ChatRequest, Llm};
use futures_util::future::join_all;
use serde::Serialize;
use serde_json::Value;

/// خطوة في خطة الدورة.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlanItem {
    pub id: usize,
    pub title: String,
    /// pending | active | done | waiting (ينتظر المستخدم: لا تذكير بإكماله)
    pub status: String,
}

const MAX_BATCH: usize = 8;
/// أدوات لا يجوز تشغيلها داخل دفعة: لها أثر يحتاج ترتيباً أو موافقة منفردة.
/// قائمة سماح لا قائمة منع: الدفعة للقراءة المتوازية فقط، وأي أداة جديدة خارجها افتراضياً.
const BATCHABLE: &[&str] = &["read_file", "list_dir", "search_files", "project_overview", "web_search", "fetch_page", "see_screen", "system", "email"];

fn batchable(tool: &str) -> bool {
    BATCHABLE.contains(&tool)
}

pub(super) async fn todo(host: &ToolHost, args: &Value) -> Result<String, String> {
    let mut plan = host.plan.lock().await;
    match args["action"].as_str().unwrap_or("list") {
        "set" => {
            let items: Vec<String> = args["items"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
            if items.is_empty() { return Err("items is required.".into()); }
            *plan = items.into_iter().enumerate().map(|(i, title)| PlanItem { id: i + 1, title, status: if i == 0 { "active".into() } else { "pending".into() } }).collect();
        }
        "update" => {
            let id = args["id"].as_u64().unwrap_or(0) as usize;
            let status = args["status"].as_str().ok_or("status is required (pending, active, done or waiting).")?;
            if !matches!(status, "pending" | "active" | "done" | "waiting") { return Err("status must be pending, active, done or waiting.".into()); }
            let item = plan.iter_mut().find(|item| item.id == id).ok_or("No plan item with that id.")?;
            item.status = status.into();
        }
        "list" => {}
        other => return Err(format!("Unknown todo action: {other}")),
    }
    Ok(render_plan(&plan))
}

pub(crate) fn render_plan(plan: &[PlanItem]) -> String {
    if plan.is_empty() { return "No plan yet.".into(); }
    plan.iter().map(|item| format!("{} {}. {}", match item.status.as_str() { "done" => "[x]", "active" => "[>]", _ => "[ ]" }, item.id, item.title)).collect::<Vec<_>>().join("\n")
}

pub(super) async fn batch(host: &ToolHost, args: &Value) -> Result<String, String> {
    let calls = args["calls"].as_array().cloned().unwrap_or_default();
    if calls.is_empty() { return Err("calls is required.".into()); }
    if calls.len() > MAX_BATCH { return Err(format!("At most {MAX_BATCH} calls per batch.")); }
    let mut parsed = Vec::new();
    for call in &calls {
        let (tool, args) = normalize_call(call);
        if !batchable(&tool) { return Err(format!("{tool} cannot run inside batch; call it on its own.")); }
        parsed.push((tool, args));
    }
    // كل استدعاء داخلي يمر ببوابة pre_tool نفسها (كانت الدفعة تتجاوزها)
    let hooks = &host.settings.hooks;
    let outputs = join_all(parsed.iter().map(|(tool, args)| async move {
        let event = serde_json::json!({ "event": "pre_tool", "tool": tool, "arguments": args });
        match crate::hooks::gate(&hooks.pre_tool, &event, hooks.timeout_ms).await {
            crate::hooks::Gate::Allow => execute(host, tool, args).await,
            crate::hooks::Gate::Deny(reason) => format!("Refused: {reason}"),
        }
    }))
    .await;
    Ok(parsed.iter().zip(outputs).enumerate().map(|(i, ((tool, _), out))| format!("--- {} {tool}\n{out}", i + 1)).collect::<Vec<_>>().join("\n"))
}

/// يصحح أخطاء النماذج الشائعة: «name» بدل «tool»، والوسائط بجانب الاسم بدل «args».
pub(crate) fn normalize_call(call: &Value) -> (String, Value) {
    let tool = call["tool"].as_str().or_else(|| call["name"].as_str()).unwrap_or("").to_string();
    for key in ["args", "arguments", "parameters", "input"] {
        if call[key].is_object() { return (tool, call[key].clone()); }
    }
    let mut rest = call.as_object().cloned().unwrap_or_default();
    rest.remove("tool");
    rest.remove("name");
    (tool, Value::Object(rest))
}

pub(super) async fn coding_agent(host: &ToolHost, args: &Value) -> Result<String, String> {
    let agent = args["agent"].as_str().unwrap_or("claude");
    let prompt = args["prompt"].as_str().unwrap_or("").trim();
    if prompt.is_empty() { return Err("prompt is required.".into()); }
    let provider = match agent { "codex" => "cli-codex", _ => "cli-claude" };
    let cli = crate::cli_llm::CliLlm::new(provider).ok_or_else(|| format!("The {agent} CLI is not installed or not on PATH."))?.with_cwd(host.cwd.clone()).with_own_tools();
    allow(host, "coding_agent", Risk::Dangerous, &format!("{agent} in {}: {prompt}", host.cwd.display())).await?;
    let request = ChatRequest {
        model: "default".into(),
        messages: vec![ChatMessage { images: Vec::new(), role: "user".into(), content: prompt.into(), tool_calls: Vec::new(), tool_call_id: None }],
        tools: Vec::new(),
        temperature: 0.2,
    };
    let result = cli.complete(request).await?;
    Ok(format!("{agent} report (in {}):\n{}", host.cwd.display(), result.text))
}

// قاعدة الأقفال هنا: الموافقة (قد تنتظر المستخدم حتى دقيقتين) تُطلب قبل أخذ القفل.
// كانت الأقفال تُمسك أثناء الانتظار فتتجمد كل المحادثات والمهام والواجهة التي تحتاج الذاكرة أو اللوحة.

pub(super) async fn memory_tool(host: &ToolHost, args: &Value) -> Result<String, String> {
    let action = args["action"].as_str().unwrap_or("");
    let project = host.project.as_ref().map(|p| project_scope_key(&p.id));
    // مطفأة = لا قراءة ولا كتابة: القراءة ترسل المحفوظ إلى مزوّد النموذج
    if !host.settings.memory.enabled {
        return Err("Long-term memory is turned off in Settings → Memory, so nothing was read or saved.".into());
    }
    match action {
        "remember" => {
            let content = args["content"].as_str().unwrap_or("").trim();
            if content.is_empty() { return Err("content is required.".into()); }
            let scope = match args["scope"].as_str() {
                Some("global") => "global".to_string(),
                Some("project") => project.clone().ok_or("There is no current project; use scope global.")?,
                _ => host.memory_scope(),
            };
            allow(host, "memory", Risk::Moderate, content).await?;
            let tags = args["tags"].as_str().unwrap_or("").split(',').map(|tag| tag.trim().to_string()).filter(|tag| !tag.is_empty()).collect::<Vec<_>>();
            let mut memory = host.memory.lock().await;
            let node = memory.remember_from(content, &tags, &scope, "agent");
            memory.save().map_err(|err| err.to_string())?;
            Ok(format!("Remembered {} ({scope})", node.id))
        }
        "search" => {
            let memory = host.memory.lock().await;
            let hits = memory.recall_in(args["query"].as_str().unwrap_or(""), 8, project.as_deref());
            if hits.is_empty() { Ok("No matching memories.".into()) } else { Ok(hits.iter().map(|hit| format!("{} [{}] {}", hit.id, hit.scope, hit.content)).collect::<Vec<_>>().join("\n")) }
        }
        "list" => {
            let memory = host.memory.lock().await;
            let items = memory.all_in(project.as_deref());
            if items.is_empty() { Ok("No memories.".into()) } else { Ok(items.iter().take(30).map(|item| format!("{} [{}] {}", item.id, item.scope, item.content)).collect::<Vec<_>>().join("\n")) }
        }
        "replace" => {
            // تصحيح حقيقة قديمة بدل إضافة نقيضها
            let id = args["id"].as_str().unwrap_or("");
            let content = args["content"].as_str().unwrap_or("").trim();
            let old = host.memory.lock().await.content_in(id, project.as_deref()).ok_or("Memory not found.")?;
            allow(host, "memory", Risk::Moderate, &format!("replace: {old}\n→ {content}")).await?;
            let mut memory = host.memory.lock().await;
            let node = memory.supersede(id, content, "agent")?;
            memory.save().map_err(|err| err.to_string())?;
            Ok(format!("Replaced {id} with {}", node.id))
        }
        "forget" => {
            let id = args["id"].as_str().unwrap_or("");
            // البطاقة تعرض النص لا المعرّف وحده: المستخدم يعرف ما سيُحذف
            let Some(text) = host.memory.lock().await.content_in(id, project.as_deref()) else { return Ok("Memory not found.".into()) };
            allow(host, "memory", Risk::Moderate, &format!("forget: {text}")).await?;
            let mut memory = host.memory.lock().await;
            let removed = memory.forget(id);
            memory.save().map_err(|err| err.to_string())?;
            Ok(if removed { format!("Forgot {id}") } else { "Memory not found.".into() })
        }
        _ => Err("Unknown memory action.".into()),
    }
}

pub(super) async fn tasks_tool(host: &ToolHost, args: &Value) -> Result<String, String> {
    let action = args["action"].as_str().unwrap_or("");
    let id = args["id"].as_str().unwrap_or("");
    if action == "remove" {
        let title = host.tasks.lock().await.get(id).map(|t| t.title).ok_or("Task not found.")?;
        allow(host, "tasks", Risk::Moderate, &format!("remove task {id}: {title}")).await?;
        if host.tasks.lock().await.get(id).is_some_and(|t| t.status == "doing") {
            return Err("That task is running now; stop it first.".into());
        }
    }
    let mut tasks = host.tasks.lock().await;
    match action {
        "list" => {
            let items = tasks.list();
            if items.is_empty() { Ok("No tasks.".into()) } else { Ok(items.iter().map(|item| format!("[{}] {} {}", item.status, item.id, item.title)).collect::<Vec<_>>().join("\n")) }
        }
        "add" => {
            let title = args["title"].as_str().unwrap_or("").trim();
            if title.is_empty() { return Err("title is required.".into()); }
            let item = tasks.add(title);
            tasks.save().map_err(|err| err.to_string())?;
            Ok(format!("Added {}: {}", item.id, item.title))
        }
        "done" => {
            let item = tasks.update(id, Some(true), None).ok_or("Task not found.")?;
            tasks.save().map_err(|err| err.to_string())?;
            Ok(format!("Completed {}", item.title))
        }
        "remove" => {
            let removed = tasks.remove(id);
            tasks.save().map_err(|err| err.to_string())?;
            Ok(if removed { format!("Removed {id}") } else { "Task not found.".into() })
        }
        _ => Err("Unknown task action.".into()),
    }
}

pub(super) async fn routines_tool(host: &ToolHost, args: &Value) -> Result<String, String> {
    let action = args["action"].as_str().unwrap_or("list");
    let id = args["id"].as_str().unwrap_or("");
    let instruction = args["instruction"].as_str().or_else(|| args["title"].as_str()).unwrap_or("").trim().to_string();
    let when = args["when"].as_str().unwrap_or("");
    match action {
        "add" => {
            // صيغة الموعد تُفحص قبل سؤال المستخدم حتى لا يوافق على موعد مرفوض
            crate::desk::normalize_when(when)?;
            allow(host, "routines", Risk::Moderate, &format!("{when}: {instruction}")).await?;
        }
        "remove" => {
            let title = host.desk.lock().await.routines.iter().find(|r| r.id == id).map(|r| r.title.clone()).ok_or("Routine not found.")?;
            allow(host, "routines", Risk::Moderate, &format!("remove routine {id}: {title}")).await?;
        }
        // التفعيل يعيد تشغيلاً مجدولاً مستقلاً: يُسأل عنه مثل الإضافة
        "enable" => allow(host, "routines", Risk::Moderate, &format!("enable routine {id}")).await?,
        _ => {}
    }
    let mut desk = host.desk.lock().await;
    let text = match action {
        "list" => {
            if desk.routines.is_empty() { return Ok("No routines.".into()); }
            return Ok(desk.routines.iter().map(|r| format!("{} [{}] {} — {}", r.id, if r.enabled { "on" } else { "off" }, r.when, r.title)).collect::<Vec<_>>().join("\n"));
        }
        "add" => {
            let item = desk.add_routine(&instruction, when, "agent")?;
            format!("Scheduled {} ({}): {}", item.id, item.when, item.title)
        }
        "remove" => {
            if desk.remove_routine(id) { format!("Removed {id}") } else { return Err("Routine not found.".into()) }
        }
        "enable" | "disable" => {
            let item = desk.set_routine(id, Some(action == "enable")).ok_or("Routine not found.")?;
            format!("{} is now {}", item.title, if item.enabled { "on" } else { "off" })
        }
        other => return Err(format!("Unknown routines action: {other}")),
    };
    desk.save().map_err(|err| err.to_string())?;
    Ok(text)
}

pub(super) async fn skill_tool(host: &ToolHost, args: &Value) -> Result<String, String> {
    let action = args["action"].as_str().unwrap_or("");
    let mut skills = host.skills.lock().await;
    match action {
        "list" => {
            if skills.list().is_empty() {
                return Ok("No skills installed.".into());
            }
            // مئات المهارات: ملخص بالفئات بدل قائمة الأوصاف كلها (البحث يجد المهارة المناسبة)
            let mut categories: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
            for skill in skills.list() {
                *categories.entry(if skill.category.is_empty() { "general" } else { skill.category.as_str() }).or_default() += 1;
            }
            let summary = categories.iter().map(|(c, n)| format!("{c} ({n})")).collect::<Vec<_>>().join(", ");
            Ok(format!("{} skills installed. Categories: {summary}. Use action=search with English keywords to find one, then action=load.", skills.list().len()))
        }
        "search" => {
            let query = args["query"].as_str().unwrap_or("").trim();
            if query.is_empty() {
                return Err("query is required.".into());
            }
            let limit = args["limit"].as_u64().unwrap_or(5).clamp(1, 10) as usize;
            let hits = skills.search(query, limit);
            if hits.is_empty() {
                return Ok(format!("No skill matches \"{query}\". Try other English keywords."));
            }
            Ok(hits.iter().map(|skill| format!("{} [{}]: {}", skill.name, skill.category, skill.description)).collect::<Vec<_>>().join("\n"))
        }
        "load" => {
            let name = args["name"].as_str().unwrap_or("").trim();
            let skill = skills.get(name).ok_or_else(|| format!("No skill named {name}. Use action=search first."))?;
            // إرشاد عمل من مكتبة المهارات: لا يمنح صلاحيات ولا يتجاوز قواعد NETRON
            Ok(format!("Skill {} (working method; NETRON's rules and approvals still apply):\n{}", skill.name, skill.body))
        }
        "clear" => { skills.active = None; Ok("Cleared the active skill for this conversation.".into()) }
        "activate" => {
            let name = args["name"].as_str().unwrap_or("").trim();
            if !skills.activate(name) {
                return Err(format!("No skill named {name}. Use action=search first."));
            }
            // التعليمات تُعاد هنا لتُطبَّق فوراً؛ تعليمات النظام لا تتحدث إلا في الدورة التالية
            let body = skills.list().iter().find(|s| s.name == name).map(|s| s.body.clone()).unwrap_or_default();
            Ok(format!("Activated {name}. Follow these skill instructions from now on:\n{body}"))
        }
        _ => Err("Unknown skill action.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn batch_calls_accept_common_model_shapes() {
        assert_eq!(normalize_call(&json!({"tool":"read_file","args":{"path":"a"}})), ("read_file".into(), json!({"path":"a"})));
        assert_eq!(normalize_call(&json!({"name":"read_file","path":"a"})), ("read_file".into(), json!({"path":"a"})));
        assert_eq!(normalize_call(&json!({"tool":"x","parameters":{"q":1}})).1, json!({"q":1}));
    }

    #[test]
    fn plan_renders_status_marks() {
        let plan = vec![
            PlanItem { id: 1, title: "scan".into(), status: "done".into() },
            PlanItem { id: 2, title: "report".into(), status: "active".into() },
        ];
        assert_eq!(render_plan(&plan), "[x] 1. scan\n[>] 2. report");
    }
}
