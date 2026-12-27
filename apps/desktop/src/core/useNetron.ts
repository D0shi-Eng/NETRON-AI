/**
 * مخزن حالة نترون: التحميل من النواة، الحساسات، حفظ الإعدادات، المحادثة،
 * والمهام والروتينات ومساحات العمل والإيقاف الطارئ.
 * المكونات تقرأ من هنا ولا تستدعي النواة مباشرة.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  addWorkspace, bootstrap, conversationsList, emergencyStop, onAgent, onSensors, onVoiceStatus,
  memoryAdd, memoryForget, noticeDismiss, resolveApproval, saveSettings, skillSet, streamChat, turnCancel,
} from '../api';
import { t, type Lang } from '../i18n';
import { useBoard, type BoardControl } from './useBoard';
import type { NetronSettings } from '../shared';
import { useConversations, type ConversationControl } from './useConversations';
import { liveTaskLine } from './liveTaskLine';
import { messageOf } from './messageOf';
import { PendingSettings } from './pendingSettings';
import type { Approval, AuditEvent, Bootstrap, ChatLine, CliStatus, CoreMode, MemoryItem, Notice, OutgoingImage, Routine, Sample, SessionHead, Skill, TaskItem, ToolInfo, VoiceInfo, Weather, Workspace } from './types';

/** قراءة كل ثانيتين: 30 قراءة = الدقيقة المعروضة في العناوين. */
const HISTORY = 30;
const REFRESH_MS = 300;

/** حالة تجهيز التعرف على الكلام. */
export type SpeechState = 'unknown' | 'preparing' | 'ready' | 'failed';

export interface NetronStore extends BoardControl {
  data: Bootstrap | null;
  settings: NetronSettings | null;
  /** تعذّر الاتصال بالنواة (لا أخطاء العمليات العادية). */
  error: string;
  keys: string[];
  tasks: TaskItem[];
  memories: MemoryItem[];
  skills: Skill[];
  tools: ToolInfo[];
  notices: Notice[];
  dismissNotice: (notice: Notice) => void;
  runs: AuditEvent[];
  audit: AuditEvent[];
  approvals: Approval[];
  routines: Routine[];
  workspaces: Workspace[];
  sessions: SessionHead[];
  clis: CliStatus[];
  voiceInfo: VoiceInfo | null;
  sample: Sample | null;
  weather: Weather | null;
  cpuHistory: number[];
  memHistory: number[];
  netHistory: number[];
  lines: ChatLine[];
  busy: boolean;
  /** المحادثة التي يجري فيها الرد الآن. */
  busyIn: string | undefined;
  mode: CoreMode;
  speech: SpeechState;
  speechError: string;
  note: string;
  setNote: (note: string) => void;
  setMode: (mode: CoreMode) => void;
  setKeys: (keys: string[]) => void;
  reload: () => Promise<void>;
  persist: (next: NetronSettings) => void;
  /** يحفظ التعديلات المعلقة فوراً (قبل عملية تعتمد على الإعدادات الجديدة). */
  flushSettings: () => Promise<void>;
  ask: (message: string, onAnswer?: (text: string) => Promise<void>, voice?: boolean, images?: OutgoingImage[]) => Promise<void>;
  /** يوقف الرد الجاري. */
  stopTurn: () => void;
  /** يضيف سطراً محلياً للمحادثة (مثل صورة أُرسلت للجلسة الحية). */
  pushLine: (line: ChatLine) => void;
  /** المحادثات والمشاريع (القائمة الجانبية والمحادثة النشطة). */
  chat: ConversationControl;
  createWorkspace: (name: string, path: string) => Promise<boolean>;
  /** يضيف ذكرى (عامة أو لمشروع) ويحذفها، بتحديث فوري. */
  addMemory: (content: string, projectId: string | null) => Promise<boolean>;
  forgetMemory: (id: string) => Promise<void>;
  /** يفعّل مهارة أو يلغيها (null) فوراً في الواجهة. */
  setSkill: (name: string | null) => Promise<void>;
  decide: (id: string, allow: boolean) => void;
  /** يوقف كل عمل جارٍ في النواة. يعيد عدد ما أُوقف، أو null إن فشل الطلب. */
  stopAll: () => Promise<number | null>;
}

/** يضيف قيمة إلى سلسلة زمنية محدودة الطول. */
function push(series: number[], value: number): number[] {
  return [...series.slice(-(HISTORY - 1)), value];
}


