import { useState } from 'react';
import { saveKey, setAutostart, testTelegram } from '../api';
import { VOICE_LANGUAGES as LANGS } from '../languages';
import { hotkeyOf } from '../core/hotkeyText';
import { messageOf } from '../core/messageOf';
import { parseTelegramIds } from '../core/telegramIds';
import { DraftField } from '../ui/DraftField';
import { ReplyLanguages } from './ReplyLanguages';
import { VERSION, type NetronSettings } from '../shared';
import type { Lang } from '../i18n';
import { t } from '../i18n';

const TABS = [
  ['general', 'tabsGeneral'],
  ['look', 'tabsLook'],
  ['language', 'tabsLanguage'],
  ['wake', 'tabsWake'],
  ['integrations', 'tabsIntegrations'],
  ['privacy', 'tabsPrivacy'],
  ['about', 'tabsAbout'],
] as const;

export const TOOLS = ['shell', 'computer', 'write_file', 'edit_file', 'browse', 'web_search', 'create_document', 'media', 'memory', 'swarm', 'read_file'];

export function SettingsView(props: {
  settings: NetronSettings;
  lang: Lang;
  keys: string[];
  onChange: (settings: NetronSettings) => void;
  onNote: (note: string) => void;
  /** المسجَّل فعلاً في النظام. */
  autostart?: boolean;
  /** يعيد القراءة من النواة بعد تغيير في النظام نفسه. */
  onSynced: () => Promise<void>;
  onKeys: (keys: string[]) => void;
}) {
  const [tab, setTab] = useState<(typeof TABS)[number][0]>('general');
  const [draftKey, setDraftKey] = useState<Record<string, string>>({});
  const [telegramNote, setTelegramNote] = useState('');
  const s = props.settings;
  const patch = (next: NetronSettings) => props.onChange(next);

  return (
    <div className="settings">
      <nav>
        {TABS.map(([id, key]) => (
          <button key={id} className={tab === id ? 'on' : ''} onClick={() => setTab(id)} aria-current={tab === id ? 'true' : undefined}>
            {t(props.lang, key)}
          </button>
        ))}
      </nav>
      <div className="settings-body">
        <h2>{t(props.lang, TABS.find((item) => item[0] === tab)?.[1] || 'settings')}</h2>
        {tab === 'general' ? (
          <div className="grid-2">
            <Field label={t(props.lang, 'name')} value={s.general.assistantName} onChange={(value) => patch({ ...s, general: { ...s.general, assistantName: value } })} />
            <Field label={t(props.lang, 'userName')} value={s.general.userName} onChange={(value) => patch({ ...s, general: { ...s.general, userName: value } })} />
            <Field label={t(props.lang, 'userTitle')} value={s.general.userTitle} onChange={(value) => patch({ ...s, general: { ...s.general, userTitle: value } })} />
            <Select
              label={t(props.lang, 'address')}
              value={s.general.addressMode}
              options={[['name', 'modeName'], ['title', 'modeTitle'], ['formal', 'modeFormal'], ['none', 'modeNone']]}
              lang={props.lang}
              onChange={(value) => patch({ ...s, general: { ...s.general, addressMode: value as NetronSettings['general']['addressMode'] } })}
            />
            <Select
              label={t(props.lang, 'formality')}
              value={s.general.formality}
              options={[['casual', 'casual'], ['professional', 'professional'], ['formal', 'formal']]}
              lang={props.lang}
              onChange={(value) => patch({ ...s, general: { ...s.general, formality: value as NetronSettings['general']['formality'] } })}
            />
            <Field label={t(props.lang, 'city')} value={s.general.weatherPlace} hint={t(props.lang, 'cityHint')} onChange={(value) => patch({ ...s, general: { ...s.general, weatherPlace: value } })} />
            <label className="field" style={{ gridColumn: '1 / -1' }}>
              <span>{t(props.lang, 'persona')}</span>
              <textarea rows={4} value={s.general.persona} onChange={(event) => patch({ ...s, general: { ...s.general, persona: event.target.value } })} />
            </label>
          </div>
        ) : null}
        {tab === 'look' ? (
          <>
            <Select
              label={t(props.lang, 'theme')}
              value={s.appearance.theme}
              options={[['jarvis', 'jarvis'], ['gold', 'gold'], ['custom', 'custom']]}
              lang={props.lang}
              onChange={(value) => patch({ ...s, appearance: { ...s.appearance, theme: value as NetronSettings['appearance']['theme'] } })}
            />
            <div className="grid-2">
              <Field label={t(props.lang, 'accent')} value={s.appearance.accent} type="color" onChange={(value) => patch({ ...s, appearance: { ...s.appearance, accent: value, theme: 'custom' } })} />
              <Field label={t(props.lang, 'accent2')} value={s.appearance.accent2} type="color" onChange={(value) => patch({ ...s, appearance: { ...s.appearance, accent2: value, theme: 'custom' } })} />
            </div>
            <label className="field">
              {t(props.lang, 'bloom')} {s.appearance.bloom.toFixed(2)}
              <input type="range" min={0} max={2.2} step={0.05} value={s.appearance.bloom} onChange={(event) => patch({ ...s, appearance: { ...s.appearance, bloom: Number(event.target.value) } })} />
            </label>
            <div className="checks">
              <Check label={t(props.lang, 'scan')} checked={s.appearance.scanlines} onChange={(checked) => patch({ ...s, appearance: { ...s.appearance, scanlines: checked } })} />
              <Check label={t(props.lang, 'particles')} checked={s.appearance.particles} onChange={(checked) => patch({ ...s, appearance: { ...s.appearance, particles: checked } })} />
              <Check label={t(props.lang, 'motion')} checked={s.appearance.reducedMotion} onChange={(checked) => patch({ ...s, appearance: { ...s.appearance, reducedMotion: checked } })} />
            </div>
          </>
        ) : null}
        {tab === 'language' ? (
          <>
            <Select label={t(props.lang, 'uiLang')} value={s.general.language} options={[['en', 'English'], ['ar', 'العربية']]} lang={props.lang} raw onChange={(value) => patch({ ...s, general: { ...s.general, language: value as 'en' | 'ar' } })} />
            <Select
              label={t(props.lang, 'voiceLang')}
              value={s.voice.language}
              raw
              lang={props.lang}
              options={LANGS.map((language) => [language.id, props.lang === 'ar' ? language.labelAr : language.labelEn])}
              onChange={(value) => patch({ ...s, voice: { ...s.voice, language: value as NetronSettings['voice']['language'] } })}
            />
            <ReplyLanguages lang={props.lang} value={s.general.replyLanguages} onChange={(replyLanguages) => patch({ ...s, general: { ...s.general, replyLanguages } })} />
          </>
        ) : null}
        {tab === 'wake' ? (
          <div className="checks">
            <Check label={t(props.lang, 'wakeWord')} checked={s.wake.wakeWord} onChange={(checked) => patch({ ...s, wake: { ...s.wake, wakeWord: checked } })} />
            <Check label={t(props.lang, 'clap')} checked={s.wake.doubleClap} onChange={(checked) => patch({ ...s, wake: { ...s.wake, doubleClap: checked } })} />
            <Check label={t(props.lang, 'autostart')} checked={props.autostart ?? s.wake.autostart} onChange={(checked) => {
              // يُسجَّل في النظام أولاً؛ الفشل يُقال ولا يبقى المربع محدداً كذباً
              setAutostart(checked).then(() => { patch({ ...s, wake: { ...s.wake, autostart: checked } }); return props.onSynced(); }).catch((err) => props.onNote(messageOf(err)));
            }} />
            <HotkeyField lang={props.lang} value={s.wake.hotkey} onChange={(hotkey) => patch({ ...s, wake: { ...s.wake, hotkey } })} />
            <label className="field">
              {t(props.lang, 'sensitivity')} {s.wake.clapSensitivity.toFixed(2)}
              <input type="range" min={0.1} max={1} step={0.05} value={s.wake.clapSensitivity} onChange={(event) => patch({ ...s, wake: { ...s.wake, clapSensitivity: Number(event.target.value) } })} />
            </label>
          </div>
        ) : null}
        {tab === 'integrations' ? (
          <>
            <Check label={t(props.lang, 'telegram')} checked={s.integrations.telegramEnabled} onChange={(checked) => patch({ ...s, integrations: { ...s.integrations, telegramEnabled: checked } })} />
            <p className="hint">{props.keys.includes('telegram') ? t(props.lang, 'tokenStored') : t(props.lang, 'tokenMissing')}</p>
            <div className="row">
              <input type="password" placeholder={t(props.lang, 'token')} aria-label={t(props.lang, 'token')} autoComplete="off" value={draftKey.telegram || ''} onChange={(event) => setDraftKey({ ...draftKey, telegram: event.target.value })} />
              <button
                className="icon-btn"
                onClick={async () => {
                  if (!draftKey.telegram) return;
                  try {
                    await saveKey('telegram', draftKey.telegram);
                    props.onKeys([...new Set([...props.keys, 'telegram'])]);
                    setDraftKey({ ...draftKey, telegram: '' });
                  } catch (err) {
                    props.onNote(messageOf(err));
                  }
                }}
              >
                {t(props.lang, 'saveKey')}
              </button>
              <button
                className="icon-btn"
                onClick={async () => {
                  try {
                    const result = await testTelegram();
                    setTelegramNote(result.ok ? `@${result.username}` : result.detail || 'failed');
                  } catch (err) {
                    setTelegramNote(messageOf(err));
                  }
                }}
              >
                {t(props.lang, 'testBot')}
              </button>
            </div>
            <label className="field">
              <span>{t(props.lang, 'allow')}</span>
              <DraftField
                value={s.integrations.telegramAllowedUserIds.join(', ')}
                onCommit={(value) => {
                  const { ids, invalid } = parseTelegramIds(value);
                  if (invalid.length) return t(props.lang, 'badIds', { ids: invalid.join(', ') });
                  patch({ ...s, integrations: { ...s.integrations, telegramAllowedUserIds: ids } });
                }}
              />
              <span className="hint">{t(props.lang, 'allowHint')}</span>
            </label>
            {telegramNote ? <p>{telegramNote}</p> : null}
          </>
        ) : null}
        {tab === 'privacy' ? (
          <div className="checks">
            <Check label={t(props.lang, 'transcripts')} checked={s.privacy.storeTranscripts} onChange={(checked) => patch({ ...s, privacy: { ...s.privacy, storeTranscripts: checked } })} />
          </div>
        ) : null}
        {tab === 'about' ? (
          <>
            <p>{t(props.lang, 'about')}</p>
            <p>{t(props.lang, 'credit')}</p>
            <p className="hint">NETRON {VERSION}</p>
          </>
        ) : null}
      </div>
    </div>
  );
}

