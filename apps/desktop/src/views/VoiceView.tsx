/**
 * صفحة الصوت: حالة الميكروفون والتعرف المحلي (whisper.cpp)، اختبار الاستماع والنطق،
 * اللغة (11 لغة)، جنس الصوت، محركات النطق والاستماع، وطرق التنبيه.
 */

import { useState } from 'react';
import { messageOf } from '../core/messageOf';
import { EngineKey } from './voice/EngineKey';
import { useClip } from '../ui/useClip';
import { installWhisper, voiceTest } from '../api';
import { BrainPanel } from './voice/BrainPanel';
import { t } from '../i18n';
import { VOICE_LANGUAGES } from '../languages';
import type { NetronSettings, SttEngine } from '../shared';
import { Dot, Icon, Panel, VoiceWave } from '../ui/primitives';
import type { ViewProps } from './context';
import { VoiceStudio } from './voice/VoiceStudio';

/** محركات التعرف على الكلام؛ الوسم مفتاح ترجمة (على الجهاز / يحتاج مفتاحاً). */
const STT: { id: SttEngine; label: string; tag: 'sttTagLocal' | 'sttTagKey'; local?: boolean; account?: string; fallback?: string[] }[] = [
  { id: 'whisper', label: 'Whisper', tag: 'sttTagLocal', local: true },
  { id: 'openai', label: 'OpenAI Whisper', tag: 'sttTagKey', account: 'openai-voice', fallback: ['openai'] },
  { id: 'deepgram', label: 'Deepgram Nova', tag: 'sttTagKey', account: 'deepgram' },
];

