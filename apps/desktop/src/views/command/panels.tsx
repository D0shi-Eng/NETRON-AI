/**
 * لوحات مركز القيادة. كل لوحة مكوّن مستقل يقرأ من ViewProps فقط.
 */

import { useState } from 'react';
import { useLocalServers } from '../../core/localServers';
import { integrationRows, onlineCount, type IntegrationState } from './integrations';
import { PROVIDER_CATALOG, providerName } from '../../shared';
import { statusOf } from '../tasks/status';
import { t } from '../../i18n';
import { Bar, Dot, Icon, Panel, Ring, Sparkline } from '../../ui/primitives';
import type { ViewProps } from '../context';

/** درجة سلامة تقريبية من حمل المعالج والذاكرة. */
export function healthScore(cpu: number, mem: number): number {
  return Math.round(Math.max(0, 100 - Math.max(0, cpu - 60) * 1.2 - Math.max(0, mem - 70) * 1.5));
}

export function QuickActions({ lang, send, voice, live, go, store, settings }: ViewProps) {
  const [adding, setAdding] = useState(false);
  const brief = t(lang, 'askBrief');
  const scan = t(lang, 'askScan');
  const items = [
    { icon: 'mic', label: t(lang, 'qaVoice'), run: voice.toggleConversation },
    { icon: 'sparkle', label: t(lang, 'qaBrief'), run: () => send(brief) },
    { icon: 'scan', label: t(lang, 'qaScan'), run: () => send(scan) },
    { icon: 'plus', label: t(lang, 'qaTask'), run: () => setAdding((v) => !v) },
    { icon: 'grid', label: t(lang, 'qaArrange'), run: () => go('settings') },
  ];
  const emergency = () => {
    voice.silence();
    if (live.running || live.starting) void live.stop();
    void store.stopAll().then((count) => { if (count !== null) store.setNote(t(lang, 'stopped', { count: String(count) })); });
  };
  return (
    <Panel title={t(lang, 'quickActions')} className="p-quick">
      <div className="qa-list">
        {items.map((item) => (
          <button key={item.label} className="qa" onClick={item.run}>
            <span>{item.label}</span>
            <Icon name={item.icon} />
          </button>
        ))}
      </div>
      {adding ? (
        <form
          className="inline-form"
          onSubmit={(event) => {
            event.preventDefault();
            const input = event.currentTarget.elements.namedItem('title') as HTMLInputElement;
            if (input.value.trim()) void store.createTask(input.value.trim());
            setAdding(false);
          }}
        >
          <input name="title" autoFocus placeholder={t(lang, 'addTask')} />
        </form>
      ) : null}
      <button className="qa danger" onClick={emergency} title={settings.general.assistantName}>
        <span>{t(lang, 'emergencyStop')}</span>
        <Icon name="stop" />
      </button>
    </Panel>
  );
}

export function LinkedProviders({ lang, store, settings, go }: ViewProps) {
  const rows = PROVIDER_CATALOG.filter((p) => p.id !== 'reflex' && p.id !== 'compatible');
  const detected = useLocalServers();
  // المحلي إن ردّ خادمه فعلاً، والسحابي بمفتاح، وسطر الأوامر إن كانت الأداة مثبتة
  const isLinked = (p: (typeof rows)[number]) =>
    p.kind === 'local' ? Boolean(detected?.includes(p.id)) : (p.kind === 'cli' ? store.clis.some((c) => c.name === ('cli' in p ? p.cli : '') && c.installed) : store.keys.includes(p.key));
  const linkedCount = rows.filter(isLinked).length;
  return (
    <Panel
      title={t(lang, 'linkedProviders')}
      aside={<span className="tag ok">{linkedCount}/{rows.length}</span>}
      className="p-providers"
    >
      <ul className="prov-list">
        {rows.map((p) => {
          const linked = isLinked(p);
          const active = settings.providers.active.providerId === p.id;
          return (
            <li key={p.id} className={active ? 'active' : ''}>
              <span className="prov-badge">{p.nameEn.slice(0, 1)}</span>
              <span className="prov-name">
                <b>{providerName(p, lang)}</b>
                <small>{p.kind === 'local' ? t(lang, detected === null ? 'intChecking' : linked ? 'online' : 'offline') : p.kind === 'cli' ? (linked ? t(lang, 'installed') : t(lang, 'missing')) : linked ? t(lang, 'linked') : t(lang, 'notLinked')}</small>
              </span>
              <Dot on={linked} />
            </li>
          );
        })}
      </ul>
      <button className="link-btn" onClick={() => go('models')}>{t(lang, 'manageProviders')} ›</button>
    </Panel>
  );
}

const STATUS_LABEL = { todo: 'colTodo', doing: 'colActive', blocked: 'colBlocked', done: 'colDone' } as const;

