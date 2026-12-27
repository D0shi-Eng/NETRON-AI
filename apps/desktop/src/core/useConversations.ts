/**
 * إدارة المحادثات والمشاريع: المحادثة النشطة وسطورها، المشروع المختار للمحادثة الجديدة،
 * وإضافة مشروع من مجلد (منتقٍ أصلي أو سحب وإفلات) وحذفه.
 * المخزن (`useNetron`) يستهلك هذه الطبقة ولا يعرف تفاصيلها.
 */

import { useCallback, useRef, useState } from 'react';
import { addWorkspace, conversationDelete, conversationNew, conversationOpen, conversationRename, pickFolder, removeWorkspace } from '../api';
import { messageOf } from './messageOf';
import type { Bootstrap, ChatLine, Workspace } from './types';

/** اسم المشروع الافتراضي: آخر جزء من المسار. */
export function folderName(path: string): string {
  const parts = path.replace(/[\\/]+$/, '').split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export interface ConversationControl {
  activeId: string | undefined;
  /** مشروع المحادثة النشطة أو المختار لمحادثة جديدة؛ null = بلا مشروع. */
  projectId: string | null;
  lines: ChatLine[];
  setLines: React.Dispatch<React.SetStateAction<ChatLine[]>>;
  /** يضمن وجود محادثة قبل الإرسال ويعيد معرّفها. */
  ensure: () => Promise<string>;
  adopt: (id: string, projectId: string | null) => void;
  /** هل هذه المحادثة هي المعروضة الآن؟ (تُقرأ لحظة وصول الحدث) */
  isActive: (id: string) => boolean;
  /** يعدّل سطور محادثة: المعروضة فوراً، وغيرها تُحفظ حتى تُفتح أثناء دورتها. */
  edit: (id: string, change: (lines: ChatLine[]) => ChatLine[]) => void;
  /** بداية دورة ونهايتها: سطورها الحية تُحفظ جانباً حتى تُفتح المحادثة أثناءها. */
  beginTurn: (id: string) => void;
  endTurn: (id: string) => void;
  select: (id: string) => Promise<void>;
  startNew: (projectId: string | null) => void;
  rename: (id: string, title: string) => Promise<void>;
  remove: (id: string) => Promise<void>;
  /** يختار مجلداً (أو يستخدم المسار المعطى) ويضيفه مشروعاً ويجعله مشروع المحادثة الجديدة. */
  addProject: (path?: string, title?: string) => Promise<string | null>;
  removeProject: (id: string) => Promise<void>;
}

interface Deps {
  /** تحديث خفيف لقائمة المحادثات من النواة. */
  refreshSessions: () => Promise<void>;
  setData: React.Dispatch<React.SetStateAction<Bootstrap | null>>;
  setNote: (note: string) => void;
  pickerTitle: string;
}

/** النواة تسجل الدورة الجارية أولاً بأول: المسجل منها يُستبدل بسطورها الحية بدل تكراره. */
export function withLiveTurn(stored: ChatLine[], live: ChatLine[]): ChatLine[] {
  const asked = live.find((line) => line.role === 'user');
  const start = asked ? stored.map((line) => line.role === 'user' && line.text === asked.text).lastIndexOf(true) : -1;
  return [...(start < 0 ? stored : stored.slice(0, start)), ...live];
}

export function useConversations({ refreshSessions, setData, setNote, pickerTitle }: Deps): ConversationControl {
  const [activeId, setActiveState] = useState<string>();
  // المرجع يتغير فوراً: طلبان متتاليان قبل إعادة الرسم كانا ينشئان محادثتين
  const activeRef = useRef<string | undefined>(undefined);
  const creating = useRef<Promise<string> | null>(null);
  const turns = useRef(new Map<string, ChatLine[]>());
  const setActiveId = useCallback((id: string | undefined) => {
    activeRef.current = id;
    setActiveState(id);
  }, []);
  const [projectId, setProjectId] = useState<string | null>(null);
  const [lines, setLines] = useState<ChatLine[]>([]);

  const fail = useCallback((err: unknown) => setNote(messageOf(err)), [setNote]);

  const startNew = useCallback((project: string | null) => {
    setActiveId(undefined);
    setProjectId(project);
    creating.current = null;
    setLines([]);
  }, [setActiveId]);

  const ensure = useCallback(async () => {
    if (activeRef.current) return activeRef.current;
    if (!creating.current) {
      const job = conversationNew(projectId).then((created) => {
        // بدأ المستخدم محادثة أخرى أثناء الإنشاء: لا نعيده إلى هذه
        if (creating.current === job) setActiveId(created.id);
        return created.id;
      }).finally(() => { if (creating.current === job) creating.current = null; });
      creating.current = job;
    }
    return creating.current;
  }, [projectId, setActiveId]);

  const isActive = useCallback((id: string) => activeRef.current === id, []);
  const edit = useCallback((id: string, change: (list: ChatLine[]) => ChatLine[]) => {
    const kept = turns.current.get(id);
    if (kept) turns.current.set(id, change(kept));
    if (activeRef.current === id) setLines(change);
  }, []);
  const beginTurn = useCallback((id: string) => { turns.current.set(id, []); }, []);
  const endTurn = useCallback((id: string) => { turns.current.delete(id); }, []);

  const select = useCallback(async (id: string) => {
    try {
      const detail = await conversationOpen(id);
      if (!detail) return;
      setActiveId(detail.id);
      setProjectId(detail.projectId);
      // وقت كل رسالة كما حُفظ؛ بلا وقت محفوظ لا يُعرض وقت الفتح كأنه وقتها
      const stored: ChatLine[] = detail.messages.map((m) => ({ role: m.role as ChatLine['role'], text: m.content, at: m.at ? Date.parse(m.at) || undefined : undefined }));
      setLines(withLiveTurn(stored, turns.current.get(id) ?? []));
    } catch (err) {
      fail(err);
    }
  }, [fail, setActiveId]);

  // تعديل فوري للقائمة ثم النواة في الخلفية؛ التحديث الخفيف يصحح أي اختلاف
  const rename = useCallback(async (id: string, title: string) => {
    if (!title.trim()) return;
    setData((prev) => (prev ? { ...prev, sessions: prev.sessions.map((c) => (c.id === id ? { ...c, title: title.trim() } : c)) } : prev));
    await conversationRename(id, title).catch(fail);
  }, [fail, setData]);

  const remove = useCallback(async (id: string) => {
    setData((prev) => (prev ? { ...prev, sessions: prev.sessions.filter((c) => c.id !== id) } : prev));
    if (id === activeId) startNew(projectId);
    const ok = await conversationDelete(id).catch(fail);
    if (!ok) await refreshSessions();
  }, [activeId, fail, projectId, refreshSessions, setData, startNew]);

  const addProject = useCallback(async (path?: string, title?: string) => {
    try {
      const chosen = path ?? (await pickFolder(pickerTitle));
      if (!chosen) return null;
      const project = (await addWorkspace(title?.trim() || folderName(chosen), chosen)) as Workspace;
      setData((prev) => (prev ? { ...prev, workspaces: [project, ...prev.workspaces.filter((w) => w.id !== project.id)] } : prev));
      startNew(project.id);
      return project.id;
    } catch (err) {
      fail(err);
      return null;
    }
  }, [fail, pickerTitle, setData, startNew]);

  const removeProject = useCallback(async (id: string) => {
    setData((prev) => (prev ? {
      ...prev,
      workspaces: prev.workspaces.filter((w) => w.id !== id),
      sessions: prev.sessions.map((c) => (c.projectId === id ? { ...c, projectId: null } : c)),
    } : prev));
    if (projectId === id) setProjectId(null);
    await removeWorkspace(id).catch(fail);
  }, [fail, projectId, setData]);

  const adopt = useCallback((id: string, project: string | null) => {
    setActiveId(id);
    setProjectId(project);
  }, [setActiveId]);

  return { activeId, projectId, lines, setLines, ensure, adopt, isActive, edit, beginTurn, endTurn, select, startNew, rename, remove, addProject, removeProject };
}
