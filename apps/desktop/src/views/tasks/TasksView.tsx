/**
 * لوحة المهام: أربعة أعمدة (للتنفيذ، قيد التنفيذ، محجوبة، منجزة).
 * كل مهمة ينفذها وكيل نترون فعلاً داخل مشروعها، والنتيجة الحقيقية تظهر على البطاقة.
 * قائمة الحالة على البطاقة تنقلها بين الأعمدة (سحب HTML معطّل في WebView2 مع إفلات الملفات الأصلي).
 */

import { useState } from 'react';
import type { TaskStatus } from '../../core/types';
import { t } from '../../i18n';
import { Icon, Panel, Ring } from '../../ui/primitives';
import type { ViewProps } from '../context';
import { COLUMNS, statusOf } from './status';
import { TaskCard } from './TaskCard';
import './tasks.css';

export function TasksView({ store, lang, go }: ViewProps) {
  const [title, setTitle] = useState('');
  const [project, setProject] = useState<string>(store.chat.projectId ?? '');
  const [filter, setFilter] = useState('');
  const tasks = store.tasks.filter((task) => task.title.toLowerCase().includes(filter.toLowerCase()));
  const count = (id: TaskStatus) => store.tasks.filter((task) => statusOf(task) === id).length;
  const add = async (run: boolean) => {
    const text = title.trim();
    if (!text) return;
    setTitle('');
    const created = await store.createTask(text, project || null);
    if (run && created) void store.runTask(created.id);
  };
  const pct = store.tasks.length ? (count('done') / store.tasks.length) * 100 : 0;
  return (
    <div className="page tasks-page">
      <Panel title={t(lang, 'taskStats')} className="task-stats">
        <Ring value={pct} size={140} label={t(lang, 'colDone')} />
        <ul className="stat-list">
          {COLUMNS.map((c) => <li key={c.id}><span>{t(lang, c.key)}</span><b>{count(c.id)}</b></li>)}
        </ul>
        <p className="muted small">{t(lang, 'taskHint')}</p>
      </Panel>
      <div className="tasks-main">
        <Panel title={t(lang, 'taskNew')} className="task-composer">
          <form className="tc-form" onSubmit={(e) => { e.preventDefault(); void add(false); }}>
            <input dir="auto" value={title} onChange={(e) => setTitle(e.target.value)} placeholder={t(lang, 'taskPlaceholder')} aria-label={t(lang, 'taskNew')} />
            <label className="tc-project wide">
              <Icon name="folder" size={13} />
              <select value={project} onChange={(e) => setProject(e.target.value)} aria-label={t(lang, 'chatProjects')}>
                <option value="">{t(lang, 'chatNoProject')}</option>
                {store.workspaces.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </select>
            </label>
            <button className="btn ghost" disabled={!title.trim()}><Icon name="plus" /> {t(lang, 'addTask')}</button>
            <button type="button" className="btn" disabled={!title.trim()} onClick={() => void add(true)}><Icon name="bolt" /> {t(lang, 'taskAddRun')}</button>
          </form>
        </Panel>
        <Panel title={t(lang, 'kanban')} aside={<input className="search" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="⌕" aria-label={t(lang, 'taskFilter')} />} className="kanban-panel">
          <div className="kanban">
            {COLUMNS.map((column) => {
              const items = tasks.filter((task) => statusOf(task) === column.id);
              return (
                <div key={column.id} className={`kcol ${column.id}`}>
                  <h4><i className={`dot ${column.dot}`} />{t(lang, column.key)} <em>{items.length}</em></h4>
                  {items.length === 0 ? <p className="muted small">—</p> : null}
                  {items.map((task) => <TaskCard key={task.id} task={task} status={column.id} store={store} projects={store.workspaces} lang={lang} go={go} />)}
                </div>
              );
            })}
          </div>
        </Panel>
      </div>
    </div>
  );
}
