/**
 * حالة المحادثة الحية (Gemini Live) في الواجهة: تشغيل/إيقاف، والنص المسموع والمنطوق والمهام المفوَّضة.
 * الأحداث تصل من النواة على قناة "agent" بنوع "live".
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { liveScreen, liveScreenStatus, liveShareImage, liveStart, liveStatus, liveStop, onAgent, type ImageInput } from '../api';
import { liveTransition, type LiveEvent, type LivePhase } from './livePhase';
import { liveTaskLine } from './liveTaskLine';
import { messageOf } from './messageOf';
import { throttled } from './throttle';
import { t, type Lang } from '../i18n';

export interface LiveLine { who: 'you' | 'netron' | 'task' | 'error' | 'info'; text: string; at: number }

export interface LiveControl {
  /** الحالة الصريحة للجلسة؛ running/starting مشتقان منها للتوافق. */
  phase: LivePhase;
  running: boolean;
  starting: boolean;
  lines: LiveLine[];
  /** مستوى الصوت اللحظي (0..1) للمستخدم ولـ NETRON؛ يعود للصفر بعد صمت قصير. */
  level: LiveLevel;
  /** بث الشاشة لـ Gemini Live (إطار كل ثانية). */
  screen: boolean;
  toggleScreen: () => Promise<void>;
  /** يرسل صورة للجلسة الجارية؛ يعيد false إن لم تكن هناك جلسة. */
  shareImage: (image: ImageInput, caption?: string) => Promise<boolean>;
  start: (opening?: string) => Promise<void>;
  stop: () => Promise<void>;
}

export interface LiveLevel { you: number; netron: number }

const MAX_LINES = 60;
const SILENT: LiveLevel = { you: 0, netron: 0 };

/** `activeSession` = المحادثة المفتوحة: يسجل Live حواره فيها ويأخذ سياقها. */
export function useLive(setNote: (note: string) => void, lang: Lang, activeSession?: () => string | undefined): LiveControl {
  const sessionRef = useRef(activeSession);
  sessionRef.current = activeSession;
  const langRef = useRef(lang);
  langRef.current = lang;
  const [phase, setPhase] = useState<LivePhase>('idle');
  const send = useCallback((event: LiveEvent) => setPhase((p) => liveTransition(p, event)), []);
  const [lines, setLines] = useState<LiveLine[]>([]);
  const [level, setLevel] = useState<LiveLevel>(SILENT);
  const [screen, setScreen] = useState(false);
  const add = useCallback((who: LiveLine['who'], text: string) => setLines((prev) => [...prev.slice(-(MAX_LINES - 1)), { who, text, at: Date.now() }]), []);

  useEffect(() => {
    void liveStatus().then((on) => send(on ? 'synced-on' : 'synced-off')).catch(() => undefined);
    let stop: (() => void) | undefined;
    let alive = true;
    let fade: ReturnType<typeof setTimeout> | undefined;
    const showLevel = throttled(setLevel);
    void onAgent((event) => {
      if (event.type !== 'live') return;
      const kind = String(event.kind);
      if (kind === 'level') {
        showLevel({ you: Number(event.you) || 0, netron: Number(event.netron) || 0 });
        // إن انقطعت الأحداث (انتهاء الكلام/الجلسة) تعود البلورة للونها الأصلي
        if (fade) clearTimeout(fade);
        fade = setTimeout(() => showLevel(SILENT), 500);
        return;
      }
      if (kind === 'connected') {
        send('connected');
        // إعادة الاتصال التلقائية ترسل connected مجدداً: لا نكرر سطر الأجهزة نفسه
        const line = `${String(event.mic)} · ${String(event.speaker)}`;
        setLines((prev) => (prev.length && prev[prev.length - 1].text === line ? prev : [...prev.slice(-(MAX_LINES - 1)), { who: 'info', text: line, at: Date.now() }]));
      }
      if (kind === 'heard') add('you', String(event.text));
      if (kind === 'said') add('netron', String(event.text));
      if (kind === 'task') add('task', String(event.goal));
      const outcome = liveTaskLine({ ...event, kind }, langRef.current);
      if (outcome) add(kind === 'fabricated' || event.ok !== true ? 'error' : 'task', outcome);
      if (kind === 'interrupted') add('info', '…');
      if (kind === 'error') { add('error', String(event.message)); setNote(String(event.message)); }
      if (kind === 'ended') { send('ended'); showLevel(SILENT); setScreen(false); }
    }).then((fn) => { if (alive) stop = fn; else fn(); });
    return () => { alive = false; if (fade) clearTimeout(fade); stop?.(); };
  }, [add, send, setNote]);

  const start = useCallback(async (opening?: string) => {
    send('start');
    try {
      await liveStart(opening, sessionRef.current?.());
    } catch (err) {
      send('failed');
      const message = messageOf(err);
      add('error', message);
      setNote(message);
    }
  }, [add, send, setNote]);

  const stop = useCallback(async () => {
    send('stop');
    await liveStop().catch(() => false);
    send('ended');
    setScreen(false);
  }, [send]);

  // بعد إعادة تحميل الواجهة: نزامن حالة البث مع النواة
  useEffect(() => {
    if (phase === 'running') void liveScreenStatus().then(setScreen).catch(() => undefined);
  }, [phase]);

  const toggleScreen = useCallback(async () => {
    try {
      const next = await liveScreen(!screen);
      setScreen(next);
      add('info', t(langRef.current, next ? 'screenOn' : 'screenOff'));
    } catch (err) {
      setNote(messageOf(err));
    }
  }, [add, screen, setNote]);

  const shareImage = useCallback(async (image: ImageInput, caption?: string) => {
    try {
      await liveShareImage(image, caption);
      add('you', caption?.trim() ? `🖼 ${caption.trim()}` : '🖼');
      return true;
    } catch (err) {
      setNote(messageOf(err));
      return false;
    }
  }, [add, setNote]);

  return { phase, running: phase === 'running', starting: phase === 'starting' || phase === 'stopping', lines, level, screen, toggleScreen, shareImage, start, stop };
}
