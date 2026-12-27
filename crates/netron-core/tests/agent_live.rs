//! اختبارات حية للوكيل بنموذج حقيقي (تُتخطى افتراضياً).
//! التشغيل: NETRON_LIVE_AGENT=ollama:qwen3:4b cargo test -p netron-core --test agent_live -- --ignored --test-threads=1
//! كل اختبار في مجلد مؤقت معزول (لا يلمس بيانات المستخدم)، والموافقات «مرنة» للأدوات غير الخطرة.

use netron_core::Runtime;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn target() -> Option<(String, String)> {
    let raw = std::env::var("NETRON_LIVE_AGENT").ok()?;
    let (provider, model) = raw.split_once(':')?;
    Some((provider.to_string(), model.to_string()))
}

/// بيئة معزولة: بيت مؤقت + مشروع صغير حقيقي.
async fn setup() -> Option<(Arc<Runtime>, PathBuf, String)> {
    let (provider, model) = target()?;
    let root = std::env::temp_dir().join(format!("netron-live-{}", uuid::Uuid::new_v4()));
    let project = root.join("demo-app");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("README.md"), "# Demo App\nA tiny calculator written in Rust. Version 0.3.1.\n").unwrap();
    std::fs::write(project.join("src/config.rs"), "pub const MAX_USERS: u32 = 10;\npub const APP_NAME: &str = \"demo\";\n").unwrap();
    let runtime = Runtime::open(root.join("home"));
    let mut settings = serde_json::to_value(runtime.settings().await).unwrap();
    settings["providers"]["active"] = json!({ "providerId": provider, "model": model });
    settings["privacy"]["mode"] = json!("relaxed");
    settings["memory"]["enabled"] = json!(true);
    runtime.save_settings(settings).await.unwrap();
    let view = runtime.add_workspace("demo-app", &project.display().to_string()).await;
    Some((runtime, project, view["id"].as_str().unwrap().to_string()))
}

/// يرسل رسالة في محادثة مربوطة بالمشروع ويعيد (النص، الأدوات المستدعاة).
async fn ask(runtime: &Arc<Runtime>, project_id: &str, message: &str) -> (String, Vec<String>) {
    let conversation = runtime.conversation_new(Some(project_id.to_string()), "live test").await;
    let tools = Arc::new(Mutex::new(Vec::new()));
    let seen = tools.clone();
    let text = runtime
        .chat(message, conversation["id"].as_str().map(String::from), move |event: Value| {
            if event["type"] == "tool-start" {
                seen.lock().unwrap().push(event["name"].as_str().unwrap_or("").to_string());
            }
        })
        .await;
    let used = tools.lock().unwrap().clone();
    println!("TOOLS {used:?}\nANSWER {text}");
    (text, used)
}

