//! أوامر المحادثات والمشاريع: إنشاء، فتح، إعادة تسمية، حذف، واختيار مجلد.

use crate::AppState;
use serde_json::Value;

#[tauri::command]
pub async fn conversations_list(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    Ok(state.runtime.conversations().await)
}

#[tauri::command]
pub async fn conversation_new(state: tauri::State<'_, AppState>, project_id: Option<String>, title: Option<String>) -> Result<Value, String> {
    Ok(state.runtime.conversation_new(project_id, title.as_deref().unwrap_or("")).await)
}

#[tauri::command]
pub async fn conversation_open(state: tauri::State<'_, AppState>, id: String) -> Result<Value, String> {
    Ok(state.runtime.conversation_open(&id).await)
}

#[tauri::command]
pub async fn conversation_rename(state: tauri::State<'_, AppState>, id: String, title: String) -> Result<bool, String> {
    Ok(state.runtime.conversation_rename(&id, &title).await)
}

#[tauri::command]
pub async fn conversation_delete(state: tauri::State<'_, AppState>, id: String) -> Result<bool, String> {
    Ok(state.runtime.conversation_delete(&id).await)
}

/// منتقي المجلدات: نافذة مستكشف ويندوز الحديثة مباشرة، مملوكة لنافذة التطبيق؛ null عند الإلغاء.
#[tauri::command]
pub async fn pick_folder(window: tauri::WebviewWindow, title: Option<String>) -> Result<Option<String>, String> {
    let dialog = rfd::AsyncFileDialog::new().set_title(title.as_deref().unwrap_or("NETRON")).set_parent(&window);
    Ok(dialog.pick_folder().await.map(|folder| folder.path().display().to_string()))
}
