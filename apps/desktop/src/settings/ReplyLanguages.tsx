/**
 * اختيار لغات الرد المسموحة: النموذج (النصي والصوتي) لا يرد بغيرها،
 * والنواة تعيد كتابة أي رد بلغة غير مختارة. الأولى في القائمة هي الافتراضية.
 */
import { cleanReplyLanguages, REPLY_LANGUAGES } from '../shared';

interface Props {
  lang: 'ar' | 'en';
  value: string[];
  onChange: (value: string[]) => void;
}

export function ReplyLanguages({ lang, value, onChange }: Props) {
  const ar = lang === 'ar';
  const toggle = (id: string) => {
    const next = value.includes(id) ? value.filter((v) => v !== id) : [...value, id];
    // لغة واحدة على الأقل تبقى مختارة
    if (next.length) onChange(cleanReplyLanguages(next));
  };
  const makePrimary = (id: string) => onChange(cleanReplyLanguages([id, ...value.filter((v) => v !== id)]));
  return (
    <fieldset className="reply-languages">
      <legend>{ar ? 'لغات الرد المسموحة' : 'Allowed reply languages'}</legend>
      <p className="hint">
        {ar
          ? 'لن يرد NETRON إلا بهذه اللغات، كتابةً وصوتاً. اللغة الأساسية تُستخدم عندما يكون كلامك غير واضح.'
          : 'NETRON replies only in these languages, in text and voice. The primary one is used when your speech is unclear.'}
      </p>
      <div className="checks">
        {REPLY_LANGUAGES.map((item) => {
          const on = value.includes(item.id);
          const primary = value[0] === item.id;
          return (
            <div key={item.id} className="reply-language">
              <label>
                <input type="checkbox" checked={on} onChange={() => toggle(item.id)} aria-label={ar ? item.ar : item.en} />
                <span>{ar ? item.ar : item.en}</span>
              </label>
              {on ? (
                primary ? (
                  <span className="badge">{ar ? 'أساسية' : 'Primary'}</span>
                ) : (
                  <button type="button" className="link" onClick={() => makePrimary(item.id)}>
                    {ar ? 'اجعلها الأساسية' : 'Make primary'}
                  </button>
                )
              ) : null}
            </div>
          );
        })}
      </div>
    </fieldset>
  );
}
