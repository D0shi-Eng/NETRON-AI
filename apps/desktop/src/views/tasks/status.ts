/** أعمدة لوحة المهام وحالة كل مهمة. */
import type { TaskItem, TaskStatus } from '../../core/types';

export const COLUMNS: { id: TaskStatus; key: string; dot: string }[] = [
  { id: 'todo', key: 'colTodo', dot: 'on' },
  { id: 'doing', key: 'colActive', dot: 'warn' },
  { id: 'blocked', key: 'colBlocked', dot: 'danger' },
  { id: 'done', key: 'colDone', dot: 'ok' },
];

/** عمود المهمة: الحقل status من النواة («active» القديمة = قيد التنفيذ)، وإلا يُشتق من done. */
export function statusOf(task: TaskItem): TaskStatus {
  const s = task.status === 'active' ? 'doing' : (task.status as TaskStatus | undefined);
  if (s && COLUMNS.some((c) => c.id === s)) return s;
  return task.done ? 'done' : 'todo';
}