export function ActiveTasks({ lang, store, go }: ViewProps) {
  const open = store.tasks.filter((task) => !task.done);
  const done = store.tasks.length - open.length;
  return (
    <Panel
      title={t(lang, 'activeTasks')}
      aside={<button className="link-btn" onClick={() => go('tasks')}>{t(lang, 'viewAll')} ({store.tasks.length})</button>}
      className="p-tasks"
    >
      {store.tasks.length === 0 ? <p className="muted">{t(lang, 'noTasks')}</p> : null}
      {[...open, ...store.tasks.filter((task) => task.done)].slice(0, 5).map((task) => (
        <label key={task.id} className={`task-row ${task.done ? 'done' : ''}`}>
          <input type="checkbox" checked={task.done} disabled={statusOf(task) === 'doing' && Boolean(task.startedAt) && !task.finishedAt} onChange={(e) => void store.toggleTask(task.id, e.target.checked)} />
          <span dir="auto">{task.title}</span>
          <em>{t(lang, STATUS_LABEL[statusOf(task)])}</em>
        </label>
      ))}
      <Bar value={store.tasks.length ? (done / store.tasks.length) * 100 : 0} tone="ok" />
    </Panel>
  );
}

export function SystemOverview({ lang, store }: ViewProps) {
  const cpu = store.sample?.cpuPercent ?? 0;
  const mem = store.sample?.memPercent ?? 0;
  const net = store.sample ? (store.sample.netRxBytes + store.sample.netTxBytes) / 1024 : 0;
  const score = healthScore(cpu, mem);
  const verdict = score > 85 ? 'excellent' : score > 60 ? 'good' : 'strained';
  return (
    <Panel title={t(lang, 'overview')} className="p-overview">
      <div className="overview">
        <Ring value={score} size={128} label={t(lang, 'health')} sub={t(lang, verdict)} />
        <ul className="stat-list">
          <li><span>{t(lang, 'cpuUsage')}</span><b>{cpu.toFixed(0)}%</b></li>
          <li><span>{t(lang, 'memUsage')}</span><b>{mem.toFixed(0)}%</b></li>
          <li><span>{t(lang, 'netFlow')}</span><b>{net.toFixed(0)} KB/s</b></li>
          <li><span>{t(lang, 'diskUsage')}</span><b>{(store.sample?.diskPercent ?? 0).toFixed(0)}%</b></li>
        </ul>
      </div>
      <Sparkline points={store.cpuHistory} max={100} />
    </Panel>
  );
}

export function Integrations({ lang, settings, store }: ViewProps) {
  // فحص حقيقي للخوادم المحلية، بدل الحكم من وجود رابط في الإعدادات
  const detected = useLocalServers();
  const rows = integrationRows({ telegramEnabled: settings.integrations.telegramEnabled, keys: store.keys, detected });
  return (
    <Panel title={t(lang, 'devices')} aside={<span className="tag ok">{onlineCount(rows)} {t(lang, 'online')}</span>} className="p-devices">
      <ul className="dev-list">
        {rows.map((row) => {
          const good = row.state === 'online' || row.state === 'keySaved' || row.state === 'enabled';
          return (
            <li key={row.name}>
              <span className={good ? 'ok' : 'off'}><Dot on={good} /> {t(lang, INTEGRATION_LABEL[row.state])}</span>
              <b>{row.name}</b>
            </li>
          );
        })}
      </ul>
    </Panel>
  );
}

/** مفتاح الترجمة لكل حالة تكامل. */
const INTEGRATION_LABEL: Record<IntegrationState, string> = {
  online: 'online',
  offline: 'offline',
  checking: 'intChecking',
  keySaved: 'intKeySaved',
  noKey: 'intNoKey',
  enabled: 'intEnabled',
  disabled: 'intDisabled',
};

/** نتائج الروتينات والإشعارات. طلبات الموافقة تظهر فوق كل الصفحات (ApprovalCards) لا هنا. */
export function Notices({ lang, store }: ViewProps) {
  return (
    <Panel title={t(lang, 'noticesTitle')} aside={<span className="tag">{store.notices.length}</span>} className="p-needs">
      {store.notices.length === 0 ? <p className="muted">{t(lang, 'noNotices')}</p> : null}
      {store.notices.slice(0, 5).map((notice, i) => (
        <div key={`${notice.id}-${i}`} className="need info">
          <div><b dir="auto">{notice.title}</b><small dir="auto">{notice.body}</small></div>
          <button className="icon-btn" onClick={() => store.dismissNotice(notice)} title={t(lang, 'dismiss')} aria-label={t(lang, 'dismiss')}><Icon name="close" size={13} /></button>
        </div>
      ))}
    </Panel>
  );
}

export function Activity({ lang, store }: ViewProps) {
  const events = [...store.lines].reverse().slice(0, 6);
  const ago = (at?: number) => {
    if (!at) return '';
    const s = Math.max(0, Math.round((Date.now() - at) / 1000));
    return s < 60 ? `${s}s` : `${Math.round(s / 60)}m`;
  };
  return (
    <Panel title={t(lang, 'activity')} className="p-activity">
      {events.length === 0 ? <p className="muted">{t(lang, 'noActivity')}</p> : null}
      <ul className="act-list">
        {events.map((line, i) => (
          <li key={i} className={line.role}>
            <Icon name={line.role === 'tool' ? 'terminal' : line.role === 'user' ? 'mic' : 'sparkle'} size={13} />
            <span>{line.text}</span>
            <em>{ago(line.at)}</em>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