/**
 * الموافقات بعد إعادة التحميل: قائمة النواة هي الأصل، ويُحفظ ما وصل حدثُه أثناء التحميل،
 * ولا يعود ما قرر فيه المستخدم أو انتهت مهلته.
 */
export function mergeApprovals(fresh: Approval[], shown: Approval[], arrived: ReadonlyMap<string, number>, since: number, closed: ReadonlySet<string>): Approval[] {
  const known = new Set(fresh.map((a) => a.id));
  const late = shown.filter((a) => !known.has(a.id) && (arrived.get(a.id) ?? 0) >= since);
  return [...fresh, ...late].filter((a) => !closed.has(a.id));
}

export function useNetron(): NetronStore {
  const [data, setData] = useState<Bootstrap | null>(null);
  const [error, setError] = useState('');
  const [note, setNote] = useState('');
  const [cpuHistory, setCpu] = useState<number[]>([]);
  const [memHistory, setMem] = useState<number[]>([]);
  const [netHistory, setNet] = useState<number[]>([]);
  const [busy, setBusy] = useState(false);
  const [busyIn, setBusyIn] = useState<string>();
  const [mode, setMode] = useState<CoreMode>('idle');
  const [speech, setSpeech] = useState<SpeechState>('unknown');
  const [speechError, setSpeechError] = useState('');
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(new Set());

  // آخر حالة معروفة: للقطات التراجع في التحديث الفوري
  const dataRef = useRef<Bootstrap | null>(null);
  dataRef.current = data;
  const langOf = useCallback((): Lang => (dataRef.current?.settings.general.language === 'ar' ? 'ar' : 'en'), []);
  const board = useBoard(setData, setNote, dataRef);
  const { applyTask, routineEnded } = board;

  const patch = useCallback((part: Partial<Bootstrap>) => {
    setData((prev) => (prev ? { ...prev, ...part } : prev));
  }, []);

  const saver = useMemo(() => new PendingSettings<NetronSettings>({
    save: saveSettings,
    onRejected: (saved, reason) => {
      if (saved) patch({ settings: saved });
      setNote(messageOf(reason));
    },
  }), [patch]);

  /** وقت وصول كل بطاقة موافقة، وما أُغلق منها. */
  const arrived = useRef(new Map<string, number>());
  const closed = useRef(new Set<string>());
  const showApproval = useCallback((approval: Approval) => {
    if (!approval.id) return;
    arrived.current.set(approval.id, Date.now());
    // «blocked» إعلام متكرر بالمعرف نفسه: كل واحد جديد
    closed.current.delete(approval.id);
    setData((prev) => (prev ? { ...prev, approvals: [...prev.approvals.filter((a) => a.id !== approval.id), approval] } : prev));
  }, []);
  const closeApproval = useCallback((id: string) => {
    closed.current.add(id);
    setData((prev) => (prev ? { ...prev, approvals: prev.approvals.filter((a) => a.id !== id) } : prev));
  }, []);

  const applySpeech = useCallback((status: { state: string; error?: string }) => {
    setSpeech(status.state as SpeechState);
    setSpeechError(status.error || '');
  }, []);

  const loads = useRef(0);
  const reload = useCallback(async () => {
    const mine = ++loads.current;
    const since = Date.now();
    const mark = saver.mark();
    try {
      const fresh = await bootstrap<Bootstrap>();
      // تحميل أحدث بدأ بعد هذا: نتيجته أصح
      if (mine !== loads.current) return;
      const settings = saver.receive(fresh.settings, mark);
      setData((prev) => ({ ...fresh, settings, approvals: mergeApprovals(fresh.approvals ?? [], prev?.approvals ?? [], arrived.current, since, closed.current) }));
      if (fresh.voice?.whisperBin && fresh.voice?.whisperModel) applySpeech({ state: 'ready' });
      else if (fresh.speech?.state) applySpeech(fresh.speech);
      setError('');
    } catch (err) {
      setError(messageOf(err));
    }
  }, [applySpeech, saver]);

  // فحص أدوات سطر الأوامر يكتمل بعد أول تحميل: يُعاد التحميل حتى يجهز
  const clisReady = data?.clisReady !== false;
  useEffect(() => {
    if (clisReady) return undefined;
    const timer = window.setInterval(() => void reload(), 3_000);
    return () => window.clearInterval(timer);
  }, [clisReady, reload]);

  // تحديثات متقاربة (نهاية دورة + «changed») = تحميل واحد
  const refreshTimer = useRef(0);
  const refresh = useCallback(() => {
    window.clearTimeout(refreshTimer.current);
    refreshTimer.current = window.setTimeout(() => void reload(), REFRESH_MS);
  }, [reload]);

  useEffect(() => {
    void reload();
    const stops: (() => void)[] = [];
    let alive = true;
    const keep = (fn: () => void) => { if (alive) stops.push(fn); else fn(); };
    void onSensors((payload) => {
      const next = payload as { sample?: Sample; weather?: Weather | null };
      if (next.sample) {
        const sample = next.sample;
        setCpu((prev) => push(prev, sample.cpuPercent));
        setMem((prev) => push(prev, sample.memPercent));
        setNet((prev) => push(prev, (sample.netRxBytes + sample.netTxBytes) / 1024));
        patch({ sample });
      }
      if (next.weather) patch({ weather: next.weather });
    }).then(keep);
    void onVoiceStatus((status) => {
      applySpeech(status);
      if (status.state === 'ready') refresh();
    }).then(keep);
    // أحداث العمل الخلفي: موافقات المهام والروتينات، تغيّر حالة مهمة، نتيجة روتين، أخطاء
    void onAgent((event) => {
      if (event.type === 'approval') showApproval(event as unknown as Approval);
      // انتهت مهلة البطاقة في النواة: تُزال فلا يضغط المستخدم «سماح» على طلب مات
      if (event.type === 'approval_expired' && typeof event.id === 'string') closeApproval(event.id);
      if (event.type === 'changed') refresh();
      if (event.type === 'task' && event.task) {
        applyTask(event.task as TaskItem);
        refresh();
      }
      if (event.type === 'routine') {
        const title = String(event.title ?? dataRef.current?.routines.find((r) => r.id === event.id)?.title ?? '');
        setNote(`${title} — ${String(event.text ?? '').slice(0, 160)}`);
        routineEnded(String(event.id));
        refresh();
      }
      if (event.type === 'error') {
        setNote(String(event.message ?? 'error'));
        // المهمة أو الروتين لم يبدأ: الحالة الفورية تُصحَّح من النواة
        if (typeof event.id === 'string') {
          routineEnded(event.id);
          refresh();
        }
      }
    }).then(keep);
    // الإغلاق أو إعادة التحميل أثناء مهلة الحفظ: يُحفظ التعديل بدل ضياعه
    const flush = () => void saver.flush();
    window.addEventListener('pagehide', flush);
    window.addEventListener('blur', flush);
    return () => {
      alive = false;
      stops.forEach((stop) => stop());
      window.removeEventListener('pagehide', flush);
      window.removeEventListener('blur', flush);
    };
  }, [applySpeech, applyTask, closeApproval, patch, refresh, reload, routineEnded, saver, showApproval]);

  const persist = useCallback((next: NetronSettings) => {
    patch({ settings: next });
    saver.queue(next);
  }, [patch, saver]);

  const pickerTitle = t(langOf(), 'pickProject');
  // تحديث خفيف بعد تعديل المحادثات/المشاريع بدل إعادة تحميل كل شيء
  const refreshSessions = useCallback(async () => {
    const sessions = await conversationsList().catch(() => null);
    if (sessions) patch({ sessions });
  }, [patch]);
  const chat = useConversations({ refreshSessions, setData, setNote, pickerTitle });
  const { setLines, ensure, adopt, isActive, edit, beginTurn, endTurn } = chat;

  useEffect(() => {
    let stop: (() => void) | undefined;
    let alive = true;
    void onAgent((event) => {
      // Gemini Live: المحادثة التي يسجل فيها + ما سمعه وما قاله يظهر في المحادثة والرئيسية
      if (event.type !== 'live') return;
      const kind = String(event.kind);
      if (kind === 'session' && typeof event.sessionId === 'string') {
        // محادثة جديدة أنشأتها النواة (لم تكن محادثة مفتوحة): نعرضها فارغة؛ المفتوحة تبقى كما هي
        if (!isActive(event.sessionId)) {
          adopt(event.sessionId, null);
          setLines([]);
        }
        void refreshSessions();
      }
      if ((kind === 'heard' || kind === 'said') && typeof event.text === 'string' && event.text.trim()) {
        const role: ChatLine['role'] = kind === 'heard' ? 'user' : 'assistant';
        const text = event.text.trim();
        setLines((prev) => {
          const last = prev.at(-1);
          // جمل متتالية من المتحدث نفسه = رسالة واحدة (كما تحفظها النواة)
          if (last && last.role === role) return [...prev.slice(0, -1), { ...last, text: `${last.text} ${text}` }];
          return [...prev, { role, text, at: Date.now(), model: role === 'assistant' ? 'Gemini Live' : undefined }];
        });
      }
      // النتيجة الحقيقية للمهمة (أو تصحيح اختلاق) كسطر مستقل من NETRON نفسه
      const outcome = liveTaskLine(event, langOf());
      if (outcome) setLines((prev) => [...prev, { role: 'assistant', text: outcome, at: Date.now(), model: 'NETRON' }]);
      if (kind === 'ended') refresh();
    }).then((fn) => { if (alive) stop = fn; else fn(); });
    return () => { alive = false; stop?.(); };
  }, [adopt, isActive, langOf, refresh, refreshSessions, setLines]);

  // الطلبات تُصفّ بالترتيب بدل إسقاطها بصمت عند الانشغال (كان أمر صوتي أثناء رد مكتوب يضيع)
  const queue = useRef<Promise<void>>(Promise.resolve());
  /** يزيد عند الإيقاف الطارئ: ما في الصف قبله لا يبدأ. */
  const epoch = useRef(0);
  const turn = useRef<string | null>(null);
  const askNow = useCallback(async (message: string, onAnswer?: (text: string) => Promise<void>, voice = false, images: OutgoingImage[] = []) => {
    const typed = message.trim();
    if (!typed && images.length === 0) return;
    // صورة بلا نص: سؤال افتراضي بلغة الواجهة
    const text = typed || t(langOf(), 'askAboutImage');
    setBusy(true);
    setMode('thinking');
    let answer = '';
    let stopped = false;
    let by = '';
    let own = '';
    try {
      own = await ensure();
      setBusyIn(own);
      beginTurn(own);
      const add = (line: Omit<ChatLine, 'at'>) => edit(own, (prev) => [...prev, { ...line, at: Date.now() }]);
      add({ role: 'user', text, images: images.length ? images.map((i) => i.preview) : undefined });
      await streamChat(text, own, (event) => {
        // النواة قد تنشئ محادثة بديلة إن حُذفت؛ لا نعيد المستخدم إليها إن انتقل لغيرها
        if (event.type === 'session' && typeof event.sessionId === 'string' && isActive(own)) adopt(event.sessionId, typeof event.projectId === 'string' ? event.projectId : null);
        // من يكتب الرد فعلاً (يظهر على الرسالة)
        if (event.type === 'route') by = `${String(event.providerId)} · ${String(event.model)}`;
        // عامل في السرب أُنشئ أو تغيرت حالته (spawned/running/completed/failed/stopped)
        if (event.type === 'swarm' && event.status !== 'running') add({ role: 'tool', text: `swarm · ${String(event.id)} ${String(event.label)} · ${String(event.status)}` });
        if (event.type === 'tool-start') add({ role: 'tool', text: String(event.name) });
        if (event.type === 'text' && typeof event.text === 'string') {
          answer = event.text;
          edit(own, (prev) => {
            const line: ChatLine = { role: 'assistant', text: answer, at: Date.now(), model: by || undefined };
            return prev.at(-1)?.role === 'assistant' ? [...prev.slice(0, -1), line] : [...prev, line];
          });
        }
        if (event.type === 'approval') showApproval(event as unknown as Approval);
        if (event.type === 'approval_expired' && typeof event.id === 'string') closeApproval(event.id);
        if (event.type === 'changed') refresh();
        if (event.type === 'stopped') {
          stopped = true;
          add({ role: 'info', text: t(langOf(), 'turnStopped') });
        }
        if (event.type === 'error') setNote(String(event.message || 'error'));
        if (event.type === 'fallback') {
          const lang = langOf();
          const used = String(event.used) === 'reflex' ? t(lang, 'fallbackNone') : `${String(event.used)} · ${String(event.model)}`;
          setNote(t(lang, 'fallbackNote', { wanted: String(event.wanted), used }));
        }
      }, voice, images.map(({ mime, data }) => ({ mime, data })), (id) => { turn.current = id; });
      turn.current = null;
      if (answer && onAnswer && !stopped) await onAnswer(answer);
      else setMode('idle');
    } catch (err) {
      setNote(messageOf(err));
      setMode('idle');
    } finally {
      turn.current = null;
      if (own) endTurn(own);
      setBusy(false);
      setBusyIn(undefined);
      refresh();
    }
  }, [adopt, beginTurn, closeApproval, edit, endTurn, ensure, isActive, langOf, refresh, showApproval]);

  const askRef = useRef(askNow);
  askRef.current = askNow;
  const ask = useCallback((message: string, onAnswer?: (text: string) => Promise<void>, voice?: boolean, images?: OutgoingImage[]) => {
    const mine = epoch.current;
    const next = queue.current.then(() => (mine === epoch.current ? askRef.current(message, onAnswer, voice, images) : undefined));
    queue.current = next.catch(() => undefined);
    return next;
  }, []);

  const stopTurn = useCallback(() => {
    if (turn.current) void turnCancel(turn.current).catch((err) => setNote(messageOf(err)));
  }, []);

  /** لا يُعاد التحميل عند الفشل: لم يتغير شيء في النواة. */
  const attempt = useCallback(async (job: () => Promise<unknown>) => {
    try {
      await job();
      refresh();
      return true;
    } catch (err) {
      setNote(messageOf(err));
      return false;
    }
  }, [refresh]);

  const notices = useMemo(() => (data?.notices ?? []).filter((n) => !dismissed.has(n.id)), [data?.notices, dismissed]);

  return {
    data,
    settings: data?.settings ?? null,
    error,
    keys: data?.keys ?? [],
    tasks: data?.tasks ?? [],
    memories: data?.memories ?? [],
    skills: data?.skills ?? [],
    tools: data?.tools ?? [],
    notices,
    dismissNotice: (notice) => {
      setDismissed((prev) => new Set(prev).add(notice.id));
      void noticeDismiss(notice.id).catch((err) => setNote(messageOf(err)));
    },
    runs: data?.runs ?? [],
    audit: data?.audit ?? [],
    approvals: data?.approvals ?? [],
    routines: data?.routines ?? [],
    workspaces: data?.workspaces ?? [],
    sessions: data?.sessions ?? [],
    clis: data?.clis ?? [],
    voiceInfo: data?.voice ?? null,
    sample: data?.sample ?? null,
    weather: data?.weather ?? null,
    cpuHistory,
    memHistory,
    netHistory,
    lines: chat.lines,
    busy,
    busyIn,
    mode,
    speech,
    speechError,
    note,
    setNote,
    setMode,
    setKeys: (keys) => patch({ keys }),
    reload,
    persist,
    flushSettings: () => saver.flush(),
    ask,
    stopTurn,
    pushLine: (line: ChatLine) => setLines((prev) => [...prev, line]),
    chat,
    ...board,
    createWorkspace: (name, path) => attempt(() => addWorkspace(name, path)),
    addMemory: async (content, projectId) => {
      try {
        const node = await memoryAdd(content, projectId);
        const rest = (dataRef.current?.memories ?? []).filter((m) => m.id !== node.id);
        patch({ memories: [node, ...rest] });
        return true;
      } catch (err) {
        setNote(messageOf(err));
        return false;
      }
    },
    forgetMemory: async (id) => {
      const before = dataRef.current?.memories ?? [];
      patch({ memories: before.filter((m) => m.id !== id) });
      try {
        await memoryForget(id);
      } catch (err) {
        patch({ memories: before });
        setNote(messageOf(err));
      }
    },
    setSkill: async (name) => {
      const before = dataRef.current?.skills ?? [];
      patch({ skills: before.map((s) => ({ ...s, active: s.name === name })) });
      try {
        patch({ skills: await skillSet(name) });
      } catch (err) {
        patch({ skills: before });
        setNote(messageOf(err));
      }
    },
    decide: (id, allow) => {
      const card = dataRef.current?.approvals.find((a) => a.id === id);
      closeApproval(id);
      // «blocked» إعلام برفض تم: لا شيء ينتظر في النواة
      if (id === 'blocked') return;
      resolveApproval(id, allow)
        .then((waiting) => { if (!waiting) setNote(t(langOf(), 'approvalGone')); })
        .catch((err) => {
          // لم يصل القرار: البطاقة تعود فالطلب ما زال ينتظر
          if (card) showApproval(card);
          setNote(messageOf(err));
        });
    },
    stopAll: async () => {
      epoch.current += 1;
      try {
        const count = await emergencyStop();
        setMode('idle');
        await reload();
        return count;
      } catch (err) {
        setNote(messageOf(err));
        return null;
      }
    },
  };
}
