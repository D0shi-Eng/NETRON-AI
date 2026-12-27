/**
 * بطاقة مهمة: العنوان، المشروع، حالة التنفيذ الحية، النتيجة الحقيقية، وأزرار التنفيذ والحذف.
 */

import { useEffect, useState } from 'react';
import type { TaskItem, TaskStatus, Workspace } from '../../core/types';
import type { NetronStore } from '../../core/useNetron';
import { t, type Lang } from '../../i18n';
import { Icon } from '../../ui/primitives';
import type { ViewId } from '../../core/types';
import { COLUMNS } from './status';

/** مدة منذ بداية التنفيذ، تتحدث كل ثانية أثناء العمل. */
function useElapsed(since: string | null | undefined, live: boolean): string {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!live) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [live]);
  if (!since) return '';
  const secs = Math.max(0, Math.round((now - Date.parse(since)) / 1000));
  return secs < 60 ? `${secs}s` : `${Math.floor(secs / 60)}m ${secs % 60}s`;
}

interface Props {
  task: TaskItem;
  status: string;
  store: NetronStore;
  projects: Workspace[];
  lang: Lang;
  go: (view: ViewId) => void;
}

export function TaskCard({ task, status, store, projects, lang, go }: Props) {
  const [confirm, setConfirm] = useState(false);
  const [open, setOpen] = useState(status === 'blocked');
  // «يعمل» فقط إن كان نترون ينفذها فعلاً (لها بداية بلا نهاية)، لا إن سُحبت يدوياً للعمود
  const running = status === 'doing' && Boolean(task.startedAt) && !task.finishedAt;
  const elapsed = useElapsed(task.startedAt, running);
  const project = projects.find((p) => p.id === task.projectId);
  const known = store.sessions.some((s) => s.id === task.conversationId);
  const temp = task.id.startsWith('tmp_');
  const openChat = () => {
    if (!task.conversationId) return;
    void store.chat.select(task.conversationId).then(() => go('chat'));
  };
  return (
    <article
      className={`tcard ${status} ${running ? 'live' : ''}`}
    >
      <header>
        <b dir="auto">{task.title}</b>
        {confirm ? (
          <span className="tc-confirm">
            <small>{t(lang, 'taskDeleteConfirm')}</small>
            <button className="icon-btn danger" onClick={() => void store.deleteTask(task.id)} title={t(lang, 'taskDelete')}><Icon name="check" size={13} /></button>
            <button className="icon-btn" onClick={() => setConfirm(false)} title={t(lang, 'cancel')}><Icon name="close" size={13} /></button>
          </span>
        ) : (
          <button className="icon-btn" disabled={running || temp} onClick={() => setConfirm(true)} title={t(lang, 'taskDelete')}><Icon name="trash" size={13} /></button>
        )}
      </header>

      <div className="tc-meta">
        <label className="tc-project" title={project?.path}>
          <Icon name="folder" size={12} />
          <select value={task.projectId ?? ''} disabled={running || temp} onChange={(e) => void store.setTaskProject(task.id, e.target.value || null)} aria-label={t(lang, 'chatProjects')}>
            <option value="">{t(lang, 'chatNoProject')}</option>
            {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </label>
        {running ? null : (
          <select className="tc-status" value={status} disabled={temp} onChange={(e) => void store.moveTaskTo(task.id, e.target.value as TaskStatus)} aria-label={t(lang, 'taskStatus')}>
            {COLUMNS.map((c) => <option key={c.id} value={c.id}>{t(lang, c.key)}</option>)}
          </select>
        )}
        {running ? <span className="tc-time" dir="ltr">{elapsed}</span> : null}
      </div>

      {running ? (
        <div className="tc-running"><i className="tc-bar" /><small>{t(lang, 'taskRunning')}</small></div>
      ) : null}

      {task.result && !running ? (
        <div className={`tc-result ${status === 'blocked' ? 'bad' : ''}`}>
          <button className="tc-toggle" onClick={() => setOpen((v) => !v)} aria-expanded={open}>
            <Icon name={status === 'blocked' ? 'shield' : 'sparkle'} size={12} /> {status === 'blocked' ? t(lang, 'taskFailed') : t(lang, 'taskResult')}
          </button>
          {open ? <p dir="auto">{task.result}</p> : null}
        </div>
      ) : null}

      <footer>
        {!running ? (
          <button className="btn tc-run" disabled={temp} onClick={() => void store.runTask(task.id)}>
            <Icon name="bolt" size={13} /> {task.result ? t(lang, 'taskRerun') : t(lang, 'taskRun')}
          </button>
        ) : (
          <button className="btn danger tc-run" onClick={() => void store.stopTask(task.id)}><Icon name="stop" size={13} /> {t(lang, 'taskStop')}</button>
        )}
        {task.conversationId && known ? <button className="link-btn" onClick={openChat}><Icon name="chat" size={12} /> {t(lang, 'taskOpenChat')}</button> : null}
      </footer>
    </article>
  );
}