function Field(props: { label: string; value: string; hint?: string; type?: string; onChange: (value: string) => void }) {
  return (
    <label className="field">
      <span>{props.label}</span>
      <input type={props.type || 'text'} value={props.value} onChange={(event) => props.onChange(event.target.value)} />
      {props.hint ? <span className="hint">{props.hint}</span> : null}
    </label>
  );
}

/** يلتقط الاختصار بالضغط عليه بدل كتابته؛ Delete يلغيه. الرفض من النظام يعيد السابق مع السبب. */
function HotkeyField(props: { lang: Lang; value: string; onChange: (value: string) => void }) {
  return (
    <label className="field">
      <span>{t(props.lang, 'hotkey')}</span>
      <input
        readOnly dir="ltr" value={props.value} placeholder={t(props.lang, 'hotkeyNone')}
        onKeyDown={(event) => {
          if (event.key === 'Tab') return;
          event.preventDefault();
          if (event.key === 'Escape') return event.currentTarget.blur();
          if (event.key === 'Delete' || event.key === 'Backspace') return props.onChange('');
          const hotkey = hotkeyOf(event.nativeEvent);
          if (hotkey && hotkey !== props.value) props.onChange(hotkey);
        }}
      />
      <span className="hint">{t(props.lang, 'hotkeyHint')}</span>
    </label>
  );
}

function Select(props: {
  label: string;
  value: string;
  options: (readonly [string, string])[];
  lang: Lang;
  raw?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <label className="field">
      <span>{props.label}</span>
      <select value={props.value} onChange={(event) => props.onChange(event.target.value)}>
        {props.options.map(([value, label]) => (
          <option key={value} value={value}>
            {props.raw ? label : t(props.lang, label)}
          </option>
        ))}
      </select>
    </label>
  );
}

function Check(props: { label: string; checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className="inline">
      <input type="checkbox" checked={props.checked} onChange={(event) => props.onChange(event.target.checked)} />
      {props.label}
    </label>
  );
}
