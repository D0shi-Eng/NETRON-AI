/**
 * أنواع المجال التي تتبادلها الواجهة مع نواة نترون.
 * وحدة أنواع فقط: لا منطق ولا اعتماد على تاوري.
 */

import type { NetronSettings } from '../shared';
import type { ConversationHead } from '../api';

export interface ChatLine {
  /** info = سطر حالة من التطبيق نفسه (مثل «أُوقف»). */
  role: 'user' | 'assistant' | 'tool' | 'info';
  text: string;
  /** وقت الرسالة؛ غائب إن لم يُحفظ وقتها. */
  at?: number;
  /** من كتب هذا الرد فعلاً: «المزوّد · النموذج» (من حدث route في النواة). */
  model?: string;
  /** معاينات الصور المرفقة (data URL) — للعرض فقط، لا تُحفظ. */
  images?: string[];
}

/** صورة مرسلة للنواة مع معاينتها. */
export interface OutgoingImage { mime: string; data: string; preview: string }
export type TaskStatus = 'todo' | 'doing' | 'blocked' | 'done';
export interface TaskItem {
  id: string;
  title: string;
  done: boolean;
  status?: string;
  priority?: string;
  createdAt?: string;
  /** مشروع التنفيذ. */
  projectId?: string | null;
  /** تقرير الوكيل الحقيقي بعد التنفيذ. */
  result?: string;
  conversationId?: string | null;
  startedAt?: string | null;
  finishedAt?: string | null;
}
export interface MemoryItem { id: string; content: string; tags?: string[]; scope?: string; strength?: number; /** user | agent */ source?: string }
export interface Notice { id: string; title: string; body: string }
export interface Sample { cpuPercent: number; memPercent: number; diskPercent?: number; uptimeSecs?: number; netRxBytes: number; netTxBytes: number; hostname?: string; platform?: string }
export interface Weather { temperature: number; summary: string; place: string }
export interface Playing { title: string; artist: string; status: string }
export interface Approval { id: string; summary: string; detail: string; risk: string; tool?: string; sessionId?: string }
export interface Skill { name: string; description: string; active: boolean }
export interface ModelInfo { id: string; label: string }
export interface DetectedProvider { id: string; models: ModelInfo[] }
export interface CliStatus { name: string; installed: boolean; detail: string }
export interface AuditEvent { id: string; at: string; kind: string; title: string; detail: string }
export interface Routine { id: string; title: string; when: string; enabled: boolean; category: string; lastRun?: string | null }
export interface Workspace { id: string; name: string; path: string; exists: boolean; branch: string; dirty: number | null; note: string }
export type { ConversationHead as SessionHead } from '../api';
export interface ToolInfo { name: string; description: string }
export interface VoiceInfo { edge: string; whisperBin: boolean; whisperModel: boolean; whisperDetail: string; microphones: string[]; sapi: boolean }
export interface AccountInfo { summary: string; limitation: string | null; reported: { label: string; value: string }[] | null }

export interface Bootstrap {
  settings: NetronSettings;
  keys: string[];
  tasks: TaskItem[];
  memories: MemoryItem[];
  skills: Skill[];
  /** ملفات SKILL.md المرفوضة وسببها. */
  skillErrors?: { path: string; reason: string }[];
  notices: Notice[];
  runs: AuditEvent[];
  approvals: Approval[];
  weather: Weather | null;
  sample: Sample | null;
  playing: Playing | null;
  youtube: { url: string; title: string } | null;
  routines: Routine[];
  workspaces: Workspace[];
  audit: AuditEvent[];
  sessions: ConversationHead[];
  clis: CliStatus[];
  /** false = فحص الأدوات لم يكتمل بعد. */
  clisReady?: boolean;
  tools: ToolInfo[];
  voice: VoiceInfo;
  version?: string;
  /** آخر حالة لتجهيز التعرف على الكلام. */
  speech?: { state: string; error?: string } | null;
  /** سبب عدم تسجيل الاختصار العام، إن فشل. */
  hotkeyError?: string | null;
  /** التشغيل مع النظام كما هو مسجَّل في النظام فعلاً. */
  autostart?: boolean;
}

/** حالة المساعد المعروضة في النواة المرئية. */
export type CoreMode = 'idle' | 'listening' | 'thinking' | 'speaking';

/** معرّفات صفحات التطبيق. */
export type ViewId = 'command' | 'chat' | 'tasks' | 'routines' | 'agents' | 'models' | 'memory' | 'workspaces' | 'voice' | 'system' | 'activity' | 'extensions' | 'settings';