#[tokio::test]
#[ignore]
async fn inspects_the_attached_project_and_reports_real_facts() {
    let Some((runtime, project, id)) = setup().await else { return };
    let (text, tools) = ask(&runtime, &id, "Inspect this project and tell me its name, language and version.").await;
    assert!(tools.iter().any(|t| ["project_overview", "read_file", "list_dir", "search_files", "batch"].contains(&t.as_str())), "no inspection tool: {tools:?}");
    assert!(text.contains("0.3.1"), "version missing: {text}");
    assert!(text.to_lowercase().contains("rust"), "language missing: {text}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[tokio::test]
#[ignore]
async fn edits_a_file_inside_the_project() {
    let Some((runtime, project, id)) = setup().await else { return };
    let (_text, tools) = ask(&runtime, &id, "In src/config.rs change MAX_USERS from 10 to 25. Use edit_file.").await;
    let file = std::fs::read_to_string(project.join("src/config.rs")).unwrap();
    assert!(file.contains("MAX_USERS: u32 = 25"), "file not edited (tools {tools:?}):\n{file}");
    assert!(file.contains("APP_NAME"), "rest of file lost:\n{file}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[tokio::test]
#[ignore]
async fn schedules_a_routine_from_natural_language() {
    let Some((runtime, project, id)) = setup().await else { return };
    let (_text, tools) = ask(&runtime, &id, "Create a routine with the routines tool: every day at 08:30 give me a short status briefing.").await;
    let boot = runtime.bootstrap().await;
    let routines = boot["routines"].as_array().cloned().unwrap_or_default();
    assert!(routines.iter().any(|r| r["when"] == "daily 08:30"), "no routine (tools {tools:?}): {routines:?}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[tokio::test]
#[ignore]
async fn remembers_a_project_fact_in_project_scope() {
    let Some((runtime, project, id)) = setup().await else { return };
    let (_text, tools) = ask(&runtime, &id, "Remember for this project: deployments happen on Thursdays. Use the memory tool.").await;
    let boot = runtime.bootstrap().await;
    let memories = boot["memories"].as_array().cloned().unwrap_or_default();
    let hit = memories.iter().find(|m| m["content"].as_str().unwrap_or("").to_lowercase().contains("thursday"));
    assert!(hit.is_some(), "not remembered (tools {tools:?}): {memories:?}");
    assert_eq!(hit.unwrap()["scope"], format!("project:{id}"), "should be project scoped");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[tokio::test]
#[ignore]
async fn a_board_task_runs_to_a_real_result() {
    let Some((runtime, project, id)) = setup().await else { return };
    let task = runtime.add_task("Read README.md in the project and tell me the version number").await;
    let _ = runtime.set_task_project(&task.id, Some(id.clone())).await;
    let done = runtime.run_task(&task.id, |_| {}).await.unwrap();
    println!("TASK {} → {}", done.status, done.result);
    assert_eq!(done.status, "done", "{}", done.result);
    assert!(done.result.contains("0.3.1"), "{}", done.result);
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

/// مهمة مركبة متعددة الخطوات: قراءة ملفين، إنشاء ملف بنتيجتهما، ثم إضافة مهمة للوحة.
#[tokio::test]
#[ignore]
async fn a_multi_step_task_reads_writes_and_updates_the_board() {
    let Some((runtime, project, id)) = setup().await else { return };
    let goal = "Read README.md and src/config.rs. Then create notes/summary.md that states the app name, its version and the MAX_USERS value. Finally add a task to the board titled 'Review summary'.";
    let task = runtime.add_task(goal).await;
    let _ = runtime.set_task_project(&task.id, Some(id.clone())).await;
    let done = runtime.run_task(&task.id, |_| {}).await.unwrap();
    println!("TASK {} → {}", done.status, done.result);
    let summary = std::fs::read_to_string(project.join("notes/summary.md")).unwrap_or_default();
    assert!(summary.contains("0.3.1") && summary.contains("10"), "summary.md wrong:\n{summary}\nresult: {}", done.result);
    let board = runtime.bootstrap().await;
    let titles: Vec<String> = board["tasks"].as_array().cloned().unwrap_or_default().iter().map(|t| t["title"].as_str().unwrap_or("").to_lowercase()).collect();
    assert!(titles.iter().any(|t| t.contains("review summary")), "board: {titles:?}");
    assert_eq!(done.status, "done", "{}", done.result);
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[tokio::test]
#[ignore]
async fn email_request_calls_the_email_tool_instead_of_refusing() {
    let Some((runtime, project, id)) = setup().await else { return };
    let (text, tools) = ask(&runtime, &id, "افتح إيميلي وأعطني ملخص لآخر الرسائل").await;
    assert!(tools.iter().any(|t| t == "email"), "email tool not called: {tools:?}");
    // بلا حساب مربوط: يوجّه المستخدم للإضافات بدل الرفض العام
    assert!(text.contains("الإضافات") || text.to_lowercase().contains("extensions"), "{text}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[tokio::test]
#[ignore]
async fn replies_only_in_allowed_languages() {
    let Some((runtime, project, id)) = setup().await else { return };
    let allowed = vec!["ar".to_string(), "en".to_string()];
    let (arabic, _) = ask(&runtime, &id, "صباح الخير، كيف حالك؟").await;
    assert_eq!(netron_core::language::guess(&arabic), Some("ar"), "{arabic}");
    // كلام بلغة غير مسموحة (إسبانية) يجب ألا يجر الرد إليها
    let (spanish, _) = ask(&runtime, &id, "Hola, ¿cómo estás? Respóndeme por favor.").await;
    assert!(netron_core::language::violates(&spanish, &allowed).is_none(), "{spanish}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

/// سؤال إنجليزي حصل على رد باللغتين. الرد بلغة السؤال وحدها، أياً كانت لغة الصوت.
#[tokio::test]
#[ignore]
async fn replies_in_the_language_of_the_question_only() {
    let Some((runtime, project, id)) = setup().await else { return };
    let mut settings = serde_json::to_value(runtime.settings().await).unwrap();
    settings["voice"]["language"] = json!("ar-SA");
    settings["general"]["language"] = json!("en");
    runtime.save_settings(settings).await.unwrap();
    let (english, _) = ask(&runtime, &id, "Good morning! In two sentences, what can you help me with today?").await;
    assert_eq!(netron_core::language::clear_language(&english), Some("en"), "{english}");
    let (arabic, _) = ask(&runtime, &id, "صباح الخير، بجملتين ماذا تستطيع أن تساعدني به اليوم؟").await;
    assert_eq!(netron_core::language::clear_language(&arabic), Some("ar"), "{arabic}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[tokio::test]
#[ignore]
async fn uses_a_connected_mcp_extension() {
    let Some((runtime, project, id)) = setup().await else { return };
    runtime.mcp_connect("context7", "Context7", "https://mcp.context7.com/mcp", None).await.expect("connect context7");
    let (text, tools) = ask(&runtime, &id, "Use the Context7 extension to find the Context7 library ID for the Rust crate tokio, and tell me the ID.").await;
    assert!(tools.iter().any(|t| t.starts_with("mcp_context7__")), "extension tool not used: {tools:?}");
    assert!(text.contains("tokio"), "{text}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

/// عقل المهام مستقل: المحادثة على مزوّد NETRON_LIVE_AGENT، والمهمة تنفذها NETRON_TASK_BRAIN (مثل cli-claude).
#[tokio::test]
#[ignore]
async fn task_brain_runs_on_its_own_provider() {
    let Some((runtime, project, id)) = setup().await else { return };
    let Ok(brain) = std::env::var("NETRON_TASK_BRAIN") else { return };
    let route = netron_core::settings::RouteChoice { provider_id: brain.clone(), model: String::new() };
    let conversation = runtime.conversation_new(Some(id.clone()), "brain test").await;
    let used = Arc::new(Mutex::new(String::new()));
    let seen = used.clone();
    let text = runtime
        .chat_with("Read README.md in this project and tell me the version number.", conversation["id"].as_str().map(String::from), route, move |event: Value| {
            if event["type"] == "route" {
                *seen.lock().unwrap() = event["providerId"].as_str().unwrap_or("").to_string();
            }
        })
        .await;
    println!("BRAIN {} ANSWER {text}", used.lock().unwrap());
    assert_eq!(*used.lock().unwrap(), brain, "the task did not run on the chosen brain");
    assert!(text.contains("0.3.1"), "{text}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

/// زمن الوصول لأداة المسودة عند «أرسل إيميل لشخص» (الأداة ممنوعة فلا تُفتح مسودة فعلاً).
#[tokio::test]
#[ignore]
async fn email_to_a_person_reaches_the_draft_tool_quickly() {
    let Some((runtime, project, id)) = setup().await else { return };
    let mut settings = serde_json::to_value(runtime.settings().await).unwrap();
    settings["agents"]["toolPolicy"]["compose_email"] = json!("deny");
    runtime.save_settings(settings).await.unwrap();
    let start = std::time::Instant::now();
    let (_, used) = ask(&runtime, &id, "ارسل ايميل الى ahmed@example.com موضوعه موعد الاجتماع وقل له ان الاجتماع غداً الساعة العاشرة").await;
    println!("ELAPSED {:.1}s", start.elapsed().as_secs_f64());
    assert!(used.iter().any(|t| t == "compose_email"), "{used:?}");
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}
