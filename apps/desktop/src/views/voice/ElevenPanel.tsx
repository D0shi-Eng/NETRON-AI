/**
 * ElevenLabs: حفظ المفتاح، تحميل أصوات الحساب (الجاهزة والمضافة من المكتبة والمستنسخة)،
 * معاينتها من رابط المعاينة المجاني، اختيار صوت، أو لصق معرّف صوت من مكتبة الأصوات مباشرة.
 */

import { useState } from 'react';
import { elevenVoices, saveKey, type ElevenVoice } from '../../api';
import { messageOf } from '../../core/messageOf';
import { t, type Lang } from '../../i18n';
import { useClip } from '../../ui/useClip';
import type { NetronSettings } from '../../shared';
import { Icon } from '../../ui/primitives';

const MODELS = [
  { id: 'eleven_flash_v2_5', label: 'Flash v2.5', noteKey: 'elFlash' },
  { id: 'eleven_multilingual_v2', label: 'Multilingual v2', noteKey: 'elMulti' },
  { id: 'eleven_v3', label: 'Eleven v3', noteKey: 'elV3' },
];

interface Props { lang: Lang; settings: NetronSettings; keys: string[]; onKeys: (keys: string[]) => void; onSave: (next: NetronSettings) => void; onError: (message: string) => void }

export function ElevenPanel({ lang, settings, keys, onKeys, onSave, onError }: Props) {
  const voice = settings.voice;
  const [key, setKey] = useState('');
  const stored = keys.includes('elevenlabs');
  const [voices, setVoices] = useState<ElevenVoice[]>([]);
  const [loading, setLoading] = useState(false);
  const [manual, setManual] = useState('');
  const { playing, play } = useClip(onError);
  const set = (part: Partial<NetronSettings['voice']>) => onSave({ ...settings, voice: { ...voice, ...part } });

  const load = async () => {
    setLoading(true);
    try {
      setVoices(await elevenVoices());
    } catch (err) {
      onError(messageOf(err));
    }
    setLoading(false);
  };
  const store = async () => {
    if (!key.trim()) return;
    try {
      await saveKey('elevenlabs', key.trim());
      setKey('');
      onKeys([...new Set([...keys, 'elevenlabs'])]);
      await load();
    } catch (err) {
      onError(messageOf(err));
    }
  };
  // رابط المعاينة من ElevenLabs مجاني (لا يستهلك رصيد الأحرف)
  const preview = (v: ElevenVoice) => {
    if (v.previewUrl) void play(v.voiceId, () => new Audio(v.previewUrl));
  };

  return (
    <div className="eleven">
      <ol className="eleven-steps muted small">
        <li>{t(lang, 'elStep1')}</li>
        <li>{t(lang, 'elStep2')}</li>
        <li>{t(lang, 'elStep3')}</li>
      </ol>
      <form className="inline-form" onSubmit={(e) => { e.preventDefault(); void store(); }}>
        <input type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder={stored ? t(lang, 'elKeyStored') : 'xi-api-key (sk_…)'} dir="ltr" autoComplete="off" aria-label="ElevenLabs API key" />
        <button className="btn" disabled={!key.trim()}><Icon name="shield" /> {t(lang, 'elSaveKey')}</button>
        <button type="button" className="btn ghost" disabled={!stored || loading} onClick={() => void load()}><Icon name="wave" /> {loading ? '…' : t(lang, 'elLoad')}</button>
      </form>

      <div className="eleven-models">
        {MODELS.map((m) => (
          <button key={m.id} className={`voice-chip ${voice.elevenModel === m.id ? 'on' : ''}`} onClick={() => set({ elevenModel: m.id })}>
            <b>{m.label}</b><small>{t(lang, m.noteKey)}</small>
          </button>
        ))}
      </div>

      {voices.length > 0 ? (
        <div className="voice-grid">
          {voices.map((v) => (
            <div key={v.voiceId} className={`voice-chip ${voice.elevenVoiceId === v.voiceId ? 'on' : ''}`}>
              <button className="vc-main" onClick={() => set({ elevenVoiceId: v.voiceId })}>
                <b>{v.name}</b>
                <small dir="ltr">{[v.category, v.description].filter(Boolean).join(' · ')}</small>
              </button>
              <button className={`vc-play ${playing === v.voiceId ? 'live' : ''}`} disabled={!v.previewUrl} onClick={() => preview(v)} aria-label={`${t(lang, 'previewVoice')}: ${v.name}`}>
                <Icon name={playing === v.voiceId ? 'wave' : 'send'} size={14} />
              </button>
            </div>
          ))}
        </div>
      ) : null}

      <form className="inline-form" onSubmit={(e) => { e.preventDefault(); const id = manual.trim().replace(/[^A-Za-z0-9]/g, ''); if (id) { set({ elevenVoiceId: id }); setManual(''); } }}>
        <input value={manual} onChange={(e) => setManual(e.target.value)} placeholder={t(lang, 'elManual')} dir="ltr" aria-label={t(lang, 'elManual')} />
        <button className="btn ghost" disabled={!manual.trim()} aria-label={t(lang, 'elManual')}><Icon name="plus" /></button>
      </form>
      <p className="muted small">{t(lang, 'elCurrent')}: {voices.find((v) => v.voiceId === voice.elevenVoiceId)?.name ? <b dir="auto">{voices.find((v) => v.voiceId === voice.elevenVoiceId)?.name} </b> : null}<code dir="ltr">{voice.elevenVoiceId || '—'}</code></p>
    </div>
  );
}
