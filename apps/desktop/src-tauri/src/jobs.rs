//! أوامر المهام والروتينات والصوت الحي و ElevenLabs، وحلقة جدولة الروتينات.
//! كل حدث خلفي (موافقة، تغيّر مهمة، صوت حي) يصل للواجهة على قناة "agent".

use crate::AppState;
use netron_core::Runtime;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

fn emitter(app: &AppHandle) -> Arc<dyn Fn(Value) + Send + Sync> {
    let app = app.clone();
    Arc::new(move |event: Value| {
        let _ = app.emit("agent", event);
    })
}

#[tauri::command]
pub async fn memory_add(state: tauri::State<'_, AppState>, content: String, project_id: Option<String>) -> Result<Value, String> {
    state.runtime.memory_add(&content, project_id.as_deref()).await
}

#[tauri::command]
pub async fn memory_forget(state: tauri::State<'_, AppState>, id: String) -> Result<bool, String> {
    state.runtime.memory_forget(&id).await
}

/// يوقف مهمة لوحة جارية؛ حالتها الجديدة تصل على قناة "agent".
#[tauri::command]
pub async fn task_cancel(state: tauri::State<'_, AppState>, id: String) -> Result<bool, String> {
    Ok(state.runtime.cancel_task(&id).await)
}

/// يفعّل مهارة أو يلغيها (name = null).
#[tauri::command]
pub async fn skill_set(state: tauri::State<'_, AppState>, name: Option<String>) -> Result<Value, String> {
    state.runtime.set_skill(name.as_deref()).await
}

#[tauri::command]
pub async fn tasks_remove(state: tauri::State<'_, AppState>, id: String) -> Result<bool, String> {
    Ok(state.runtime.remove_task(&id).await)
}

#[tauri::command]
pub async fn tasks_project(state: tauri::State<'_, AppState>, id: String, project_id: Option<String>) -> Result<Value, String> {
    let item = state.runtime.set_task_project(&id, project_id).await.ok_or("Task not found.")?;
    serde_json::to_value(item).map_err(|err| err.to_string())
}

/// يبدأ تنفيذ مهمة في الخلفية ويعود فوراً؛ التقدم يصل على قناة "agent".
#[tauri::command]
pub async fn tasks_run(app: AppHandle, state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    let runtime = state.runtime.clone();
    let emit = emitter(&app);
    tauri::async_runtime::spawn(async move {
        let forward = emit.clone();
        if let Err(message) = runtime.run_task(&id, move |event| forward(event)).await {
            emit(json!({ "type": "error", "id": id, "message": message }));
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn routine_run(app: AppHandle, state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    let runtime = state.runtime.clone();
    let emit = emitter(&app);
    tauri::async_runtime::spawn(async move {
        let forward = emit.clone();
        match runtime.run_routine_now(&id, move |event| forward(event)).await {
            Ok((ok, text)) => emit(json!({ "type": "routine", "id": id, "ok": ok, "text": text })),
            Err(message) => emit(json!({ "type": "error", "id": id, "message": message })),
        }
    });
    Ok(())
}

/// حلقة الجدولة: كل 30 ثانية تُنفَّذ الروتينات التي حان موعدها فعلاً.
pub fn start_scheduler(app: AppHandle, runtime: Arc<Runtime>) {
    tauri::async_runtime::spawn(async move {
        // المهام التي قطعها إغلاق التطبيق تُستأنف بعد الإقلاع بقليل (بعد جاهزية المزوّدين)
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        for id in runtime.resumable_tasks().await {
            let emit = emitter(&app);
            let runtime = runtime.clone();
            tauri::async_runtime::spawn(async move {
                let forward = emit.clone();
                if let Err(message) = runtime.run_task(&id, move |event| forward(event)).await {
                    emit(json!({ "type": "error", "message": message }));
                }
            });
        }
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            for routine in runtime.due_routines().await {
                if runtime.routine_busy(&routine.id).await {
                    continue;
                }
                let emit = emitter(&app);
                let runtime = runtime.clone();
                tauri::async_runtime::spawn(async move {
                    let forward = emit.clone();
                    let (ok, text) = runtime.run_routine(&routine, move |event| forward(event)).await;
                    emit(json!({ "type": "routine", "id": routine.id, "title": routine.title, "ok": ok, "text": text }));
                });
            }
        }
    });
}

/// «تجربة الصوت»: عبارة بلغة الصوت المختارة.
#[tauri::command]
pub async fn voice_test(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    use base64::Engine;
    let (mime, bytes) = state.runtime.voice_test().await?;
    Ok(json!({ "mime": mime, "audioBase64": base64::engine::general_purpose::STANDARD.encode(bytes) }))
}

#[tauri::command]
pub async fn eleven_voices(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    serde_json::to_value(state.runtime.eleven_voices().await?).map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn live_start(app: AppHandle, state: tauri::State<'_, AppState>, opening: Option<String>, session: Option<String>) -> Result<(), String> {
    state.runtime.live_start_with(emitter(&app), opening, session).await
}

#[tauri::command]
pub fn live_stop(state: tauri::State<'_, AppState>) -> bool {
    state.runtime.live_stop()
}

#[tauri::command]
pub async fn live_share_image(state: tauri::State<'_, AppState>, image: netron_core::providers::ImagePart, caption: Option<String>) -> Result<(), String> {
    state.runtime.live_share_image(image, caption.as_deref().unwrap_or(""))
}

/// صورة أُفلتت على النافذة: تُقرأ هنا وتُصغَّر في الواجهة قبل الإرسال.
#[tauri::command]
pub async fn image_file(state: tauri::State<'_, AppState>, path: String) -> Result<netron_core::providers::ImagePart, String> {
    let checked = crate::guard::check_image_path(&path, &state.runtime.home)?;
    netron_core::providers::image_from_file(&checked)
}

#[tauri::command]
pub fn live_screen(state: tauri::State<'_, AppState>, on: bool) -> Result<bool, String> {
    state.runtime.live_screen(on)
}

#[tauri::command]
pub fn live_screen_status(state: tauri::State<'_, AppState>) -> bool {
    state.runtime.live_screen_on()
}

#[tauri::command]
pub fn live_status(state: tauri::State<'_, AppState>) -> bool {
    state.runtime.live_running()
}
