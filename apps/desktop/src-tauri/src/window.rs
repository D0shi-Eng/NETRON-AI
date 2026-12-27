//! نافذة التطبيق: تُبنى بعد جاهزية النواة، وتُخفى إلى صينية النظام عند الإغلاق، وتُعلم الواجهة إن كانت ظاهرة.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry};

/// ملف يدل على أن المستخدم أُخبر مرة بأن الإغلاق يُبقي نترون في الصينية.
const TRAY_NOTICE: &str = "tray-notice-shown";

/// عناصر قائمة الصينية (لتبديل لغتها) وآخر حالة ظهور أُرسلت للواجهة.
#[derive(Default)]
pub struct Shell {
    tray: std::sync::Mutex<Option<(MenuItem<Wry>, MenuItem<Wry>)>>,
    hidden: AtomicBool,
}

impl Shell {
    fn has_tray(&self) -> bool {
        self.tray.lock().is_ok_and(|t| t.is_some())
    }

    /// لغة القائمة تتبع لغة الواجهة.
    pub fn set_language(&self, arabic: bool) {
        if let Ok(Some((show, quit))) = self.tray.lock().as_deref() {
            let _ = show.set_text(if arabic { "إظهار نترون" } else { "Show NETRON" });
            let _ = quit.set_text(if arabic { "إنهاء" } else { "Quit" });
        }
    }

    /// يخبر الواجهة بتغيّر الظهور فقط (توقف الرسم ثلاثي الأبعاد حين لا يراها أحد).
    fn visibility(&self, app: &AppHandle, visible: bool) {
        if self.hidden.swap(!visible, Ordering::Relaxed) == visible {
            let _ = app.emit("window-visible", visible);
        }
    }
}

/// صينية النظام. تعذّرها لا يمنع التشغيل، لكن الإغلاق عندها ينهي التطبيق فعلاً.
pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show NETRON", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut tray = TrayIconBuilder::new().menu(&menu).tooltip("NETRON").on_menu_event(|app, event| match event.id().as_ref() {
        "show" => reveal(app),
        "quit" => app.exit(0),
        _ => {}
    });
    if let Some(icon) = app.default_window_icon().cloned() {
        tray = tray.icon(icon);
    }
    tray.build(app)?;
    if let Ok(mut slot) = app.state::<Shell>().tray.lock() {
        *slot = Some((show, quit));
    }
    Ok(())
}

/// يُظهر النافذة الرئيسية ويركّز عليها (الصينية، الاختصار العام، محاولة تشغيل نسخة ثانية).
pub fn reveal(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        app.state::<Shell>().visibility(app, true);
    }
}

/// يبني النافذة من tauri.conf.json (create: false هناك) بعد أن صارت حالة النواة جاهزة للأوامر.
pub fn open_main(app: &AppHandle, home: std::path::PathBuf) -> Result<(), String> {
    let config = app.config().app.windows.first().cloned().ok_or("No window is configured.")?;
    let window = WebviewWindowBuilder::from_config(app, &config).and_then(|b| b.build()).map_err(|err| err.to_string())?;
    let watched = window.clone();
    window.on_window_event(move |event| on_event(&watched, &home, event));
    reveal(app);
    Ok(())
}

fn on_event(window: &WebviewWindow, home: &std::path::Path, event: &WindowEvent) {
    let app = window.app_handle();
    let shell = app.state::<Shell>();
    match event {
        WindowEvent::Resized(_) | WindowEvent::Focused(true) => shell.visibility(app, !window.is_minimized().unwrap_or(false)),
        WindowEvent::CloseRequested { api, .. } if shell.has_tray() => {
            api.prevent_close();
            let marker = home.join(TRAY_NOTICE);
            if marker.exists() {
                hide(window);
                return;
            }
            let _ = std::fs::write(&marker, b"");
            let window = window.clone();
            tauri::async_runtime::spawn(async move {
                explain_tray(&window).await;
                hide(&window);
            });
        }
        _ => {}
    }
}

fn hide(window: &WebviewWindow) {
    let _ = window.hide();
    let app = window.app_handle();
    app.state::<Shell>().visibility(app, false);
}

/// مرة واحدة: الإغلاق لا ينهي نترون، وأين يُنهى.
async fn explain_tray(window: &WebviewWindow) {
    let arabic = match window.app_handle().try_state::<crate::AppState>() {
        Some(state) => state.runtime.settings().await.general.language == "ar",
        None => false,
    };
    let text = if arabic {
        "سيبقى نترون يعمل في صينية النظام: تستمر الروتينات والمهام الجارية والاستماع الدائم إن كان مفعلاً.\n\nلإنهائه: انقر أيقونة نترون بجانب الساعة ثم «إنهاء»."
    } else {
        "NETRON keeps running in the system tray: routines, running tasks and hands-free listening (if on) continue.\n\nTo end it, click the NETRON icon near the clock and choose Quit."
    };
    rfd::AsyncMessageDialog::new().set_title("NETRON").set_description(text).set_level(rfd::MessageLevel::Info).set_buttons(rfd::MessageButtons::Ok).set_parent(window).show().await;
}
