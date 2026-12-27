/**
 * لوحة المهام والروتينات بتحديث فوري (optimistic): الواجهة تتغير لحظة الضغط،
 * والنواة تُستدعى في الخلفية، وعند الفشل نعيد الحالة السابقة ونعرض الخطأ.
 * لا إعادة تحميل كاملة بعد كل زر (كانت سبب التأخير).
 */

import { useCallback, useState } from 'react';
import { addRoutine, addTask, moveTask, removeRoutine, routineRun, setRoutine, setTask, taskCancel, tasksProject, tasksRemove, tasksRun } from '../api';
import { t } from '../i18n';
import { messageOf } from './messageOf';
import type { Bootstrap, Routine, TaskItem, TaskStatus } from './types';

type SetData = React.Dispatch<React.SetStateAction<Bootstrap | null>>;

export interface BoardControl {
  /** يعيد المهمة المنشأة (أو null عند الفشل). */
  createTask: (title: string, projectId?: string | null) => Promise<TaskItem | null>;
  toggleTask: (id: string, done: boolean) => Promise<void>;
  moveTaskTo: (id: string, status: TaskStatus) => Promise<void>;
  deleteTask: (id: string) => Promise<void>;
  setTaskProject: (id: string, projectId: string | null) => Promise<void>;
  /** ينفّذ المهمة فعلاً عبر الوكيل (الحالة تتحدث بأحداث "agent"). */
  runTask: (id: string) => Promise<void>;
  /** يوقف مهمة جارية؛ حالتها النهائية تصل بحدث "task". */
  stopTask: (id: string) => Promise<void>;
  createRoutine: (title: string, when: string, category: string) => Promise<boolean>;
  toggleRoutine: (id: string, enabled: boolean) => Promise<void>;
  deleteRoutine: (id: string) => Promise<void>;
  /** يبدأ الروتين في الخلفية؛ false إن تعذّر البدء. */
  runRoutine: (id: string) => Promise<boolean>;
  /** الروتينات الجارية الآن (تبقى حتى يصل حدث النتيجة، مهما تنقل المستخدم بين الصفحات). */
  runningRoutines: string[];
  routineEnded: (id: string) => void;
  /** يطبّق مهمة محدَّثة وصلت من النواة. */
  applyTask: (task: TaskItem) => void;
}

/** `dataRef` = آخر حالة معروفة (للقطة التراجع؛ دوال setState تُنفَّذ لاحقاً فلا تصلح للقراءة). */
export function useBoard(setData: SetData, setNote: (note: string) => void, dataRef: React.RefObject<Bootstrap | null>): BoardControl {
  const tasks = useCallback((fn: (list: TaskItem[]) => TaskItem[]) => setData((prev) => (prev ? { ...prev, tasks: fn(prev.tasks) } : prev)), [setData]);
  const routines = useCallback((fn: (list: Routine[]) => Routine[]) => setData((prev) => (prev ? { ...prev, routines: fn(prev.routines) } : prev)), [setData]);
  const fail = useCallback((err: unknown) => setNote(messageOf(err)), [setNote]);
  const [runningRoutines, setRunning] = useState<string[]>([]);
  const routineEnded = useCallback((id: string) => setRunning((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : prev)), []);

  /** تغيير فوري ثم استدعاء النواة؛ عند الفشل تعود اللقطة السابقة. */
  const optimistic = useCallback(async <T,>(apply: () => void, rollback: () => void, call: () => Promise<T>) => {
    apply();
    try {
      return await call();
    } catch (err) {
      rollback();
      fail(err);
      return undefined;
    }
  }, [fail]);

  const snapshotTasks = useCallback(() => {
    const saved = dataRef.current?.tasks ?? [];
    return () => tasks(() => saved);
  }, [dataRef, tasks]);

  const snapshotRoutines = useCallback(() => {
    const saved = dataRef.current?.routines ?? [];
    return () => routines(() => saved);
  }, [dataRef, routines]);

  const applyTask = useCallback((task: TaskItem) => tasks((list) => (list.some((t) => t.id === task.id) ? list.map((t) => (t.id === task.id ? task : t)) : [task, ...list])), [tasks]);

  const patchTask = (id: string, part: Partial<TaskItem>) => tasks((list) => list.map((t) => (t.id === id ? { ...t, ...part } : t)));

  return {
    applyTask,
    runningRoutines,
    routineEnded,
    createTask: async (title, projectId = null) => {
      const temp: TaskItem = { id: `tmp_${Date.now()}`, title, done: false, status: 'todo', projectId };
      const rollback = snapshotTasks();
      const created = await optimistic(() => tasks((list) => [temp, ...list]), rollback, () => addTask(title));
      if (!created) return null;
      let item = created as unknown as TaskItem;
      if (projectId) item = ((await tasksProject(item.id, projectId).catch(fail)) as TaskItem | undefined) ?? item;
      tasks((list) => list.map((t) => (t.id === temp.id ? item : t)));
      return item;
    },
    toggleTask: async (id, done) => {
      await optimistic(() => patchTask(id, { done, status: done ? 'done' : 'todo' }), snapshotTasks(), () => setTask(id, done));
    },
    moveTaskTo: async (id, status) => {
      await optimistic(() => patchTask(id, { status, done: status === 'done' }), snapshotTasks(), () => moveTask(id, status));
    },
    deleteTask: async (id) => {
      const rollback = snapshotTasks();
      const ok = await optimistic(() => tasks((list) => list.filter((t) => t.id !== id)), rollback, () => tasksRemove(id));
      if (ok === false) {
        rollback();
        setNote(t(dataRef.current?.settings.general.language === 'ar' ? 'ar' : 'en', 'taskBusyDelete'));
      }
    },
    setTaskProject: async (id, projectId) => {
      await optimistic(() => patchTask(id, { projectId }), snapshotTasks(), () => tasksProject(id, projectId));
    },
    runTask: async (id) => {
      await optimistic(() => patchTask(id, { status: 'doing', done: false, result: '', startedAt: new Date().toISOString(), finishedAt: null }), snapshotTasks(), () => tasksRun(id));
    },
    stopTask: async (id) => {
      await taskCancel(id).catch(fail);
    },
    createRoutine: async (title, when, category) => {
      try {
        const item = (await addRoutine(title, when, category)) as Routine;
        routines((list) => [item, ...list]);
        return true;
      } catch (err) {
        fail(err);
        return false;
      }
    },
    toggleRoutine: async (id, enabled) => {
      await optimistic(() => routines((list) => list.map((r) => (r.id === id ? { ...r, enabled } : r))), snapshotRoutines(), () => setRoutine(id, enabled));
    },
    deleteRoutine: async (id) => {
      await optimistic(() => routines((list) => list.filter((r) => r.id !== id)), snapshotRoutines(), () => removeRoutine(id));
    },
    runRoutine: async (id) => {
      setRunning((prev) => [...prev.filter((x) => x !== id), id]);
      try {
        await routineRun(id);
        return true;
      } catch (err) {
        routineEnded(id);
        fail(err);
        return false;
      }
    },
  };
}
