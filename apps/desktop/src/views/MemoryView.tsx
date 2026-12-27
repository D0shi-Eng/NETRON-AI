/**
 * صفحة الذاكرة: ما يتذكره المساعد، بحث، إضافة يدوية (عامة أو لمشروع)، حذف بتأكيد، وإعدادات الحقن.
 * كل ذكرى تُظهر نطاقها: عامة تُستخدم في كل محادثة، أو خاصة بمشروع لا تظهر خارجه.
 */

import { useState } from 'react';
import { t } from '../i18n';
import { Icon, Panel } from '../ui/primitives';
import type { ViewProps } from './context';

export function MemoryView({ store, settings, lang, name }: ViewProps) {
  const [query, setQuery] = useState('');
  const [draft, setDraft] = useState('');
  const [scope, setScope] = useState('');
  const [confirm, setConfirm] = useState<string | null>(null);
  const items = store.memories.filter((m) => m.content.toLowerCase().includes(query.toLowerCase()));
  const tags = [...new Set(store.memories.flatMap((m) => m.tags || []))];
  const flip = (key: 'enabled' | 'autoInject' | 'useModelJudge') =>
    store.persist({ ...settings, memory: { ...settings.memory, [key]: !settings.memory[key] } });
  const scopeName = (raw?: string) => {
    if (!raw || raw === 'global') return t(lang, 'memGlobal');
    const id = raw.replace(/^project:/, '');
    return store.workspaces.find((w) => w.id === id)?.name ?? t(lang, 'memOldProject');
  };
  const add = async () => {
    if (draft.trim() && (await store.addMemory(draft.trim(), scope || null))) setDraft('');
  };
  return (
    <div className="page">
      <div className="page-head">
        <h2>{t(lang, 'memoryTitle')}</h2>
        <p>{t(lang, 'memorySub', { name })}</p>
      </div>
      <div className="grid-3">
        <Panel title={t(lang, 'memoryItems')}><p className="big-num">{store.memories.length}</p></Panel>
        <Panel title={t(lang, 'memTags')}><div className="tags">{tags.length ? tags.map((tag) => <span key={tag} className="tag">{tag}</span>) : <span className="muted">—</span>}</div></Panel>
        <Panel title={t(lang, 'tabsMemory')}>
          <div className="switches">
            <button className={`switch ${settings.memory.enabled ? 'on' : ''}`} aria-pressed={settings.memory.enabled} onClick={() => flip('enabled')}><i />{t(lang, 'memoryOn')}</button>
            <button className={`switch ${settings.memory.autoInject ? 'on' : ''}`} aria-pressed={settings.memory.autoInject} onClick={() => flip('autoInject')}><i />{t(lang, 'inject')}</button>
            <button className={`switch ${settings.memory.useModelJudge ? 'on' : ''}`} aria-pressed={settings.memory.useModelJudge} onClick={() => flip('useModelJudge')}><i />{t(lang, 'judge')}</button>
          </div>
        </Panel>
      </div>
      <Panel title={t(lang, 'memAdd')}>
        <form className="inline-form wrap" onSubmit={(e) => { e.preventDefault(); void add(); }}>
          <input dir="auto" value={draft} onChange={(e) => setDraft(e.target.value)} placeholder={t(lang, 'memAddHint')} aria-label={t(lang, 'memAdd')} style={{ flex: '1 1 320px' }} />
          <select value={scope} onChange={(e) => setScope(e.target.value)} aria-label={t(lang, 'memScope')}>
            <option value="">{t(lang, 'memGlobal')}</option>
            {store.workspaces.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
          </select>
          <button className="btn" disabled={!draft.trim() || !settings.memory.enabled}><Icon name="plus" /> {t(lang, 'memSave')}</button>
        </form>
        {!settings.memory.enabled ? <p className="muted small">{t(lang, 'memOff')}</p> : null}
      </Panel>
      <Panel title={t(lang, 'memory')} aside={<input className="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="⌕" aria-label={t(lang, 'memSearch')} dir="auto" />}>
        {items.length === 0 ? <p className="muted">{t(lang, 'noMemory')}</p> : null}
        <ul className="mem-list">
          {items.map((m) => (
            <li key={m.id}>
              <p dir="auto">{m.content}</p>
              <div className="mem-meta">
                <span className={`tag ${m.scope && m.scope !== 'global' ? 'ok' : ''}`}><Icon name={m.scope && m.scope !== 'global' ? 'folder' : 'memory'} size={11} /> {scopeName(m.scope)}</span>
                {m.source ? <span className={`tag ${m.source === 'user' ? 'ok' : ''}`} title={t(lang, 'memSource')}>{m.source === 'user' ? t(lang, 'memFromYou') : t(lang, 'memInferred')}</span> : null}
                {(m.tags || []).map((tag) => <span key={tag} className="tag">{tag}</span>)}
                {confirm === m.id ? (
                  <span className="tc-confirm">
                    <small>{t(lang, 'memForgetConfirm')}</small>
                    <button className="icon-btn danger" onClick={() => { setConfirm(null); void store.forgetMemory(m.id); }} title={t(lang, 'memForget')}><Icon name="check" size={13} /></button>
                    <button className="icon-btn" onClick={() => setConfirm(null)} title={t(lang, 'cancel')}><Icon name="close" size={13} /></button>
                  </span>
                ) : (
                  <button className="icon-btn" onClick={() => setConfirm(m.id)} title={t(lang, 'memForget')}><Icon name="trash" size={13} /></button>
                )}
              </div>
            </li>
          ))}
        </ul>
      </Panel>
    </div>
  );
}
