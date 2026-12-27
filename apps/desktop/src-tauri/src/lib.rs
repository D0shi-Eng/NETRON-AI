/**
 * نافذة نترون: أوامر الواجهة، الصينية، الاختصار العام، والتشغيل مع النظام.
 * لا يوجد خادم ويب يفتحه المستخدم. النافذة هي المنتج.
 */
use base64::Engine;
use netron_core::Runtime;
use serde_json::{json, Value};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};

mod conversations;
mod guard;
mod hotkey;
mod jobs;
mod telegram;
mod window;

pub(crate) struct AppState {
    runtime: Arc<Runtime>,
    /// آخر حالة لتجهيز التعرف على الكلام: قد تصل قبل أن تستمع الواجهة فتُعاد لها مع bootstrap.
    speech: std::sync::Mutex<Value>,
    /// حفظ واحد في كل مرة: نافذة تأكيد مفتوحة لا يتجاوزها حفظ ثانٍ.
    saving: tokio::sync::Mutex<()>,
}

#[tauri::command]
async fn bootstrap(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<Value, String> {
    use tauri_plugin_autostart::ManagerExt;
    let mut data = state.runtime.bootstrap().await;
    if let Some(map) = data.as_object_mut() {
        map.insert("speech".into(), state.speech.lock().map(|s| s.clone()).unwrap_or_default());
        map.insert("hotkeyError".into(), json!(app.state::<hotkey::Hotkey>().error()));
        // الحالة الفعلية في النظام لا ما حُفظ: قد يعطّلها المستخدم من إعدادات ويندوز
        map.insert("autostart".into(), json!(app.autolaunch().is_enabled().unwrap_or(false)));
    }
    Ok(data)
}

#[tauri::command]
async fn save_settings(window: tauri::WebviewWindow, state: tauri::State<'_, AppState>, settings: Value) -> Result<Value, String> {
    let _one = state.saving.lock().await;
    let app = window.app_handle();
    let old = state.runtime.settings().await;
    let current = serde_json::to_value(&old).map_err(|err| err.to_string())?;
    let changes = guard::sensitive_changes(&current, &settings);
    if !changes.is_empty() && !confirm(&window, &format!("Apply these changes? They decide which programs NETRON runs or where your messages and keys are sent.\n\n{}", changes.join("\n"))).await {
        return Err("Declined: the settings were not changed.".into());
    }
    // الاختصار يُسجَّل قبل الحفظ: اختصار مرفوض لا يُحفظ كأنه يعمل
    let hotkey = app.state::<hotkey::Hotkey>();
    let wanted = settings.pointer("/wake/hotkey").and_then(Value::as_str).filter(|h| *h != old.wake.hotkey).map(String::from);
    if let Some(wanted) = &wanted {
        hotkey.apply(app, wanted)?;
    }
    let saved = match state.runtime.save_settings(settings).await {
        Ok(saved) => saved,
        Err(err) => {
            if wanted.is_some() {
                let _ = hotkey.apply(app, &old.wake.hotkey);
            }
            return Err(err);
        }
    };
    app.state::<window::Shell>().set_language(saved.general.language == "ar");
    serde_json::to_value(saved).map_err(|err| err.to_string())
}

/// سؤال نعم/لا في نافذة نظام أصلية: الواجهة لا تستطيع الإجابة عنه.
async fn confirm(window: &tauri::WebviewWindow, text: &str) -> bool {
    let answer = rfd::AsyncMessageDialog::new()
        .set_title("NETRON")
        .set_description(text)
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .set_parent(window)
        .show()
        .await;
    answer == rfd::MessageDialogResult::Yes
}

/// يضيف معرّف الطلب إلى الحدث.
fn tag_request(mut event: Value, request: &str) -> Value {
    if let Some(map) = event.as_object_mut() {
        map.insert("requestId".into(), Value::String(request.to_string()));
    }
    event
}

#[tauri::command]
async fn chat_send(app: AppHandle, state: tauri::State<'_, AppState>, message: String, session_id: Option<String>, request_id: Option<String>, voice: Option<bool>, images: Option<Vec<netron_core::providers::ImagePart>>) -> Result<String, String> {
    let runtime = state.runtime.clone();
    // كل حدث يحمل معرّف الطلب: الواجهة تتجاهل أحداث المحادثات الأخرى الجارية بالتوازي
    // (كان البث العام يخلط محادثتين ويبدّل المحادثة النشطة عند حدث «session» غريب).
    let request = request_id.unwrap_or_default();
    let spoke = Arc::new(AtomicBool::new(false));
    let send = {
        let (app, request) = (app.clone(), request.clone());
        move |event| {
            let _ = app.emit("chat", tag_request(event, &request));
        }
    };
    let emit = {
        let (send, spoke) = (send.clone(), spoke.clone());
        move |event| {
            spoke.store(true, Ordering::Relaxed);
            send(event);
        }
    };
    // طلب صوتي: ينفذه «عقل نترون» الذي اختاره المستخدم في صفحة الصوت (إن اختار)، لا مزوّد المحادثة
    let route = if voice.unwrap_or(false) { runtime.settings().await.task_brain_route() } else { None };
    let images = images.unwrap_or_default();
    let turn = async {
        match route {
            Some(route) => runtime.chat_with(&message, session_id, route, emit).await,
            // صور مرفقة من الشاشة الرئيسية/المحادثة: يراها نموذج المحادثة/المهام
            None if !images.is_empty() => runtime.chat_images(&message, session_id, images, emit).await,
            None => runtime.chat(&message, session_id, emit).await,
        }
    };
    let Some(text) = runtime.track(&request, turn).await else {
        send(json!({ "type": "stopped" }));
        return Ok(String::new());
    };
    // رُفض الطلب قبل بدء الدورة (صورة غير صالحة مثلاً): سببه هو النص المعاد
    if !spoke.load(Ordering::Relaxed) && !text.trim().is_empty() {
        send(json!({ "type": "error", "message": text }));
    }
    Ok(text)
}

/// يوقف رداً جارياً؛ الواجهة تتلقى حدث «stopped» لذلك الطلب.
#[tauri::command]
async fn turn_cancel(state: tauri::State<'_, AppState>, request_id: String) -> Result<bool, String> {
    Ok(state.runtime.cancel_turn(&request_id).await)
}

#[tauri::command]
async fn email_accounts(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    Ok(state.runtime.email_accounts())
}

#[tauri::command]
async fn email_add_imap(state: tauri::State<'_, AppState>, address: String, host: String, port: u16, password: String) -> Result<Value, String> {
    state.runtime.email_add_imap(&address, &host, port, &password).await
}

#[tauri::command]
async fn email_ms_start(state: tauri::State<'_, AppState>, client_id: String) -> Result<Value, String> {
    state.runtime.email_ms_start(&client_id).await
}

#[tauri::command]
async fn email_ms_finish(state: tauri::State<'_, AppState>, client_id: String, code: Value) -> Result<Value, String> {
    state.runtime.email_ms_finish(&client_id, code).await
}

#[tauri::command]
async fn email_remove(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.runtime.email_remove(&id)
}

#[tauri::command]
async fn email_test(state: tauri::State<'_, AppState>, id: String) -> Result<Value, String> {
    state.runtime.email_test(&id).await
}

#[tauri::command]
async fn mcp_list(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    Ok(state.runtime.mcp_list().await)
}

#[tauri::command]
async fn mcp_connect(state: tauri::State<'_, AppState>, id: String, name: String, url: String, api_key: Option<String>) -> Result<Value, String> {
    state.runtime.mcp_connect(&id, &name, &url, api_key).await
}

#[tauri::command]
async fn mcp_connect_stdio(window: tauri::WebviewWindow, state: tauri::State<'_, AppState>, id: String, name: String, command: String, args: Vec<String>) -> Result<Value, String> {
    // الواجهة لا تُشغّل برنامجاً بنفسها: نافذة نظام أصلية تعرض سطر الأمر بالضبط ويوافق عليها المستخدم
    let line = guard::command_line(&command, &args);
    if !confirm(&window, &format!("Run this local MCP server command?\n\n{line}")).await {
        return Err("Declined: the command was not run.".into());
    }
    state.runtime.mcp_connect_stdio(&id, &name, &command, args).await
}

#[tauri::command]
async fn mcp_remove(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.runtime.mcp_remove(&id).await;
    Ok(())
}

#[tauri::command]
async fn mcp_refresh(state: tauri::State<'_, AppState>, id: String) -> Result<usize, String> {
    state.runtime.mcp_refresh(&id).await
}

/// نترون يتكلم: يصمت الاستماع الدائم حتى لا يسمع صوته.
#[tauri::command]
fn hands_free_mute(state: tauri::State<'_, AppState>, on: bool) {
    state.runtime.hands_free().muted.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// نافذة انتباه: الجملة التالية أمر بلا حاجة لذكر الاسم.
#[tauri::command]
fn hands_free_attend(state: tauri::State<'_, AppState>, seconds: f32) {
    state.runtime.hands_free().attend(seconds);
}

#[tauri::command]
async fn approval_resolve(state: tauri::State<'_, AppState>, id: String, allow: bool) -> Result<bool, String> {
    Ok(state.runtime.resolve(&id, allow).await)
}

#[tauri::command]
async fn tasks_add(state: tauri::State<'_, AppState>, title: String) -> Result<Value, String> {
    serde_json::to_value(state.runtime.add_task(&title).await).map_err(|err| err.to_string())
}

#[tauri::command]
async fn tasks_set(state: tauri::State<'_, AppState>, id: String, done: bool) -> Result<Value, String> {
    let item = state.runtime.update_task(&id, Some(done)).await.ok_or("not found")?;
    serde_json::to_value(item).map_err(|err| err.to_string())
}

#[tauri::command]
async fn providers_detect(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    serde_json::to_value(state.runtime.detect().await).map_err(|err| err.to_string())
}

#[tauri::command]
async fn provider_models(state: tauri::State<'_, AppState>, provider: String) -> Result<Value, String> {
    serde_json::to_value(state.runtime.models(&provider).await).map_err(|err| err.to_string())
}

/// فحص النموذج عند اختياره: كلمة واحدة، لا شيء يُحفظ. يعيد السبب الصريح عند الفشل.
#[tauri::command]
async fn probe_model(state: tauri::State<'_, AppState>, provider: String, model: String) -> Result<Value, String> {
    match state.runtime.probe(&provider, &model, false).await {
        Ok((text, _, ms)) => Ok(serde_json::json!({ "ok": true, "ms": ms as u64, "text": text.chars().take(60).collect::<String>() })),
        Err(err) => Ok(serde_json::json!({ "ok": false, "text": err.chars().take(300).collect::<String>() })),
    }
}

#[tauri::command]
async fn provider_account(state: tauri::State<'_, AppState>, provider: String) -> Result<Value, String> {
    serde_json::to_value(state.runtime.account(&provider).await).map_err(|err| err.to_string())
}

#[tauri::command]
async fn key_set(state: tauri::State<'_, AppState>, account: String, value: String) -> Result<(), String> {
    state.runtime.set_key(&account, &value).await
}

#[tauri::command]
async fn key_delete(state: tauri::State<'_, AppState>, account: String) -> Result<(), String> {
    state.runtime.delete_key(&account).await
}

#[tauri::command]
async fn telegram_test(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    match state.runtime.telegram_username().await {
        Ok(username) => Ok(json!({ "ok": true, "username": username })),
        Err(detail) => Ok(json!({ "ok": false, "detail": detail })),
    }
}

#[tauri::command]
async fn speak(state: tauri::State<'_, AppState>, text: String, language: Option<String>) -> Result<Value, String> {
    match state.runtime.speak_with(&text, language.as_deref()).await {
        Ok((mime, bytes)) => Ok(json!({
            "mime": mime,
            "audioBase64": base64::engine::general_purpose::STANDARD.encode(bytes)
        })),
        Err(err) if err == "system" => Ok(json!({ "system": true })),
        Err(err) => Err(err),
    }
}

/// معاينة صوت من المعرض.
#[tauri::command]
async fn voice_preview(state: tauri::State<'_, AppState>, engine: String, voice: String, text: String) -> Result<Value, String> {
    let (mime, bytes) = state.runtime.preview_voice(&engine, &voice, &text).await?;
    Ok(json!({ "mime": mime, "audioBase64": base64::engine::general_purpose::STANDARD.encode(bytes) }))
}

/// معرض الأصوات العصبية وأصوات OpenAI.
#[tauri::command]
fn voice_gallery() -> Value {
    json!({ "edge": netron_core::voice::VOICE_GALLERY, "openai": netron_core::speech::OPENAI_VOICES })
}

#[tauri::command]
async fn listen_once(state: tauri::State<'_, AppState>, max_secs: Option<f32>) -> Result<Value, String> {
    state.runtime.listen_once(max_secs.unwrap_or(8.0)).await
}

#[tauri::command]
async fn whisper_install(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    state.runtime.ensure_whisper().await
}

#[tauri::command]
async fn tasks_move(state: tauri::State<'_, AppState>, id: String, status: String) -> Result<Value, String> {
    let item = state.runtime.move_task(&id, &status).await.ok_or("not found")?;
    serde_json::to_value(item).map_err(|err| err.to_string())
}

#[tauri::command]
async fn routine_add(state: tauri::State<'_, AppState>, title: String, when: String, category: String) -> Result<Value, String> {
    state.runtime.add_routine(&title, &when, &category).await
}

#[tauri::command]
async fn routine_set(state: tauri::State<'_, AppState>, id: String, enabled: bool) -> Result<Value, String> {
    Ok(state.runtime.set_routine(&id, enabled).await)
}

#[tauri::command]
async fn routine_remove(state: tauri::State<'_, AppState>, id: String) -> Result<bool, String> {
    Ok(state.runtime.remove_routine(&id).await)
}

#[tauri::command]
async fn workspace_add(state: tauri::State<'_, AppState>, name: String, path: String) -> Result<Value, String> {
    guard::check_workspace_path(&path, &state.runtime.home)?;
    Ok(state.runtime.add_workspace(&name, &path).await)
}

#[tauri::command]
async fn workspace_remove(state: tauri::State<'_, AppState>, id: String) -> Result<bool, String> {
    Ok(state.runtime.remove_workspace(&id).await)
}

#[tauri::command]
async fn notice_dismiss(state: tauri::State<'_, AppState>, id: String) -> Result<bool, String> {
    Ok(state.runtime.dismiss_notice(&id).await)
}

#[tauri::command]
async fn emergency_stop(state: tauri::State<'_, AppState>) -> Result<usize, String> {
    Ok(state.runtime.emergency_stop().await)
}

#[tauri::command]
async fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let autolaunch = app.autolaunch();
    if enabled { autolaunch.enable() } else { autolaunch.disable() }.map_err(|err| err.to_string())
}

pub fn run() {
    tauri::Builder::default()
        // يجب أن تكون أول إضافة: النسخة الثانية تخرج هنا قبل فتح بيانات المستخدم أو تشغيل أي خدمة خلفية،
        // فلا تتنافس النسختان على الأسرار والمحادثات ولا تحذف إحداهما مقاطع الاستماع التي تكتبها الأخرى
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| window::reveal(app)))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(window::Shell::default())
        .manage(hotkey::Hotkey::default())
        .setup(|app| {
            let handle = app.handle().clone();
            if let Err(err) = window::build_tray(&handle) {
                eprintln!("tray: {err}");
            }
            // فتح النواة يقرأ القرص ومخزن الأسرار: على خيط الواجهة كان يجمّد النافذة («لا يستجيب»).
            // النافذة تُبنى بعده، فلا يصل أمر من الواجهة قبل جاهزية الحالة.
            std::thread::Builder::new().name("netron-start".into()).spawn(move || start(&handle))?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            save_settings,
            chat_send,
            turn_cancel,
            email_accounts,
            email_add_imap,
            email_ms_start,
            email_ms_finish,
            email_remove,
            email_test,
            mcp_list,
            mcp_connect,
            mcp_connect_stdio,
            mcp_remove,
            mcp_refresh,
            hands_free_mute,
            hands_free_attend,
            approval_resolve,
            tasks_add,
            tasks_set,
            providers_detect,
            provider_models,
            probe_model,
            provider_account,
            key_set,
            key_delete,
            telegram_test,
            speak,
            voice_preview,
            voice_gallery,
            listen_once,
            whisper_install,
            tasks_move,
            routine_add,
            routine_set,
            routine_remove,
            workspace_add,
            workspace_remove,
            emergency_stop,
            notice_dismiss,
            set_autostart,
            conversations::conversations_list,
            conversations::conversation_new,
            conversations::conversation_open,
            conversations::conversation_rename,
            conversations::conversation_delete,
            conversations::pick_folder,
            jobs::skill_set,
            jobs::memory_add,
            jobs::memory_forget,
            jobs::tasks_remove,
            jobs::tasks_project,
            jobs::tasks_run,
            jobs::task_cancel,
            jobs::routine_run,
            jobs::voice_test,
            jobs::eleven_voices,
            jobs::live_start,
            jobs::live_stop,
            jobs::live_status,
            jobs::live_share_image,
            jobs::live_screen,
            jobs::live_screen_status,
            jobs::image_file
        ])
        .run(tauri::generate_context!())
        .expect("تعذّر تشغيل نافذة نترون");
}

