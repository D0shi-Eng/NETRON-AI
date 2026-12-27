/**
 * الشريط السفلي: مفاتيح الصوت السريعة، زر التحدث الرئيسي، وحالة الشبكة والطقس والإصدار.
 */

import type { ViewProps } from '../views/context';
import { t } from '../i18n';
import { VERSION } from '../shared';
import { useEffect, useState } from 'react';
import { Icon, VoiceWave } from '../ui/primitives';

/** اتصال الجهاز بالشبكة كما يراه النظام (لا حالة النواة). */
function useNetwork(): boolean {
  const [online, setOnline] = useState(navigator.onLine);
  useEffect(() => {
    const update = () => setOnline(navigator.onLine);
    window.addEventListener('online', update);
    window.addEventListener('offline', update);
    return () => { window.removeEventListener('online', update); window.removeEventListener('offline', update); };
  }, []);
  return online;
}

export function BottomDock({ store, settings, voice, live, lang, name, prefs, setPrefs }: ViewProps) {
  const { persist } = store;
  const online = useNetwork();
  // Gemini Live جزء من حالة الزر: كانت الجلسة تبدأ من الرئيسية دون أي أثر مرئي فيبدو الزر معطلاً
  const liveOn = live.running || live.starting;
  const geminiChosen = settings.voice.ttsEngine === 'gemini-live';
  const active = store.mode !== 'idle' || voice.conversing || liveOn;
  const lastLive = [...live.lines].reverse().find((l) => l.who !== 'info');
  const { wakeWord, doubleClap } = settings.wake;
  // الحالة: الاستماع الدائم هو الوضع الافتراضي؛ الزر اختصار فقط وليس شرطاً للتحدث
  const idleHint = wakeWord && doubleClap ? 'alwaysOn' : wakeWord ? 'alwaysOnWake' : doubleClap ? 'alwaysOnClap' : 'clickToTalk';
  const liveStatus = live.starting
    ? t(lang, 'liveConnecting')
    : live.running
      ? (lastLive ? `${lastLive.who === 'error' ? '⚠ ' : ''}${lastLive.text.slice(0, 90)}` : t(lang, 'liveListening'))
      : '';
  const status = liveOn
    ? liveStatus
    : voice.micMissing
    ? t(lang, 'noMic')
    : voice.conversing
      ? t(lang, store.mode === 'idle' ? 'listening' : store.mode)
      : store.speech === 'preparing'
        ? t(lang, 'speechPreparing')
        : t(lang, idleHint, { name });
  const toggle = (label: string, on: boolean, flip: () => void) => (
    <button className={`dock-toggle ${on ? 'on' : ''}`} onClick={flip} aria-pressed={on}>
      <i className="pulse" />{label}
    </button>
  );
  return (
    <footer className="dock">
      <div className="dock-side">
        {toggle(t(lang, 'freeHand'), settings.wake.wakeWord, () => persist({ ...settings, wake: { ...settings.wake, wakeWord: !settings.wake.wakeWord } }))}
        {toggle(t(lang, 'doubleClap'), settings.wake.doubleClap, () => persist({ ...settings, wake: { ...settings.wake, doubleClap: !settings.wake.doubleClap } }))}
        {toggle(t(lang, 'speakOut'), prefs.speakReplies, () => setPrefs({ speakReplies: !prefs.speakReplies }))}
        {live.running ? toggle(t(lang, 'screenVision'), live.screen, () => void live.toggleScreen()) : null}
      </div>
      <button
        className={`talk ${active ? 'live' : ''} ${voice.micMissing ? 'nomic' : ''} mode-${store.mode}`}
        onClick={voice.toggleConversation}
        title={voice.micMissing ? t(lang, 'noMic') : undefined}
      >
        <VoiceWave level={voice.level} active={active} bars={18} />
        <span className="talk-label">
          <b><Icon name="mic" /> {t(lang, 'talkTo', { name: name.toUpperCase() })}{geminiChosen ? <em className="talk-engine">GEMINI LIVE</em> : null}</b>
          <small>{status}</small>
        </span>
        <VoiceWave level={voice.level} active={active} bars={18} />
      </button>
      <div className="dock-side end">
        <div className="dock-stat"><small>{t(lang, 'netFlow')}</small><b><Icon name="globe" size={13} /> {t(lang, online ? 'online' : 'offline')}</b></div>
        <div className="dock-stat"><small>{t(lang, 'weather')}</small><b>{store.weather ? `${Math.round(store.weather.temperature)}° ${store.weather.summary}` : '—'}</b></div>
        <div className="dock-stat version"><small>{t(lang, 'version')}</small><b>v{store.data?.version || VERSION}</b></div>
      </div>
    </footer>
  );
}