export function VoiceView({ store, settings, lang, name, voice, live }: ViewProps) {
  const [heard, setHeard] = useState('');
  const [installing, setInstalling] = useState(false);
  const info = store.voiceInfo;
  const set = (part: Partial<NetronSettings['voice']>) => store.persist({ ...settings, voice: { ...settings.voice, ...part } });
  const setWake = (part: Partial<NetronSettings['wake']>) => store.persist({ ...settings, wake: { ...settings.wake, ...part } });
  const clip = useClip(store.setNote);
  const testing = clip.playing === 'test';
  const gemini = settings.voice.ttsEngine === 'gemini-live';
  // التجربة بعبارة بلغة الصوت المختارة وبالمحرك المختار (من النواة)، بعد حفظ آخر تعديل
  const test = () => clip.play('test', () => store.flushSettings().then(voiceTest));
  const whisperReady = Boolean(info?.whisperBin && info?.whisperModel);
  const mics = info?.microphones ?? [];
  return (
    <div className="page">
      <div className="page-head row-between">
        <div>
          <h2>{t(lang, 'voiceTitle')}</h2>
          <p>{t(lang, 'voiceSub')}</p>
        </div>
        <div className="voice-test">
          <VoiceWave level={voice.level} active={store.mode !== 'idle'} bars={24} />
          <button className="btn" disabled={testing || gemini} title={gemini ? t(lang, 'testNotForLive') : undefined} onClick={() => void test()}><Icon name="wave" /> {testing ? '…' : t(lang, 'test')}</button>
          <button className="btn ghost" disabled={mics.length === 0} onClick={() => { setHeard('…'); void voice.listenTest().then(setHeard); }}><Icon name="mic" /> {t(lang, 'testListen')}</button>
        </div>
      </div>
      <BrainPanel lang={lang} settings={settings} keys={store.keys} onSave={store.persist} />
      <div className="grid-3">
        <Panel title={t(lang, 'micTitle')} aside={<span className={`tag ${mics.length ? 'ok' : 'warn'}`}>{mics.length}</span>}>
          {mics.length === 0 ? <p className="warn-box">{t(lang, 'noMic')}</p> : null}
          <ul className="skill-list">{mics.map((m) => <li key={m}><Dot on /><div><b>{m}</b></div></li>)}</ul>
          {heard ? <p className="heard"><small>{t(lang, 'heard')}</small>{heard}</p> : null}
        </Panel>
        <Panel title={t(lang, 'sttLocal')} aside={<span className={`tag ${whisperReady ? 'ok' : 'warn'}`}>{whisperReady ? t(lang, 'ready') : store.speech === 'preparing' ? t(lang, 'speechPreparing') : t(lang, 'missing')}</span>}>
          <p className="muted small">{info?.whisperDetail}</p>
          {store.speechError ? <p className="warn-box">{store.speechError}</p> : null}
          {!whisperReady ? (
            <button className="btn" disabled={installing} onClick={async () => { setInstalling(true); try { await installWhisper(); } catch (err) { store.setNote(messageOf(err)); } setInstalling(false); await store.reload(); }}>
              <Icon name="bolt" /> {installing ? t(lang, 'speechPreparing') : t(lang, 'installNow')}
            </button>
          ) : null}
        </Panel>
        <Panel title={t(lang, 'tabsWake')}>
          <div className="switches">
            <button className={`switch ${settings.wake.wakeWord ? 'on' : ''}`} aria-pressed={settings.wake.wakeWord} onClick={() => setWake({ wakeWord: !settings.wake.wakeWord })}><i />{t(lang, 'wakeByName', { name })}</button>
            <button className={`switch ${settings.wake.doubleClap ? 'on' : ''}`} aria-pressed={settings.wake.doubleClap} onClick={() => setWake({ doubleClap: !settings.wake.doubleClap })}><i />{t(lang, 'doubleClap')}</button>
          </div>
          <p className="muted small">{t(lang, 'hotkey')}: <code dir="ltr">{settings.wake.hotkey || '—'}</code></p>
        </Panel>
      </div>
      <Panel title={t(lang, 'languages')} aside={<span className="tag">{VOICE_LANGUAGES.length}</span>}>
        <div className="lang-grid">
          {VOICE_LANGUAGES.map((item) => (
            <button key={item.id} className={`lang-card ${settings.voice.language === item.id ? 'on' : ''}`} aria-pressed={settings.voice.language === item.id} onClick={() => set({ language: item.id, edgeVoice: '' })}>
              <b>{lang === 'ar' ? item.labelAr : item.labelEn}</b>
              <small dir="ltr">{item.id} · {settings.voice.gender === 'male' ? item.edgeMale : item.edgeFemale}</small>
            </button>
          ))}
        </div>
        {settings.voice.ttsEngine === 'edge' ? <div className="seg wide">
          {(['female', 'male'] as const).map((g) => (
            <button key={g} className={settings.voice.gender === g ? 'on' : ''} onClick={() => set({ gender: g, edgeVoice: '' })}>{t(lang, g)}</button>
          ))}
        </div> : null}
      </Panel>
      <VoiceStudio lang={lang} name={name} settings={settings} keys={store.keys} live={live} onKeys={store.setKeys} onSave={store.persist} onError={store.setNote} />
      <div className="grid-2">
        <Panel title={`${t(lang, 'listening')} (STT)`}>
          {STT.map((e) => (
            <div key={e.id} className={`stt ${settings.voice.sttEngine === e.id ? 'on' : ''}`}>
              <button className={`engine ${settings.voice.sttEngine === e.id ? 'on' : ''}`} aria-pressed={settings.voice.sttEngine === e.id} onClick={() => set({ sttEngine: e.id })}>
                <b>{e.label}{e.local ? ` (${t(lang, 'sttOnDevice')})` : ''}</b><span className={`tag ${e.local ? 'ok' : ''}`}>{t(lang, e.tag)}</span>
              </button>
              {e.account && settings.voice.sttEngine === e.id ? <EngineKey lang={lang} account={e.account} fallback={e.fallback} keys={store.keys} onKeys={store.setKeys} onError={store.setNote} /> : null}
            </div>
          ))}
        </Panel>
      </div>
    </div>
  );
}
