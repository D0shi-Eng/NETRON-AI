/** يحوّل ضغطة لوحة المفاتيح إلى الصيغة التي تقرؤها النواة (Ctrl+Shift+Space). null = مفتاح مرافق وحده أو اختصار ناقص. */
export function hotkeyOf(event: Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>): string | null {
  if (!event.code || /^(Control|Shift|Alt|Meta|OS)/.test(event.code)) return null;
  const mods = [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Super'].filter(Boolean);
  const key = event.code.replace(/^(Key|Digit)/, '');
  if (!mods.length && !/^F\d+$/.test(key)) return null;
  return [...mods, key].join('+');
}
