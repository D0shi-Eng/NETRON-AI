/**
 * منتقي المشروع: يعرض مشروع المحادثة الحالية ويسمح بتبديله أو إضافة مجلد جديد.
 * يُستخدم في الشاشة الرئيسية وصفحة المحادثة معاً.
 */

import { t, type Lang } from '../../i18n';
import type { NetronStore } from '../../core/useNetron';
import { Icon } from '../../ui/primitives';
import './project-picker.css';

const ADD = '__add__';

export function ProjectPicker({ store, lang, compact = false }: { store: NetronStore; lang: Lang; compact?: boolean }) {
  const { chat, workspaces } = store;
  const current = workspaces.find((w) => w.id === chat.projectId);
  // المحادثة القائمة مربوطة بمشروعها؛ التبديل يبدأ محادثة جديدة في المشروع المختار
  const choose = (value: string) => {
    if (value === ADD) void chat.addProject();
    else chat.startNew(value || null);
  };
  return (
    <label className={`project-picker ${compact ? 'compact' : ''} ${current ? 'on' : ''}`} title={current ? current.path : t(lang, 'chatProjectHint')}>
      <Icon name="folder" size={14} />
      <select value={chat.projectId ?? ''} onChange={(e) => choose(e.target.value)} aria-label={t(lang, 'chatProjects')}>
        <option value="">{t(lang, 'chatNoProject')}</option>
        {workspaces.map((w) => (
          <option key={w.id} value={w.id}>{w.name}{w.exists ? '' : ` (${t(lang, 'projectMissing')})`}</option>
        ))}
        <option value={ADD}>+ {t(lang, 'chatAddProject')}</option>
      </select>
    </label>
  );
}
