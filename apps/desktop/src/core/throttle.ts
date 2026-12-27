/** يمرّر القيمة مرة كل `ms` على الأكثر، وآخر قيمة تصل دائماً (مستوى الصوت كان يعيد رسم التطبيق كله كل إطار). */
export function throttled<T>(send: (value: T) => void, ms = 100): (value: T) => void {
  let last = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  return (value) => {
    clearTimeout(timer);
    const wait = last + ms - Date.now();
    const go = () => { last = Date.now(); send(value); };
    if (wait <= 0) go();
    else timer = setTimeout(go, wait);
  };
}
