/**
 * المشاريع: المجلدات التي يعمل عليها الوكلاء، مع فرع git وعدد الملفات المعدّلة، وبدء محادثة داخل أي مشروع.
 */

import { useState } from 'react';
import { t } from '../i18n';
import { Dot, Icon, Panel } from '../ui/primitives';
import type { ViewProps } from './context';

export function WorkspacesView({ store, lang, go }: ViewProps) {
  const [label, setLabel] = useState('');
  const [path, setPath] = useState('');
  const [confirm, setConfirm] = useState<string | null>(null);
  const add = async () => {
    // المرفوض (مجلد محمي مثلاً) يبقى في الحقل للتصحيح
    if (label.trim() && path.trim() && (await store.createWorkspace(label.trim(), path.trim()))) { setLabel(''); setPath(''); }
  };
  return (
    <div className="page">
      <div className="page-head">
        <h2>{t(lang, 'workspacesTitle')}</h2>
        <p>{t(lang, 'workspacesSub')}</p>
      </div>
      <Panel title={t(lang, 'workspaceNew')}>
        <form className="inline-form" onSubmit={(e) => { e.preventDefault(); void add(); }}>
          <input value={label} onChange={(e) => setLabel(e.target.value)} placeholder={t(lang, 'workspaceName')} aria-label={t(lang, 'workspaceName')} style={{ maxWidth: 240 }} />
          <input value={path} onChange={(e) => setPath(e.target.value)} placeholder={'C:\\Projects\\my-app'} aria-label={t(lang, 'workspacePath')} dir="ltr" />
          <button className="btn" disabled={!label.trim() || !path.trim()} aria-label={t(lang, 'workspaceNew')} title={t(lang, 'workspaceNew')}><Icon name="plus" /></button>
          <button type="button" className="btn ghost" onClick={() => void store.chat.addProject(undefined, label)}><Icon name="folder" /> {t(lang, 'chatAddProject')}</button>
        </form>
      </Panel>
      <div className="ws-grid">
        {store.workspaces.length === 0 ? <Panel><p className="muted">{t(lang, 'noWorkspaces')}</p></Panel> : null}
        {store.workspaces.map((w) => (
          <Panel
            key={w.id}
            className="ws-card"
            title={w.name}
            aside={<>
              <button className="link-btn" title={t(lang, 'chatNewIn', { name: w.name })} aria-label={t(lang, 'chatNewIn', { name: w.name })} onClick={() => { store.chat.startNew(w.id); go('chat'); }}><Icon name="chat" size={14} /></button>
              <button className="link-btn" title={t(lang, 'projectRemove')} aria-label={t(lang, 'projectRemove')} onClick={() => setConfirm(w.id)}><Icon name="close" size={14} /></button>
            </>}
          >
            {confirm === w.id ? (
              <div className="cs-confirm">
                <p>{t(lang, 'projectRemoveConfirm', { name: w.name })}</p>
                <button className="btn danger" onClick={() => { setConfirm(null); void store.chat.removeProject(w.id); }}>{t(lang, 'projectRemove')}</button>
                <button className="btn ghost" onClick={() => setConfirm(null)}>{t(lang, 'cancel')}</button>
              </div>
            ) : null}
            <div className="ws-banner"><Icon name="cube" size={28} /></div>
            <code dir="ltr">{w.path}</code>
            <ul className="stat-list">
              <li><span>{t(lang, 'wsState')}</span><b><Dot on={w.exists} /> {w.exists ? t(lang, 'wsFound') : t(lang, 'missing')}</b></li>
              <li><span>git</span><b>{w.branch || '—'}</b></li>
              <li><span>{t(lang, 'wsDirty')}</span><b>{w.dirty ?? '—'}</b></li>
            </ul>
            {w.note ? <p className="muted small">{w.note}</p> : null}
          </Panel>
        ))}
      </div>
    </div>
  );
}
