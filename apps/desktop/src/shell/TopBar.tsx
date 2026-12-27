/**
 * الشريط العلوي: الهوية، المشغّل، حالة النظام، التنقل الرئيسي، الساعة، وأزرار النافذة.
 */

import { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { CoreMode, ViewId } from '../core/types';
import { t, type Lang } from '../i18n';
import { Icon } from '../ui/primitives';

/** الصفحات بترتيب عرضها؛ Ctrl+1..9 يتبع هذا الترتيب. */
export const NAV: { id: ViewId; key: string; icon: string }[] = [
  { id: 'command', key: 'navCommand', icon: 'grid' },
  { id: 'chat', key: 'navChat', icon: 'chat' },
  { id: 'tasks', key: 'navTasks', icon: 'tasks' },
  { id: 'routines', key: 'navRoutines', icon: 'bell' },
  { id: 'agents', key: 'navAgents', icon: 'agents' },
  { id: 'models', key: 'navModels', icon: 'cube' },
  { id: 'memory', key: 'navMemory', icon: 'memory' },
  { id: 'workspaces', key: 'navWorkspaces', icon: 'link' },
  { id: 'voice', key: 'navVoice', icon: 'wave' },
  { id: 'system', key: 'navSystem', icon: 'cpu' },
  { id: 'activity', key: 'navActivity', icon: 'shield' },
  { id: 'extensions', key: 'navExtensions', icon: 'grid' },
  { id: 'settings', key: 'navSettings', icon: 'gear' },
];

function useClock(lang: Lang) {
  const [now, setNow] = useState(new Date());
  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, []);
  const locale = lang === 'ar' ? 'ar-SA' : 'en-US';
  return {
    time: now.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit', second: '2-digit' }),
    date: now.toLocaleDateString(locale, { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' }),
  };
}

export function TopBar(props: {
  lang: Lang;
  name: string;
  userName: string;
  mode: CoreMode;
  healthy: boolean;
  view: ViewId;
  notices: number;
  onView: (view: ViewId) => void;
  onLang: () => void;
}) {
  const { lang } = props;
  const clock = useClock(lang);
  const status = t(lang, props.healthy ? 'coreReady' : 'degraded');
  return (
    <header className="topbar" data-tauri-drag-region>
      <div className="tb-left" data-tauri-drag-region>
        <div className="brand-mark"><i /><i /><i /></div>
        <div className="brand-text">
          <h1 data-text={props.name}>{props.name}</h1>
        </div>
        <div className={`sys-status ${props.healthy ? 'ok' : 'warn'}`}>
          <small>{t(lang, 'systemStatus')}</small>
          <b><i className="pulse" />{status}</b>
        </div>
      </div>
      <nav className="tb-nav" aria-label={t(lang, 'navMain')}>
        {NAV.map((item) => (
          <button key={item.id} className={props.view === item.id ? 'on' : ''} onClick={() => props.onView(item.id)} aria-current={props.view === item.id ? 'page' : undefined} aria-label={t(lang, item.key)} title={t(lang, item.key)}>
            <Icon name={item.icon} size={15} />
            <span>{t(lang, item.key)}</span>
          </button>
        ))}
      </nav>
      <div className="tb-right" data-tauri-drag-region>
        <div className="operator">
          <small>{t(lang, 'operator')}</small>
          <b>{props.userName || '—'}</b>
        </div>
        <button className="tb-btn" onClick={props.onLang} title={t(lang, 'switchLanguage')} aria-label={t(lang, 'switchLanguage')}>{lang === 'ar' ? 'EN' : 'ع'}</button>
        <button className="tb-btn bell" onClick={() => props.onView('command')} title={t(lang, 'noticesCount', { count: String(props.notices) })} aria-label={t(lang, 'noticesCount', { count: String(props.notices) })}>
          <Icon name="bell" />
          {props.notices ? <em>{props.notices}</em> : null}
        </button>
        <div className="clock">
          <small>{clock.date}</small>
          <b>{clock.time}</b>
        </div>
        <div className="win">
          <button onClick={() => void getCurrentWindow().minimize()} aria-label={t(lang, 'winMinimize')}><Icon name="min" /></button>
          <button onClick={() => void getCurrentWindow().toggleMaximize()} aria-label={t(lang, 'winMaximize')}><Icon name="grid" /></button>
          <button onClick={() => void getCurrentWindow().close()} aria-label={t(lang, 'winClose')}><Icon name="close" /></button>
        </div>
      </div>
    </header>
  );
}
