/**
 * سجل النشاط والمراجعة: كل ما فعله المساعد (أدوات، محادثات، صوت، نظام) بترتيب زمني مع تصفية حسب النوع.
 */

import { useState } from 'react';
import { t } from '../i18n';
import { Icon, Panel } from '../ui/primitives';
import type { ViewProps } from './context';

const ICON: Record<string, string> = { tool: 'terminal', chat: 'chat', voice: 'mic', system: 'shield', routine: 'bell', memory: 'memory', stop: 'stop' };

export function ActivityView({ store, lang }: ViewProps) {
  const kinds = ['all', ...new Set(store.audit.map((a) => a.kind))];
  const [kind, setKind] = useState('all');
  const items = store.audit.filter((a) => kind === 'all' || a.kind === kind);
  return (
    <div className="page">
      <div className="page-head row-between">
        <div><h2>{t(lang, 'activityTitle')}</h2><p>{t(lang, 'activitySub')}</p></div>
        <div className="seg">
          {kinds.map((k) => (
            <button key={k} className={kind === k ? 'on' : ''} onClick={() => setKind(k)}>
              {t(lang, `kind_${k}`) === `kind_${k}` ? k : t(lang, `kind_${k}`)} ({k === 'all' ? store.audit.length : store.audit.filter((a) => a.kind === k).length})
            </button>
          ))}
        </div>
      </div>
      <Panel>
        {items.length === 0 ? <p className="muted">{t(lang, 'noActivity')}</p> : null}
        <ol className="timeline">
          {items.map((a) => (
            // توقف يستحق الفحص (⚠) يُبرز ليُرى فوراً
            <li key={a.id} className={`${a.kind} ${a.kind === 'stop' && a.title.startsWith('⚠') ? 'investigate' : ''}`}>
              <span className="tl-icon"><Icon name={ICON[a.kind] || 'sparkle'} size={14} /></span>
              <div><b>{a.title}</b>{a.detail ? <p>{a.detail}</p> : null}</div>
              <time dir="ltr">{a.at.slice(0, 16).replace('T', ' ')}</time>
            </li>
          ))}
        </ol>
      </Panel>
    </div>
  );
}
