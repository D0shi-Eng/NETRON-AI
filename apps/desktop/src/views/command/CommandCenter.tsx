/**
 * مركز القيادة: الشاشة الرئيسية السينمائية.
 * النواة ثلاثية الأبعاد في الوسط تحيط بها قراءات مدارية، واللوحات على الجانبين
 * قابلة للإخفاء من الإعدادات (prefs.hiddenPanels).
 */

import { RichText } from '../../ui/RichText';
import { lazy, Suspense, useEffect, useState } from 'react';

// بداية تشغيل الواجهة: ثابتة مهما تنقل المستخدم بين الصفحات
const STARTED = Date.now();

// النواة ثلاثية الأبعاد (three.js) زخرفة ثقيلة: تُحمَّل في جزء منفصل، والنواة الضوئية بـ CSS تظهر حتى تجهز
const Sentinel = lazy(() => import('../../hud/Sentinel').then((m) => ({ default: m.Sentinel })));
const SentinelFallback = () => <div className="reactor"><div className="css-core"><div className="orb" /></div></div>;
import { orbTint } from '../../core/orbVoice';
import { t } from '../../i18n';
import { resolveTheme } from '../../shared';
import { Icon, Panel } from '../../ui/primitives';
import type { ViewProps } from '../context';
import { useAttachments } from '../../core/attachments';
import { AttachButton, AttachTray, MessageImages, ScreenButton } from '../../ui/AttachBar';
import { ProjectPicker } from '../chat/ProjectPicker';
import { ActiveTasks, Activity, Integrations, LinkedProviders, Notices, QuickActions, SystemOverview } from './panels';

export const COMMAND_PANELS = [
  { id: 'quick', key: 'quickActions', side: 'left', View: QuickActions },
  { id: 'providers', key: 'linkedProviders', side: 'left', View: LinkedProviders },
  { id: 'tasks', key: 'activeTasks', side: 'left', View: ActiveTasks },
  { id: 'overview', key: 'overview', side: 'right', View: SystemOverview },
  { id: 'devices', key: 'devices', side: 'right', View: Integrations },
  { id: 'needs', key: 'noticesTitle', side: 'right', View: Notices },
  { id: 'activity', key: 'activity', side: 'right', View: Activity },
] as const;

function useUptime(): string {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 30000);
    return () => window.clearInterval(id);
  }, []);
  const minutes = Math.floor((now - STARTED) / 60000);
  return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}

/** قراءة مدارية بجانب النواة. */
function Readout({ label, value, sub, icon }: { label: string; value: string; sub: string; icon: string }) {
  return (
    <div className="readout">
      <span className="ro-icon"><Icon name={icon} /></span>
      <div><small>{label}</small><b>{value}</b><em>{sub}</em></div>
      <i className="ro-line" />
    </div>
  );
}

function Hero(props: ViewProps) {
  const { settings, store, voice, lang, name } = props;
  const theme = resolveTheme(settings);
  const uptime = useUptime();
  const model = settings.providers.active.model || t(lang, 'noModel');
  const provider = settings.providers.active.providerId || 'auto';
  const cpu = store.sample?.cpuPercent ?? 0;
  const mem = store.sample?.memPercent ?? 0;
  // البلورة تتلون حسب المتكلم (المستخدم / NETRON) وتنبض بمستوى صوته
  const tint = orbTint(theme, store.mode, props.live.level, voice.level);
  const amp = tint.amp;
  const left = [
    { label: t(lang, 'toolsLoaded'), value: String(store.tools.length), sub: t(lang, 'tools'), icon: 'bolt' },
    { label: t(lang, 'skillsLoaded'), value: String(store.skills.length), sub: t(lang, 'skillsTitle'), icon: 'agents' },
    { label: t(lang, 'cpuUsage'), value: `${cpu.toFixed(0)}%`, sub: 'CPU', icon: 'cpu' },
    { label: t(lang, 'uptime'), value: uptime, sub: t(lang, 'sinceLaunch'), icon: 'scan' },
  ];
  const right = [
    { label: t(lang, 'activeModel'), value: model, sub: provider, icon: 'cube' },
    { label: t(lang, 'voiceEngine'), value: settings.voice.ttsEngine.toUpperCase(), sub: settings.voice.language, icon: 'wave' },
    { label: t(lang, 'memoryItems'), value: String(store.memories.length), sub: settings.memory.enabled ? t(lang, 'intEnabled') : t(lang, 'intDisabled'), icon: 'memory' },
    { label: t(lang, 'memUsage'), value: `${mem.toFixed(0)}%`, sub: 'RAM', icon: 'shield' },
  ];
  return (
    <section className="hero panel">
      <i className="corner tl" /><i className="corner tr" /><i className="corner bl" /><i className="corner br" />
      <header className="hero-head">
        <div>
          <small>{t(lang, 'diagnostics')}</small>
          <h2>{name.toUpperCase()} <span>CORE</span></h2>
        </div>
        <div className={`mode-chip mode-${store.mode}`}><i className="pulse" />{t(lang, store.mode === 'idle' ? 'standby' : store.mode)}</div>
      </header>
      <div className="hero-stage">
        <div className="ro-col">{left.map((r) => <Readout key={r.label} {...r} />)}</div>
        <div className={`core-wrap speaker-${tint.speaker}`}>
          <div className="holo-grid" />
          <div className="orbit o1" /><div className="orbit o2" /><div className="orbit o3" />
          <Suspense fallback={<SentinelFallback />}>
          <Sentinel
            accent={tint.accent}
            accent2={tint.accent2}
            amp={amp}
            mode={store.mode}
            bloom={settings.appearance.bloom}
            particles={settings.appearance.particles}
            reducedMotion={settings.appearance.reducedMotion}
            visible={props.visible}
            onCharacterError={() => store.setNote(t(lang, 'characterFailed'))}
            characterUrl={props.prefs.useCharacter ? props.character.url : null}
          />
          </Suspense>
          <div className="core-base"><i /><i /><i /></div>
        </div>
        <div className="ro-col end">{right.map((r) => <Readout key={r.label} {...r} />)}</div>
      </div>
      <footer className="hero-foot">
        <span className={`tag ${store.error ? 'warn' : 'ok'}`}>{t(lang, store.error ? 'degraded' : 'coreReady')}</span>
        <span className="muted">{t(lang, 'sayWake', { name })}</span>
      </footer>
    </section>
  );
}

