/**
 * محاكي نواة للتطوير فقط (vite dev داخل متصفح عادي). لا يدخل في بناء الإنتاج.
 * يستخدم mockIPC الرسمي من تاوري حتى تمر الواجهة بنفس مسار الأوامر الحقيقي.
 * يعتمد على الإعدادات الافتراضية فقط، ولا يقرأ أي بيانات من جهاز المستخدم.
 */

import { emit } from '@tauri-apps/api/event';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { defaultSettings, mergeSettings } from '../shared';

/** بيانات عرض تحل محل بيانات المحاكاة (لقطات الشاشة): تُضبط قبل تحميل الصفحة. */
interface Demo {
  bootstrap?: Record<string, unknown>;
  models?: Record<string, { id: string; label: string }[]>;
  detected?: string[];
  conversations?: { id: string; title: string; projectId: string | null; messages: { role: string; content: string; at?: string }[]; updatedAt: string }[];
}

export function installMockCore(): void {
  const demo = (window as unknown as { __NETRON_DEMO__?: Demo }).__NETRON_DEMO__ ?? {};
  let settings = defaultSettings();
  // مفاتيح محفوظة فعلاً في المحاكاة (كالنواة: تُقرأ بعد الحفظ)
  const keys = new Set<string>();
  let liveOn = false;
  // الطلبات الجارية: إيقافها يلغي أحداثها الباقية كما في النواة
  const turns = new Map<string, () => void>();
  const approvals: { type: string; id: string; tool: string; summary: string; detail: string; risk: string }[] = [];
  const tasks = [
    { id: 't1', title: 'Connect a local model (Ollama / LM Studio)', done: false, status: 'todo' },
    { id: 't2', title: 'Review agent tool policy', done: false, status: 'doing' },
    { id: 't3', title: 'Plug in a microphone', done: false, status: 'blocked' },
    { id: 't4', title: 'Install NETRON desktop', done: true, status: 'done' },
  ];
  const sample = () => ({ cpuPercent: 10 + Math.random() * 30, memPercent: 48 + Math.random() * 5, diskPercent: 62, uptimeSecs: 7200, netRxBytes: Math.random() * 4e5, netTxBytes: 4e4, hostname: 'dev-mock', platform: 'Windows' });
  const routines: { id: string; title: string; when: string; enabled: boolean; category: string; lastRun: string | null }[] = [
    { id: 'r1', title: 'Morning briefing', when: 'weekdays 08:50', enabled: true, category: 'daily', lastRun: null },
  ];
  // محادثات ومشاريع في الذاكرة فقط (بنية مطابقة لـ conversations.rs)
  type Convo = { id: string; title: string; projectId: string | null; messages: { role: string; content: string; at?: string }[]; updatedAt: string };
  const convos: Convo[] = demo.conversations ?? [];
  const workspaces = [{ id: 'w1', name: 'Sample project', path: 'C:\\Projects\\sample', exists: true, branch: 'develop', dirty: 3, note: '' }];
  const heads = () => convos.map((c) => ({ id: c.id, title: c.title || 'New conversation', projectId: c.projectId, count: c.messages.length, updatedAt: c.updatedAt }));
  mockWindows('main');
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case 'bootstrap':
        return {
          settings, keys: [...keys], tasks: tasks.map((x) => ({ ...x })), memories: [{ id: 'm1', content: 'Mock memory entry.' }],
          skills: [{ name: 'briefing', description: 'Daily status briefing' }, { name: 'computer-control', description: 'Mouse, keyboard and windows' }, { name: 'documents', description: 'PDF and text documents' }, { name: 'research', description: 'Web research with citations' }],
          notices: [], runs: [], approvals: approvals.map((x) => ({ ...x })), weather: { temperature: 24, summary: 'Clear', place: 'Mock' }, sample: sample(),
          routines: routines.map((r) => ({ ...r })),
          workspaces: workspaces.map((w) => ({ ...w })),
          audit: [{ id: 'a1', at: '2026-11-18T14:20:00', kind: 'system', title: 'startup', detail: 'mock core online' }, { id: 'a2', at: '2026-11-18T14:21:00', kind: 'tool', title: 'shell', detail: 'git status' }, { id: 'a3', at: '2026-11-18T14:22:00', kind: 'stop', title: '⚠ limit · 24 step(s)', detail: 'cli-codex/gpt · tools 9 · failed 2 · denied 0' }, { id: 'a4', at: '2026-11-18T14:23:00', kind: 'stop', title: 'normal · 2 step(s)', detail: 'ollama/qwen3:4b · tools 1 · failed 0 · denied 0' }],
          sessions: heads(), clis: [{ name: 'claude', installed: true, detail: 'mock' }, { name: 'codex', installed: false, detail: 'Not on PATH.' }],
          tools: ['shell', 'computer', 'read_file', 'write_file', 'edit_file', 'browse', 'web_search', 'create_document', 'media', 'memory', 'swarm'].map((name) => ({ name, description: '' })),
          voice: { edge: 'Built in', whisperBin: true, whisperModel: true, whisperDetail: 'Ready', microphones: [], sapi: true }, version: 'dev', autostart: false, hotkeyError: null, ...demo.bootstrap,
        };
      case 'save_settings':
        settings = mergeSettings(a.settings);
        return settings;
      case 'email_accounts':
        return [];
      case 'mcp_list':
        return [];
      case 'hands_free_mute':
      case 'hands_free_attend':
        return null;
      case 'chat_send': {
        const convo = convos.find((c) => c.id === a.sessionId);
        const shots = Array.isArray(a.images) ? a.images.length : 0;
        const reply = `[dev mock] ${String(a.message)}${shots ? ` (saw ${shots} image${shots > 1 ? 's' : ''})` : ''}`;
        if (convo) {
          const at = new Date().toISOString();
          convo.messages.push({ role: 'user', content: String(a.message), at }, { role: 'assistant', content: reply, at });
          if (!convo.title) convo.title = String(a.message).slice(0, 60);
          convo.updatedAt = new Date().toISOString();
        }
        const id = String(a.requestId);
        const timers: number[] = [];
        const say = (ms: number, event: Record<string, unknown>) => timers.push(window.setTimeout(() => void emit('chat', { ...event, requestId: id }), ms));
        // «/slow» و«/approve»: رد بطيء وطلب موافقة لتجربة الإيقاف والبطاقات
        const slow = String(a.message).includes('/slow') ? 5000 : 0;
        say(100, { type: 'session', sessionId: a.sessionId, projectId: convo?.projectId ?? null });
        say(150, { type: 'route', providerId: a.voice ? 'cli-codex' : 'ollama', model: a.voice ? 'default' : 'qwen3:4b' });
        say(250, { type: 'tool-start', name: 'project_overview' });
        if (String(a.message).includes('/approve')) {
          const card = { type: 'approval', id: `apr_${Date.now()}`, tool: 'shell', risk: 'dangerous', summary: 'npm install', detail: 'npm install\nnpm run build\n# sample' };
          approvals.push(card);
          say(300, card);
        }
        // مزوّد مختار بلا مفتاح: النواة تعلن التبديل
        if (settings.providers.active.providerId === 'gemini' && !keys.has('gemini')) say(300, { type: 'fallback', wanted: 'gemini', used: 'ollama', model: 'qwen3:4b' });
        say(600 + slow, { type: 'text', text: reply });
        return new Promise((resolve) => {
          const end = () => { turns.delete(id); resolve('ok'); };
          timers.push(window.setTimeout(end, 700 + slow));
          turns.set(id, () => {
            timers.forEach((timer) => window.clearTimeout(timer));
            void emit('chat', { type: 'stopped', requestId: id });
            end();
          });
        });
      }
      case 'turn_cancel': {
        const stop = turns.get(String(a.requestId));
        stop?.();
        return Boolean(stop);
      }
      case 'approval_resolve': {
        const i = approvals.findIndex((x) => x.id === a.id);
        if (i >= 0) approvals.splice(i, 1);
        return i >= 0;
      }
      case 'emergency_stop': {
        const count = turns.size + approvals.length;
        [...turns.values()].forEach((stop) => stop());
        approvals.length = 0;
        return count;
      }
      // المهام: تنفيذ محاكى يمر بـ doing ثم done بنتيجة، عبر قناة agent كما في النواة
      case 'tasks_add': {
        const item = { id: `task_${Date.now() % 100000}`, title: String(a.title), done: false, status: 'todo', projectId: null as string | null, result: '', conversationId: null as string | null, startedAt: null as string | null };
        tasks.unshift(item as never);
        return item;
      }
      case 'memory_add': {
        if (!String(a.content ?? '').trim()) throw new Error('Write something to remember.');
        return { id: `mem_${Date.now() % 100000}`, content: String(a.content), tags: [], scope: a.projectId ? `project:${String(a.projectId)}` : 'global' };
      }
      case 'memory_forget':
        return true;
      case 'skill_set': {
        const names = ['briefing', 'computer-control', 'documents', 'research'];
        if (a.name && !names.includes(String(a.name))) throw new Error(`Skill not found: ${String(a.name)}`);
        return names.map((name) => ({ name, description: name, active: name === a.name }));
      }
      case 'tasks_remove': {
        const i = tasks.findIndex((x) => x.id === a.id);
        if (i >= 0) tasks.splice(i, 1);
        return i >= 0;
      }
      case 'tasks_move': {
        const item = tasks.find((x) => x.id === a.id) as Record<string, unknown> | undefined;
        if (item) { item.status = a.status; item.done = a.status === 'done'; }
        return item;
      }
      case 'tasks_set': {
        const item = tasks.find((x) => x.id === a.id) as Record<string, unknown> | undefined;
        if (item) { item.done = a.done; item.status = a.done ? 'done' : 'todo'; }
        return item;
      }
      case 'tasks_project': {
        const item = tasks.find((x) => x.id === a.id) as Record<string, unknown> | undefined;
        if (item) item.projectId = a.projectId;
        return item;
      }
      case 'tasks_run': {
        const item = tasks.find((x) => x.id === a.id) as Record<string, unknown> | undefined;
        if (!item) throw new Error('Task not found.');
        Object.assign(item, { status: 'doing', done: false, result: '', startedAt: new Date().toISOString(), finishedAt: null, conversationId: 'ses_task' });
        window.setTimeout(() => void emit('agent', { type: 'task', task: { ...item } }), 50);
        const run = window.setTimeout(() => {
          turns.delete(String(a.id));
          Object.assign(item, { status: 'done', done: true, result: `[dev mock] Finished: ${String(item.title)}`, finishedAt: new Date().toISOString() });
          void emit('agent', { type: 'task', task: { ...item } });
        }, 1500);
        turns.set(String(a.id), () => {
          turns.delete(String(a.id));
          window.clearTimeout(run);
          Object.assign(item, { status: 'blocked', result: 'Stopped by the user.', finishedAt: new Date().toISOString() });
          void emit('agent', { type: 'task', task: { ...item } });
        });
        return null;
      }
      case 'task_cancel': {
        const stop = turns.get(String(a.id));
        stop?.();
        return Boolean(stop);
      }
      case 'routine_add': {
        const when = String(a.when);
        if (!/^(daily|weekdays) \d{2}:\d{2}$|^every \d+m$/.test(when)) throw new Error(`Unknown schedule "${when}".`);
        const r = { id: `rtn_${Date.now() % 100000}`, title: String(a.title), when, enabled: true, category: String(a.category), lastRun: null };
        routines.unshift(r);
        return r;
      }
      case 'routine_set': {
        const r = routines.find((x) => x.id === a.id);
        if (r) r.enabled = Boolean(a.enabled);
        return r;
      }
      case 'routine_remove': {
        const i = routines.findIndex((x) => x.id === a.id);
        if (i >= 0) routines.splice(i, 1);
        return i >= 0;
      }
      case 'routine_run':
        window.setTimeout(() => void emit('agent', { type: 'routine', id: a.id, title: 'Routine', ok: true, text: '[dev mock] routine ran' }), 800);
        return null;
      case 'voice_test':
      case 'voice_preview':
        throw new Error('[dev mock] audio needs the desktop core');
      case 'voice_gallery':
        return { edge: [{ id: 'ar-SA-HamedNeural', locale: 'ar-SA', gender: 'male', label: 'Hamed · Saudi', multilingual: false }, { id: 'de-DE-KatjaNeural', locale: 'de-DE', gender: 'female', label: 'Katja · German', multilingual: false }, { id: 'en-US-AvaMultilingualNeural', locale: 'en-US', gender: 'female', label: 'Ava · Multilingual', multilingual: true }], openai: ['ash', 'coral'] };
      case 'eleven_voices':
        return [{ voiceId: 'abc123', name: 'Adam', category: 'premade', description: 'american · male', previewUrl: '' }];
      case 'live_status':
        return liveOn;
      case 'live_share_image':
        if (!liveOn) throw new Error('No live conversation is running.');
        return null;
      case 'live_screen':
        if (!liveOn) throw new Error('No live conversation is running.');
        return Boolean(a.on);
      case 'live_screen_status':
        return false;
      case 'image_file':
        throw new Error('[dev mock] dropped files need the desktop core');
      case 'key_set':
        if (!String(a.value ?? '').trim()) throw new Error('The key is empty.');
        keys.add(String(a.account));
        return null;
      case 'key_delete':
        keys.delete(String(a.account));
        return null;
      case 'live_start': {
        if (!keys.has('gemini') && !keys.has('gemini-voice')) throw new Error('No Gemini API key is stored. Paste your Google AI Studio key in Voice → Live conversation.');
        if (liveOn) throw new Error('A live conversation is already running.');
        liveOn = true;
        const say = (kind: string, extra: Record<string, unknown>, ms: number) => window.setTimeout(() => void emit('agent', { type: 'live', kind, ...extra }), ms);
        say('session', { sessionId: String((args as Record<string, unknown> | undefined)?.session || 'ses_live1') }, 100);
        say('connected', { mic: 'Mock microphone', speaker: 'Mock speakers' }, 300);
        say('heard', { text: 'افتح جوجل وابحث عن طقس الرياض' }, 700);
        say('task', { id: 't1', goal: 'Open Google and search the Riyadh weather' }, 900);
        say('said', { text: 'فتحت لك البحث، الطقس صحو ٢٤ درجة.' }, 1300);
        return null;
      }
      case 'live_stop':
        if (liveOn) { liveOn = false; window.setTimeout(() => void emit('agent', { type: 'live', kind: 'ended' }), 100); return true; }
        return false;
      case 'conversations_list':
        return heads();
      case 'conversation_new': {
        const c: Convo = { id: `ses_${Math.random().toString(16).slice(2, 10)}`, title: String(a.title ?? ''), projectId: (a.projectId as string | null) ?? null, messages: [], updatedAt: new Date().toISOString() };
        convos.unshift(c);
        return heads()[0];
      }
      case 'conversation_open': {
        const c = convos.find((x) => x.id === a.id);
        return c ? { id: c.id, title: c.title, projectId: c.projectId, messages: c.messages } : null;
      }
      case 'conversation_rename': {
        const c = convos.find((x) => x.id === a.id);
        if (c) c.title = String(a.title);
        return Boolean(c);
      }
      case 'conversation_delete': {
        const i = convos.findIndex((x) => x.id === a.id);
        if (i >= 0) convos.splice(i, 1);
        return i >= 0;
      }
      case 'pick_folder':
        return 'C:\\Projects\\picked-app';
      case 'workspace_add': {
        const w = { id: `w${workspaces.length + 1}${Date.now() % 1000}`, name: String(a.name), path: String(a.path), exists: true, branch: '', dirty: null as unknown as number, note: '' };
        workspaces.unshift(w);
        return w;
      }
      case 'workspace_remove': {
        const i = workspaces.findIndex((x) => x.id === a.id);
        if (i >= 0) workspaces.splice(i, 1);
        convos.forEach((c) => { if (c.projectId === a.id) c.projectId = null; });
        return i >= 0;
      }
      case 'providers_detect':
        return (demo.detected ?? ['ollama']).map((id) => ({ id, models: [{ id: 'qwen3:8b', label: 'qwen3:8b' }] }));
      case 'provider_models':
        return demo.models?.[String(a.provider)] ?? [];
      case 'probe_model':
        return { ok: true, ms: 420, text: 'OK' };
      case 'listen_once':
        throw new Error('No microphone is available on this machine.');
      case 'speak':
        return { system: true };
      default:
        return null;
    }
  }, { shouldMockEvents: true });
  window.setInterval(() => void emit('sensors', { sample: sample() }), 1500);
}
