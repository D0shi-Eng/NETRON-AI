//! المسار الفوري لأوامر الفتح: لا يستدعي أي نموذج، ويمر بالأداة وبوابة الأذونات نفسها.
//! الأدوات مضبوطة على «deny» فلا يُفتح شيء فعلاً أثناء الاختبار، وبيت مؤقت معزول.

use netron_core::Runtime;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Instant;

async fn runtime() -> (Arc<Runtime>, std::path::PathBuf) {
    let home = std::env::temp_dir().join(format!("netron-quick-{}", uuid::Uuid::new_v4()));
    let runtime = Runtime::open(home.clone());
    let mut settings = serde_json::to_value(runtime.settings().await).unwrap();
    settings["providers"]["active"] = json!({ "providerId": "reflex", "model": "reflex" });
    settings["agents"]["toolPolicy"]["open_url"] = json!("deny");
    settings["agents"]["toolPolicy"]["computer"] = json!("deny");
    runtime.save_settings(settings).await.unwrap();
    (runtime, home)
}

async fn ask(runtime: &Arc<Runtime>, text: &str) -> (String, Vec<Value>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let reply = runtime.chat(text, None, move |event: Value| seen.lock().unwrap().push(event)).await;
    let list = events.lock().unwrap().clone();
    (reply, list)
}

fn routes(events: &[Value]) -> Vec<String> {
    events.iter().filter(|e| e["type"] == "route").map(|e| e["providerId"].as_str().unwrap_or("").to_string()).collect()
}

#[tokio::test]
async fn plain_open_commands_run_instantly_through_the_permission_gate() {
    let (runtime, home) = runtime().await;
    let start = Instant::now();
    let (reply, events) = ask(&runtime, "افتح لي اليوتيوب عن طريق المتصفح قوقل").await;
    assert!(start.elapsed().as_secs_f64() < 3.0, "took {:?}", start.elapsed());
    assert_eq!(routes(&events).last().map(String::as_str), Some("netron"), "{events:?}");
    assert!(events.iter().any(|e| e["type"] == "tool-start" && e["name"] == "open_url"));
    // السياسة رفضت: يُقال ذلك بصدق، ولا يُدّعى فتح
    assert!(reply.starts_with("لم أفتح YouTube"), "{reply}");
    assert!(events.iter().any(|e| e["type"] == "turn-stop" && e["denied"] == 1));

    let (reply, events) = ask(&runtime, "افتح التلقرام من سطح المكتب").await;
    assert!(events.iter().any(|e| e["type"] == "tool-start" && e["name"] == "computer"), "{events:?}");
    assert!(reply.starts_with("لم أفتح Telegram"), "{reply}");
    let _ = std::fs::remove_dir_all(home);
}

#[tokio::test]
async fn anything_else_still_goes_to_the_agent() {
    let (runtime, home) = runtime().await;
    let (_, events) = ask(&runtime, "افتح اليوتيوب وابحث عن أغاني فيروز").await;
    assert!(!routes(&events).iter().any(|r| r == "netron"), "{events:?}");
    let _ = std::fs::remove_dir_all(home);
}