/** لوحة نواة الذكاء: مراحل المسار والمحادثة المختصرة وحقل الأوامر. */
function CorePanel(props: ViewProps) {
  const { store, lang, name, send, live } = props;
  const [draft, setDraft] = useState('');
  const attachments = useAttachments(store.setNote);
  const ready = Boolean(draft.trim()) || attachments.items.length > 0;
  const stage = store.mode === 'listening' ? 0 : store.mode === 'thinking' ? (store.lines.at(-1)?.role === 'tool' ? 2 : 1) : store.mode === 'speaking' ? 3 : -1;
  const steps = ['pListen', 'pThink', 'pAct', 'pSpeak'];
  const last = store.lines.filter((line) => line.role === 'user' || line.role === 'assistant').slice(-3);
  return (
    <Panel
      className="p-core"
      title={`${name.toUpperCase()} · ${t(lang, 'aiCore')}`}
      aside={<>
        <button className="btn ghost" onClick={() => void store.chat.addProject()} title={t(lang, 'chatProjectHint')}><Icon name="folder" /> {t(lang, 'chatAddProject')}</button>
        <span className="tag">{t(lang, store.mode === 'idle' ? 'standby' : store.mode)}</span>
      </>}
    >
      <div className="core-grid">
        <ol className="pipeline">
          {steps.map((key, i) => (
            <li key={key} className={i === stage ? 'on' : i < stage ? 'past' : ''}>
              <i />{t(lang, key)}
            </li>
          ))}
        </ol>
        <div className="mini-chat">
          {last.length === 0 ? <p className="muted">{t(lang, 'emptyTalk', { name })}</p> : null}
          {last.map((line, i) => (
            <p key={i} className={line.role}><small>{line.role === 'user' ? t(lang, 'you') : name}</small>{line.role === 'assistant' && line.model ? <em className="msg-model" dir="ltr">{line.model}</em> : null}{line.role === 'assistant' ? <RichText text={line.text} /> : <span dir="auto">{line.text}</span>}<MessageImages images={line.images} /></p>
          ))}
        </div>
      </div>
      <AttachTray attachments={attachments} lang={lang} />
      <form
        className="command-input"
        onPaste={attachments.onPaste}
        onSubmit={(event) => {
          event.preventDefault();
          if (!ready || store.busy) return;
          send(draft, attachments.items);
          setDraft('');
          attachments.clear();
        }}
      >
        <ProjectPicker store={store} lang={lang} compact />
        <AttachButton attachments={attachments} lang={lang} />
        <ScreenButton live={live} lang={lang} />
        <input dir="auto" value={draft} onChange={(e) => setDraft(e.target.value)} placeholder={t(lang, 'typeHere')} aria-label={t(lang, 'typeHere')} />
        {store.busy
          ? <button type="button" className="btn danger" onClick={store.stopTurn} aria-label={t(lang, 'stopReply')} title={t(lang, 'stopReply')}><Icon name="stop" /></button>
          : <button className="btn" disabled={!ready} aria-label={t(lang, 'send')} title={t(lang, 'send')}><Icon name="send" /></button>}
      </form>
    </Panel>
  );
}

export function CommandCenter(props: ViewProps) {
  const hidden = new Set(props.prefs.hiddenPanels);
  const column = (side: 'left' | 'right') =>
    COMMAND_PANELS.filter((p) => p.side === side && !hidden.has(p.id)).map(({ id, View }) => <View key={id} {...props} />);
  return (
    <div className="command">
      <aside className="col">{column('left')}</aside>
      <div className="col center">
        <Hero {...props} />
        <CorePanel {...props} />
      </div>
      <aside className="col">{column('right')}</aside>
    </div>
  );
}