/// يفتح النواة ثم النافذة ثم الخدمات الخلفية (على خيط مستقل).
fn start(app: &AppHandle) {
    let runtime = Runtime::open(home_dir());
    app.manage(AppState { runtime: runtime.clone(), speech: std::sync::Mutex::new(Value::Null), saving: tokio::sync::Mutex::new(()) });
    let settings = tauri::async_runtime::block_on(runtime.settings());
    app.state::<window::Shell>().set_language(settings.general.language == "ar");
    // الخطأ محفوظ في الحالة ويصل الواجهة مع bootstrap
    if let Err(err) = app.state::<hotkey::Hotkey>().apply(app, &settings.wake.hotkey) {
        eprintln!("hotkey: {err}");
    }
    if let Err(err) = window::open_main(app, runtime.home.clone()) {
        rfd::MessageDialog::new().set_title("NETRON").set_description(format!("NETRON could not open its window.\n\n{err}")).set_level(rfd::MessageLevel::Error).show();
        app.exit(1);
        return;
    }
    start_services(app, &runtime);
}

/// التعرف على الكلام، الجدولة، الاستماع الدائم، قراءات النظام، وتيليجرام.
fn start_services(app: &AppHandle, runtime: &Arc<Runtime>) {
    // تجهيز التعرف المحلي على الكلام عند أول تشغيل، إن كانت الإعدادات تستخدمه (التنزيل كبير)
    let (handle, voice) = (app.clone(), runtime.clone());
    tauri::async_runtime::spawn(async move {
        if !voice.wants_whisper().await {
            return;
        }
        speech_status(&handle, json!({ "state": "preparing" }));
        let status = match voice.ensure_whisper().await {
            Ok(info) => json!({ "state": "ready", "info": info }),
            Err(err) => json!({ "state": "failed", "error": err }),
        };
        speech_status(&handle, status);
    });
    let warm = runtime.clone();
    tauri::async_runtime::spawn(async move { warm.warm_voice().await });
    jobs::start_scheduler(app.clone(), runtime.clone());
    // الاستماع الحي الدائم: ميكروفون مفتوح + كاشف كلام، يرسل «hearing» عند التنبيه/التصفيق/الأمر
    let (handle, hearing) = (app.clone(), runtime.clone());
    tauri::async_runtime::spawn(async move {
        hearing.hands_free_start(Arc::new(move |event| {
            let _ = handle.emit("hearing", event);
        }));
    });
    let (handle, sensors) = (app.clone(), runtime.clone());
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let payload = sensors.sensor_payload().await;
            let _ = handle.emit("sensors", payload);
        }
    });
    tauri::async_runtime::spawn(telegram::run(app.clone(), runtime.clone()));
}

fn speech_status(app: &AppHandle, status: Value) {
    if let Ok(mut slot) = app.state::<AppState>().speech.lock() {
        *slot = status.clone();
    }
    let _ = app.emit("voice-status", status);
}

fn home_dir() -> std::path::PathBuf {
    if let Ok(home) = std::env::var("NETRON_HOME") {
        if !home.is_empty() {
            return std::path::PathBuf::from(home);
        }
    }
    let base = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(base).join(".netron")
}
