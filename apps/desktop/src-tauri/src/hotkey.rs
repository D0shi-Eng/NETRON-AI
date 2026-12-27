//! اختصار لوحة المفاتيح العام: يُقرأ من الإعدادات (wake.hotkey)، ويُسجَّل، ويُستبدل عند التغيير.
//! فشل التسجيل (اختصار غير صالح أو محجوز لبرنامج آخر) يُعاد خطأً واضحاً ولا يُلغى الاختصار العامل.

use std::str::FromStr;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// الاختصار المسجَّل الآن، وآخر خطأ تسجيل.
#[derive(Default)]
pub struct Hotkey {
    active: Mutex<Option<Shortcut>>,
    error: Mutex<Option<String>>,
}

/// يحوّل النص إلى اختصار. المفتاح المنفرد بلا Ctrl/Alt/Shift/Win يُرفض (يخطف الكتابة العادية)، عدا F1–F24.
pub fn parse(raw: &str) -> Result<Shortcut, String> {
    let text = raw.trim();
    let shortcut = Shortcut::from_str(text).map_err(|_| format!("“{text}” is not a valid shortcut. Example: Ctrl+Shift+Space."))?;
    let is_function_key = format!("{:?}", shortcut.key).strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    if shortcut.mods.is_empty() && !is_function_key {
        return Err(format!("“{text}” needs Ctrl, Alt, Shift or Win, for example Ctrl+Shift+Space."));
    }
    Ok(shortcut)
}

impl Hotkey {
    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// يسجّل الاختصار الجديد أولاً ثم يزيل القديم. نص فارغ = بلا اختصار.
    pub fn apply(&self, app: &AppHandle, raw: &str) -> Result<(), String> {
        let outcome = self.switch(app, raw);
        *self.error.lock().unwrap_or_else(|p| p.into_inner()) = outcome.clone().err();
        outcome
    }

    fn switch(&self, app: &AppHandle, raw: &str) -> Result<(), String> {
        let wanted = if raw.trim().is_empty() { None } else { Some(parse(raw)?) };
        let current = *self.active.lock().unwrap_or_else(|p| p.into_inner());
        if wanted == current {
            return Ok(());
        }
        let manager = app.global_shortcut();
        if let Some(next) = wanted {
            manager
                .on_shortcut(next, |app, _shortcut, event| {
                    // الضغط فقط: الإفلات يصل حدثاً ثانياً فكان الحوار يبدأ ثم يتوقف فوراً
                    if event.state() == ShortcutState::Pressed {
                        crate::window::reveal(app);
                        let _ = app.emit("wake", serde_json::json!({ "source": "hotkey" }));
                    }
                })
                .map_err(|err| format!("The shortcut “{}” could not be registered; another program may be using it. ({err})", raw.trim()))?;
        }
        if let Some(old) = current {
            let _ = manager.unregister(old);
        }
        *self.active.lock().unwrap_or_else(|p| p.into_inner()) = wanted;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_saved_format_and_rejects_bare_or_broken_keys() {
        assert_eq!(parse("Ctrl+Shift+Space").unwrap(), parse("ctrl+shift+space").unwrap());
        assert!(parse("Alt+N").is_ok());
        assert!(parse("F9").is_ok(), "function keys may stand alone");
        for bad in ["", "Ctrl+", "A", "Space", "Ctrl+NoSuchKey"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
