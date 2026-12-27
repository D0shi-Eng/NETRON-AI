/**
 * مفتاح محرك صوتي داخل بطاقته: لكل محرك صوت مفتاحه المنفصل عن مفاتيح نماذج المهام
 * (gemini-voice، openai-voice، elevenlabs). يُحفظ في مخزن أسرار النظام ولا يُعرض.
 */
import { useState } from 'react';
import { saveKey } from '../../api';
import { messageOf } from '../../core/messageOf';
import { t, type Lang } from '../../i18n';

interface Props {
  lang: Lang;
  account: string;
  /** حسابات احتياطية تُقبل إن غاب مفتاح الصوت (مثل مفتاح نماذج Gemini). */
  fallback?: string[];
  keys: string[];
  onKeys: (keys: string[]) => void;
  onError: (message: string) => void;
}

export function keyState(account: string, keys: string[], fallback: string[] = []): 'own' | 'fallback' | 'missing' {
  if (keys.includes(account)) return 'own';
  return fallback.some((k) => keys.includes(k)) ? 'fallback' : 'missing';
}

export function EngineKey({ lang, account, fallback = [], keys, onKeys, onError }: Props) {
  const [value, setValue] = useState('');
  const [busy, setBusy] = useState(false);
  const state = keyState(account, keys, fallback);
  const save = async () => {
    setBusy(true);
    try {
      await saveKey(account, value.trim());
      setValue('');
      onKeys([...new Set([...keys, account])]);
    } catch (err) {
      onError(messageOf(err));
    } finally {
      setBusy(false);
    }
  };
  const label = t(lang, state === 'own' ? 'voiceKeySaved' : state === 'fallback' ? 'voiceKeyShared' : 'noKey');
  return (
    <form
      className="engine-key"
      onSubmit={(e) => {
        e.preventDefault();
        if (value.trim()) void save();
      }}
    >
      <span className={`tag ${state === 'missing' ? 'warn' : 'ok'}`}>{label}</span>
      <input type="password" value={value} onChange={(e) => setValue(e.target.value)} placeholder={t(lang, 'voiceKeyPaste')} dir="ltr" autoComplete="off" aria-label={`${account} · ${t(lang, 'keyPaste')}`} />
      <button className="btn ghost" disabled={busy || !value.trim()}>{t(lang, 'save')}</button>
    </form>
  );
}
