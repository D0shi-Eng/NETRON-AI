/**
 * جسر النافذة. الأوامر تذهب إلى نواة رست عبر تاوري، لا إلى خادم محلي.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { NetronSettings } from './shared';

export async function bootstrap<T>(): Promise<T> {
  return invoke<T>('bootstrap');
}

export async function saveSettings(settings: NetronSettings): Promise<NetronSettings> {
  return invoke<NetronSettings>('save_settings', { settings });
}

/** معرّف فريد لكل طلب محادثة. */
function requestId(): string {
  return typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : `req-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

/** هل الحدث يخص هذا الطلب؟ أحداث طلبات أخرى (صوت، تيليجرام، محادثة ثانية) تُتجاهل. */
export function belongsTo(payload: Record<string, unknown>, id: string): boolean {
  return payload.requestId === id;
}

export async function streamChat(
  message: string,
  sessionId: string | undefined,
  onEvent: (event: Record<string, unknown>) => void,
  /** طلب صوتي: ينفذه عقل نترون المختار في صفحة الصوت. */
  voice = false,
  /** صور مرفقة (base64 بلا بادئة) يراها النموذج مع الرسالة. */
  images: ImageInput[] = [],
  /** معرّف الطلب فور إنشائه: به يُوقف الرد (turnCancel). */
  onId: (id: string) => void = () => undefined,
): Promise<void> {
  const id = requestId();
  onId(id);
  let received = 0;
  const unlisten: UnlistenFn = await listen<Record<string, unknown>>('chat', (event) => {
    if (!belongsTo(event.payload, id)) return;
    received += 1;
    onEvent(event.payload);
  });
  try {
    await invoke('chat_send', { message, sessionId, requestId: id, voice, images: images.length ? images : null });
  } finally {
    unlisten();
    if (received === 0) {
      onEvent({ type: 'error', message: 'No events from the assistant.' });
    }
  }
}

/** يوقف رداً جارياً؛ ينتهي الطلب بحدث «stopped». */
export function turnCancel(id: string): Promise<boolean> {
  return invoke('turn_cancel', { requestId: id });
}

/** مقطع صوت من النواة (base64) → عنصر Audio جاهز؛ يحرر الرابط عند الانتهاء. المسار الوحيد للتحويل. */
function toAudio(result: { mime: string; audioBase64: string }): HTMLAudioElement {
  const bytes = Uint8Array.from(atob(result.audioBase64), (c) => c.charCodeAt(0));
  const url = URL.createObjectURL(new Blob([bytes], { type: result.mime }));
  const audio = new Audio(url);
  // addEventListener لا onended: من يشغّل المقطع يضبط onended فكان الرابط لا يُحرَّر أبداً
  audio.addEventListener('ended', () => URL.revokeObjectURL(url));
  audio.addEventListener('error', () => URL.revokeObjectURL(url));
  return audio;
}

export async function speak(text: string, language?: string): Promise<HTMLAudioElement | null> {
  const result = await invoke<{ mime?: string; audioBase64?: string; system?: boolean }>('speak', { text, language });
  if (result.system) return null;
  if (!result.audioBase64 || !result.mime) return null;
  return toAudio({ mime: result.mime, audioBase64: result.audioBase64 });
}

export function onSensors(handler: (data: Record<string, unknown>) => void): Promise<UnlistenFn> {
  return listen<Record<string, unknown>>('sensors', (event) => handler(event.payload));
}

/** الاختصار العام ضُغط. */
export function onWake(handler: () => void): Promise<UnlistenFn> {
  return listen('wake', () => handler());
}

export function addTask(title: string): Promise<{ id: string; title: string; done: boolean }> {
  return invoke('tasks_add', { title });
}

export function setTask(id: string, done: boolean): Promise<unknown> {
  return invoke('tasks_set', { id, done });
}

export function resolveApproval(id: string, allow: boolean): Promise<boolean> {
  return invoke('approval_resolve', { id, allow });
}

export function detectProviders(): Promise<{ id: string; models: { id: string; label: string }[] }[]> {
  return invoke('providers_detect');
}

export function providerModels(provider: string): Promise<{ id: string; label: string }[]> {
  return invoke('provider_models', { provider });
}

/** فحص نموذج بكلمة واحدة دون حفظ شيء. */
export function probeModel(provider: string, model: string): Promise<{ ok: boolean; ms?: number; text: string }> {
  return invoke('probe_model', { provider, model });
}

export function providerAccount(provider: string): Promise<{ summary: string; limitation: string | null; reported: { label: string; value: string }[] | null }> {
  return invoke('provider_account', { provider });
}

export function saveKey(account: string, value: string): Promise<void> {
  return invoke('key_set', { account, value });
}

export function deleteKey(account: string): Promise<void> {
  return invoke('key_delete', { account });
}

export function testTelegram(): Promise<{ ok: boolean; username?: string | null; detail?: string }> {
  return invoke('telegram_test');
}

export function setAutostart(enabled: boolean): Promise<void> {
  return invoke('set_autostart', { enabled });
}

export function listenOnce(maxSecs = 8): Promise<{ transcript: string; command?: string; heard: boolean; wake: boolean; clap: boolean; device: string; error: string; energies: number[] }> {
  return invoke('listen_once', { maxSecs });
}

export function installWhisper(): Promise<{ detail: string }> {
  return invoke('whisper_install');
}

export function moveTask(id: string, status: string): Promise<unknown> {
  return invoke('tasks_move', { id, status });
}

export function addRoutine(title: string, when: string, category: string): Promise<unknown> {
  return invoke('routine_add', { title, when, category });
}

export function setRoutine(id: string, enabled: boolean): Promise<unknown> {
  return invoke('routine_set', { id, enabled });
}

export function removeRoutine(id: string): Promise<boolean> {
  return invoke('routine_remove', { id });
}

export function addWorkspace(name: string, path: string): Promise<unknown> {
  return invoke('workspace_add', { name, path });
}

export function removeWorkspace(id: string): Promise<boolean> {
  return invoke('workspace_remove', { id });
}

export function noticeDismiss(id: string): Promise<boolean> {
  return invoke('notice_dismiss', { id });
}

export function emergencyStop(): Promise<number> {
  return invoke('emergency_stop');
}

/** حالة تجهيز التعرف على الكلام (تنزيل الهمس عند أول تشغيل). */
export function onVoiceStatus(handler: (data: { state: string; error?: string }) => void): Promise<UnlistenFn> {
  return listen<{ state: string; error?: string }>('voice-status', (event) => handler(event.payload));
}

export interface GalleryVoice { id: string; locale: string; gender: string; label: string; multilingual: boolean }

/** معرض الأصوات: أصوات إيدج العصبية المختارة وأسماء أصوات OpenAI. */
export function voiceGallery(): Promise<{ edge: GalleryVoice[]; openai: string[] }> {
  return invoke('voice_gallery');
}

/** يعاين صوتاً محدداً ويعيد مقطعاً جاهزاً للتشغيل. */
export async function previewVoice(engine: 'edge' | 'openai' | 'elevenlabs', voice: string, text: string): Promise<HTMLAudioElement> {
  return toAudio(await invoke<{ mime: string; audioBase64: string }>('voice_preview', { engine, voice, text }));
}

/* ------------------------------------------------ المحادثات والمشاريع */

export interface ConversationHead { id: string; title: string; projectId: string | null; count: number; updatedAt: string }
export interface ConversationDetail { id: string; title: string; projectId: string | null; messages: { role: string; content: string; at?: string }[] }

export function conversationsList(): Promise<ConversationHead[]> {
  return invoke('conversations_list');
}

export function conversationNew(projectId: string | null, title = ''): Promise<ConversationHead> {
  return invoke('conversation_new', { projectId, title });
}

export function conversationOpen(id: string): Promise<ConversationDetail | null> {
  return invoke('conversation_open', { id });
}

export function conversationRename(id: string, title: string): Promise<boolean> {
  return invoke('conversation_rename', { id, title });
}

export function conversationDelete(id: string): Promise<boolean> {
  return invoke('conversation_delete', { id });
}

/** منتقي المجلدات الأصلي؛ null عند الإلغاء. */
export function pickFolder(title: string): Promise<string | null> {
  return invoke('pick_folder', { title });
}

/** يضيف ذكرى يدوياً: عامة (null) أو لمشروع. */
export function memoryAdd(content: string, projectId: string | null): Promise<{ id: string; content: string; tags: string[]; scope: string }> {
  return invoke('memory_add', { content, projectId });
}

export function memoryForget(id: string): Promise<boolean> {
  return invoke('memory_forget', { id });
}

/** يفعّل مهارة أو يلغي المفعّلة (null)؛ يعيد المهارات بحالتها. */
export function skillSet(name: string | null): Promise<{ name: string; description: string; active: boolean }[]> {
  return invoke('skill_set', { name });
}

/* ------------------------------------------------ المهام المنفَّذة والروتينات */

export function tasksRemove(id: string): Promise<boolean> {
  return invoke('tasks_remove', { id });
}

export function tasksProject(id: string, projectId: string | null): Promise<unknown> {
  return invoke('tasks_project', { id, projectId });
}

/** يبدأ التنفيذ في الخلفية؛ التقدم على قناة "agent". */
export function tasksRun(id: string): Promise<void> {
  return invoke('tasks_run', { id });
}

/** يوقف مهمة جارية؛ حالتها تصل على قناة "agent". */
export function taskCancel(id: string): Promise<boolean> {
  return invoke('task_cancel', { id });
}

export function routineRun(id: string): Promise<void> {
  return invoke('routine_run', { id });
}

/** أحداث العمل الخلفي: موافقات، تغيّر مهمة، روتين، صوت حي، أخطاء. */
export function onAgent(handler: (event: Record<string, unknown>) => void): Promise<UnlistenFn> {
  return listen<Record<string, unknown>>('agent', (event) => handler(event.payload));
}

/** ظهور النافذة: false عند التصغير أو الإخفاء إلى الصينية. */
export function onWindowVisible(handler: (visible: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>('window-visible', (event) => handler(event.payload));
}

/* ------------------------------------------------ الصوت */

/** «تجربة الصوت» بلغة الصوت المختارة ومحركها. */
export async function voiceTest(): Promise<HTMLAudioElement> {
  return toAudio(await invoke<{ mime: string; audioBase64: string }>('voice_test'));
}

export interface ElevenVoice { voiceId: string; name: string; category: string; description: string; previewUrl: string }

export function elevenVoices(): Promise<ElevenVoice[]> {
  return invoke('eleven_voices');
}

/** يبدأ Gemini Live؛ `opening` أمر قيل بعد «يا نيترون» يُرسل فور الاتصال. */
export function liveStart(opening?: string, session?: string): Promise<void> {
  return invoke('live_start', { opening: opening?.trim() || null, session: session || null });
}

export function liveStop(): Promise<boolean> {
  return invoke('live_stop');
}

export function liveStatus(): Promise<boolean> {
  return invoke('live_status');
}

export interface ImageInput { mime: string; data: string }

/** يرسل صورة إلى جلسة Gemini Live الجارية (يراها صوتياً، وتراها المهام المفوَّضة). */
export function liveShareImage(image: ImageInput, caption?: string): Promise<void> {
  return invoke('live_share_image', { image, caption: caption?.trim() || null });
}

/** يشغّل/يوقف بث الشاشة لـ Gemini Live. */
export function liveScreen(on: boolean): Promise<boolean> {
  return invoke('live_screen', { on });
}

export function liveScreenStatus(): Promise<boolean> {
  return invoke('live_screen_status');
}

/** يقرأ ملف صورة أُفلت على النافذة. */
export function imageFile(path: string): Promise<ImageInput> {
  return invoke('image_file', { path });
}

/* ------------------------------------------------ البريد (الإضافات) */

export interface EmailAccount {
  id: string;
  kind: 'imap' | 'microsoft';
  address: string;
  host: string;
  port: number;
  clientId: string;
}

export interface DeviceCode {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  message: string;
  interval: number;
  expiresIn: number;
}

export const emailAccounts = () => invoke<EmailAccount[]>('email_accounts');
export const emailAddImap = (address: string, host: string, port: number, password: string) => invoke<EmailAccount>('email_add_imap', { address, host, port, password });
export const emailMsStart = (clientId: string) => invoke<DeviceCode>('email_ms_start', { clientId });
export const emailMsFinish = (clientId: string, code: DeviceCode) => invoke<EmailAccount>('email_ms_finish', { clientId, code });
export const emailRemove = (id: string) => invoke<void>('email_remove', { id });
export const emailTest = (id: string) => invoke<{ subject: string; from: string; date: string }[]>('email_test', { id });

/* ------------------------------------------------ خوادم MCP (الإضافات) */

export interface McpServer {
  id: string;
  name: string;
  transport: 'http' | 'stdio';
  url: string;
  command: string;
  args: string[];
  auth: 'oauth' | 'bearer' | 'none';
  tools: { name: string; description: string; readOnly: boolean; destructive: boolean }[];
  connectedAt: string;
}

export const mcpList = () => invoke<McpServer[]>('mcp_list');
/** يربط خادماً بعيداً؛ إن احتاج دخولاً تُفتح صفحة الخدمة في المتصفح وينتظر حتى 5 دقائق. */
export const mcpConnect = (id: string, name: string, url: string, apiKey?: string) => invoke<McpServer>('mcp_connect', { id, name, url, apiKey: apiKey || null });
export const mcpConnectStdio = (id: string, name: string, command: string, args: string[]) => invoke<McpServer>('mcp_connect_stdio', { id, name, command, args });
export const mcpRemove = (id: string) => invoke<void>('mcp_remove', { id });
export const mcpRefresh = (id: string) => invoke<number>('mcp_refresh', { id });

/* ------------------------------------------------ الاستماع الحي الدائم */

/** أحداث الاستماع الدائم من النواة: wake | command | clap | error. */
export function onHearing(handler: (event: Record<string, unknown>) => void): Promise<UnlistenFn> {
  return listen<Record<string, unknown>>('hearing', (event) => handler(event.payload));
}

export const handsFreeMute = (on: boolean) => invoke<void>('hands_free_mute', { on });
export const handsFreeAttend = (seconds: number) => invoke<void>('hands_free_attend', { seconds });
