/**
 * القائمة الجانبية للمحادثات: مجموعة لكل مشروع ومجموعة «عام»، مع بحث،
 * وإنشاء محادثة داخل مشروع، وإعادة تسمية وحذف بتأكيد مضمَّن (بلا نوافذ منبثقة).
 */

import { useMemo, useState } from 'react';
import type { SessionHead, Workspace } from '../../core/types';
import type { NetronStore } from '../../core/useNetron';
import { t, type Lang } from '../../i18n';
import { Icon } from '../../ui/primitives';

interface Group { id: string | null; name: string; path?: string; exists: boolean; items: SessionHead[] }

/** يجمع المحادثات حسب المشروع؛ مشروع محذوف = «عام». */
export function groupConversations(sessions: SessionHead[], projects: Workspace[], general: string): Group[] {
  const known = new Set(projects.map((p) => p.id));
  const groups: Group[] = projects.map((p) => ({ id: p.id, name: p.name, path: p.path, exists: p.exists, items: sessions.filter((s) => s.projectId === p.id) }));
  groups.push({ id: null, name: general, exists: true, items: sessions.filter((s) => !s.projectId || !known.has(s.projectId)) });
  return groups;
}

type Pending = { kind: 'chat' | 'project'; id: string } | null;

export function ChatSidebar({ store, lang }: { store: NetronStore; lang: Lang }) {
  const { chat } = store;
  const [query, setQuery] = useState('');
  const [closed, setClosed] = useState<Set<string>>(new Set());
  const [editing, setEditing] = useState<{ id: string; title: string } | null>(null);
  const [pending, setPending] = useState<Pending>(null);

  const groups = useMemo(() => {
    const q = query.trim().toLowerCase();
    const sessions = q ? store.sessions.filter((s) => s.title.toLowerCase().includes(q)) : store.sessions;
    return groupConversations(sessions, store.workspaces, t(lang, 'chatGeneral'));
  }, [lang, query, store.sessions, store.workspaces]);

  const toggle = (key: string) => setClosed((prev) => {
    const next = new Set(prev);
    if (next.has(key)) next.delete(key); else next.add(key);
    return next;
  });

  const commitRename = () => {
    if (editing) void chat.rename(editing.id, editing.title);
    setEditing(null);
  };

  return (
    <aside className="chat-side" aria-label={t(lang, 'chatProjects')}>
      <div className="cs-actions">
        <button className="btn" onClick={() => chat.startNew(chat.projectId)}><Icon name="plus" /> {t(lang, 'chatNewChat')}</button>
        <button className="btn ghost" onClick={() => void chat.addProject()} title={t(lang, 'chatAddProject')}><Icon name="folder" /> {t(lang, 'chatAddProject')}</button>
      </div>
      <label className="cs-search">
        <Icon name="search" size={14} />
        <input dir="auto" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t(lang, 'chatSearch')} aria-label={t(lang, 'chatSearch')} />
      </label>
      <div className="cs-groups">
        {groups.map((group) => {
          const key = group.id ?? '__general__';
          const open = !closed.has(key) || query.trim() !== '';
          if (group.id === null && group.items.length === 0 && store.workspaces.length > 0) return null;
          return (
            <section key={key} className={`cs-group ${chat.projectId === group.id && !chat.activeId ? 'picked' : ''}`}>
              <header>
                <button className="cs-toggle" onClick={() => toggle(key)} aria-expanded={open}>
                  <span className={`chev ${open ? 'open' : ''}`}><Icon name="chevron" size={12} /></span>
                  <Icon name={group.id ? 'folder' : 'chat'} size={14} />
                  <b>{group.name}</b>
                  {!group.exists ? <em className="warn">{t(lang, 'projectMissing')}</em> : null}
                </button>
                <span className="cs-tools">
                  <button className="icon-btn" title={t(lang, 'chatNewIn', { name: group.name })} onClick={() => chat.startNew(group.id)}><Icon name="plus" size={13} /></button>
                  {group.id ? <button className="icon-btn" title={t(lang, 'projectRemove')} onClick={() => setPending({ kind: 'project', id: group.id as string })}><Icon name="trash" size={13} /></button> : null}
                </span>
              </header>
              {group.path ? <code className="cs-path" dir="ltr" title={group.path}>{group.path}</code> : null}
              {pending?.kind === 'project' && pending.id === group.id ? (
                <div className="cs-confirm">
                  <p>{t(lang, 'projectRemoveConfirm', { name: group.name })}</p>
                  <button className="btn danger" onClick={() => { void chat.removeProject(group.id as string); setPending(null); }}>{t(lang, 'projectRemove')}</button>
                  <button className="btn ghost" onClick={() => setPending(null)}>{t(lang, 'cancel')}</button>
                </div>
              ) : null}
              {open ? (
                <ul>
                  {group.items.length === 0 ? <li className="muted small cs-empty">{t(lang, 'chatEmpty')}</li> : null}
                  {group.items.map((item) => (
                    <li key={item.id} className={`cs-item ${item.id === chat.activeId ? 'active' : ''}`}>
                      {editing?.id === item.id ? (
                        <input
                          autoFocus
                          dir="auto"
                          value={editing.title}
                          onChange={(e) => setEditing({ id: item.id, title: e.target.value })}
                          onBlur={commitRename}
                          onKeyDown={(e) => { if (e.key === 'Enter') commitRename(); if (e.key === 'Escape') { e.preventDefault(); setEditing(null); } }}
                          aria-label={t(lang, 'chatRename')}
                        />
                      ) : (
                        <button className="cs-open" onClick={() => void chat.select(item.id)} title={item.title}>
                          <span dir="auto">{item.title}</span>
                          <small>{t(lang, 'chatMessages', { count: String(item.count) })}</small>
                        </button>
                      )}
                      {pending?.kind === 'chat' && pending.id === item.id ? (
                        <span className="cs-tools show">
                          <button className="icon-btn danger" title={t(lang, 'chatDeleteConfirm')} onClick={() => { void chat.remove(item.id); setPending(null); }}><Icon name="check" size={13} /></button>
                          <button className="icon-btn" title={t(lang, 'cancel')} onClick={() => setPending(null)}><Icon name="close" size={13} /></button>
                        </span>
                      ) : (
                        <span className="cs-tools">
                          <button className="icon-btn" title={t(lang, 'chatRename')} onClick={() => setEditing({ id: item.id, title: item.title })}><Icon name="edit" size={13} /></button>
                          <button className="icon-btn" title={t(lang, 'chatDelete')} onClick={() => setPending({ kind: 'chat', id: item.id })}><Icon name="trash" size={13} /></button>
                        </span>
                      )}
                    </li>
                  ))}
                </ul>
              ) : null}
            </section>
          );
        })}
      </div>
    </aside>
  );
}
