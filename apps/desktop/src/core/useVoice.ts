/**
 * طبقة الصوت الأصلية: الالتقاط والنسخ يتمّان في نواة رست (cpal + whisper.cpp)،
 * والنطق عبر إيدج العصبي في النواة. لا تعتمد على التعرف المدمج في WebView2 لأنه لا يعمل داخل التطبيق.
 *
 * - المحادثة: ضغطة تبدأ حواراً متصلاً (استماع ← رد ← نطق ← استماع) وضغطة أخرى تنهيه.
 * - بدون يدين: النواة تستمع باستمرار (ميكروفون مفتوح + Silero) وترسل حدث «hearing» عند
 *   «يا نيترون …» أو التصفيق؛ بعد كل رد تُفتح نافذة انتباه فلا يلزم تكرار الاسم.
 * - مالك واحد للميكروفون: Gemini Live أو الحوار اليدوي أو الاستماع الدائم (voiceRouting.ts).
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { handsFreeAttend, handsFreeMute, listenOnce, onHearing, onWake, speak } from '../api';
import { messageOf } from './messageOf';
import { throttled } from './throttle';
import { ATTEND_SECONDS, owner, route, type HearingEvent } from './voiceRouting';
import { ConversationGate } from './conversationGate';
import type { NetronSettings } from '../shared';
import type { CoreMode } from './types';

interface VoiceDeps {
  settings: NetronSettings | null;
  /** محادثة حية جارية: يتوقف الاستماع الدائم حتى لا يتنازعا الميكروفون. */
  paused: boolean;
  busy: boolean;
  setMode: (mode: CoreMode) => void;
  setNote: (note: string) => void;
  /** يرسل النص للمساعد وينتظر انتهاء الرد ونطقه. */
  ask: (message: string) => Promise<void>;
  /** يوقف Gemini Live (زر المايك أثناء المحادثة الحية يعيد الميكروفون للمستخدم). */
  stopLive: () => Promise<void>;
  /** يبدأ Gemini Live (عندما يكون هو صوت الرد المختار) مع أمر أولي اختياري. */
  startLive: (opening?: string) => Promise<void>;
}

export interface VoiceControl {
  level: number;
  /** حوار صوتي جارٍ. */
  conversing: boolean;
  /** لا يوجد ميكروفون موصول بالجهاز. */
  micMissing: boolean;
  say: (text: string) => Promise<void>;
  toggleConversation: () => void;
  /** يسكت كل صوت ويوقف الحوار فوراً (الإيقاف الطارئ). */
  silence: () => void;
  /** يلتقط جملة واحدة ويعيد النص (لاختبار الصوت). */
  listenTest: () => Promise<string>;
}

const NO_MIC = /microphone|no device|input device|alsa/i;
const MAX_SILENT_TURNS = 2;

/**
 * كتم الاستماع الدائم أثناء النطق مع ضمان رفعه: إن أُزيل المكوّن في منتصف الجملة
 * كان الكتم يبقى عالقاً في النواة فيتوقف «يا نيترون» حتى إعادة التشغيل.
 */
export function createMuteHold(setMute: (muted: boolean) => void) {
  let held = false;
  return {
    mute() {
      held = true;
      setMute(true);
    },
    unmute() {
      if (!held) return;
      held = false;
      setMute(false);
    },
    /** تنظيف عند الإزالة: يرفع الكتم إن كان قائماً. */
    dispose() {
      this.unmute();
    },
  };
}

const coreMute = (muted: boolean) => void handsFreeMute(muted).catch(() => undefined);

function ar(settings: NetronSettings | null): boolean {
  return settings?.general.language === 'ar';
}

export function useVoice({ settings, paused, busy, setMode, setNote, ask, stopLive, startLive }: VoiceDeps): VoiceControl {
  /** Gemini Live هو صوت الرد المختار: لا ينطق أي محرك آخر، والميكروفون يفتح جلسته. */
  const geminiVoice = () => settingsRef.current?.voice.ttsEngine === 'gemini-live';
  const [level, setLevel] = useState(0);
  const [conversing, setConversing] = useState(false);
  const [micMissing, setMicMissing] = useState(false);
  const settingsRef = useRef(settings);
  const askRef = useRef(ask);
  const talking = useRef(new ConversationGate());
  const pausedRef = useRef(paused);
  /** الصوت الجاري تشغيله (Edge/OpenAI/ElevenLabs) ليُقطع عند بدء المحادثة الحية. */
  const playing = useRef<{ audio: HTMLAudioElement; done: () => void } | null>(null);
  const muteHold = useRef(createMuteHold(coreMute));
  settingsRef.current = settings;
  askRef.current = ask;
  pausedRef.current = paused;

  /** يحوّل خطأ النواة إلى رسالة دقيقة للمستخدم. */
  const explain = useCallback((raw: string) => {
    const a = ar(settingsRef.current);
    if (NO_MIC.test(raw)) {
      setMicMissing(true);
      return a ? 'لا يوجد ميكروفون موصول بالجهاز. صِل ميكروفوناً أو سماعة ثم أعد المحاولة.' : 'No microphone is connected. Plug in a microphone or headset and try again.';
    }
    if (/download|whisper/i.test(raw)) return a ? `التعرف على الكلام يُجهَّز: ${raw}` : `Speech recognition is preparing: ${raw}`;
    return raw.slice(0, 180);
  }, []);

  /** يلتقط جملة واحدة عبر النواة. */
  const capture = useCallback(async (seconds: number) => {
    const result = await listenOnce(seconds);
    setMicMissing(false);
    if (result.energies?.length) setLevel(Math.min(1, Math.max(...result.energies) * 6));
    return result;
  }, []);

  /** ينطق النص بمحرك النواة ويحرّك مستوى الموجة أثناء التشغيل. */
  const say = useCallback(async (text: string) => {
    const voice = settingsRef.current?.voice;
    if (!text.trim() || !voice) return setMode('idle');
    // أثناء Gemini Live (أو إن كان هو الصوت المختار) لا يتكلم غيره
    if (pausedRef.current || geminiVoice()) return setMode('idle');
    setMode('speaking');
    // لا يسمع نترون صوته هو
    muteHold.current.mute();
    try {
      await speakNow(text, voice);
    } finally {
      muteHold.current.unmute();
    }
  }, [setMode, setNote]);

  const showLevel = useRef(throttled(setLevel)).current;
  const speakNow = async (text: string, voice: NonNullable<NetronSettings['voice']>) => {
    let failure = '';
    const audio = await speak(text, voice.language).catch((err: unknown) => {
      failure = messageOf(err);
      return null;
    });
    if (!audio) {
      // صوت النظام فقط إذا اختاره المستخدم صراحةً؛ لا نسقط إلى صوت آلي دون علمه
      if (voice.ttsEngine === 'system' && 'speechSynthesis' in window) {
        await new Promise<void>((resolve) => {
          const utter = new SpeechSynthesisUtterance(text);
          utter.lang = voice.language;
          utter.rate = voice.rate;
          utter.onend = () => resolve();
          utter.onerror = () => resolve();
          window.speechSynthesis.speak(utter);
        });
      } else if (failure) {
        setNote(failure.slice(0, 180));
      }
      return setMode('idle');
    }
    const context = new AudioContext();
    const analyser = context.createAnalyser();
    context.createMediaElementSource(audio).connect(analyser);
    analyser.connect(context.destination);
    const bins = new Uint8Array(analyser.frequencyBinCount);
    let frame = 0;
    const tick = () => {
      analyser.getByteFrequencyData(bins);
      showLevel(bins.reduce((sum, v) => sum + v, 0) / bins.length / 255);
      frame = requestAnimationFrame(tick);
    };
    await new Promise<void>((resolve) => {
      // يُقطع فوراً إن بدأت المحادثة الحية أثناء النطق
      playing.current = { audio, done: resolve };
      audio.onended = () => resolve();
      audio.onerror = () => resolve();
      tick();
      audio.play().catch(() => resolve());
    });
    playing.current = null;
    cancelAnimationFrame(frame);
    showLevel(0);
    setMode('idle');
    void context.close();
  };

  /** حوار متصل حتى يضغط المستخدم مرة أخرى أو يصمت دورتين. */
  const converse = useCallback(async (turn: number) => {
    const gate = talking.current;
    let silent = 0;
    while (gate.alive(turn) && !pausedRef.current) {
      setMode('listening');
      try {
        const heard = await capture(8);
        if (!gate.alive(turn)) break;
        if (heard.error) throw new Error(heard.error);
        if (heard.transcript.trim()) {
          silent = 0;
          await askRef.current(heard.transcript);
        } else if (++silent >= MAX_SILENT_TURNS) {
          break;
        }
      } catch (err) {
        setNote(explain(messageOf(err)));
        break;
      }
    }
    // حلقة قديمة انتهت بعد بدء حلقة أحدث: لا تلمس حالة الأحدث
    if (turn !== gate.current) return;
    gate.finish(turn);
    setConversing(false);
    setMode('idle');
  }, [capture, explain, setMode, setNote]);

  const toggleConversation = useCallback(() => {
    // أثناء Gemini Live: زر المايك يوقفها بدل فتح مستمع ثانٍ
    if (pausedRef.current) {
      void stopLive();
      return;
    }
    // Gemini Live هو الصوت المختار: زر المايك يفتح جلسته مباشرة
    if (geminiVoice()) {
      void startLive();
      return;
    }
    if (talking.current.active) {
      talking.current.close();
      setConversing(false);
      return;
    }
    const turn = talking.current.open();
    setConversing(true);
    void converse(turn);
  }, [converse, stopLive, startLive]);

  const silence = useCallback(() => {
    if (talking.current.active) {
      talking.current.close();
      setConversing(false);
    }
    if (playing.current) {
      playing.current.audio.pause();
      playing.current.done();
      playing.current = null;
    }
    if ('speechSynthesis' in window) window.speechSynthesis.cancel();
  }, []);

  const listenTest = useCallback(async () => {
    setMode('listening');
    try {
      const heard = await capture(6);
      if (heard.error) throw new Error(heard.error);
      return heard.transcript || (ar(settingsRef.current) ? '(لم يُسمع كلام)' : '(no speech heard)');
    } catch (err) {
      const message = explain(messageOf(err));
      setNote(message);
      return message;
    } finally {
      setMode('idle');
    }
  }, [capture, explain, setMode, setNote]);

  // الإزالة في منتصف النطق: يُرفع الكتم ويُوقف الصوت الجاري
  useEffect(() => () => {
    playing.current?.audio.pause();
    playing.current?.done();
    muteHold.current.dispose();
  }, []);

  // بدء المحادثة الحية يوقف الحوار اليدوي فوراً (مالك واحد للميكروفون)
  useEffect(() => {
    if (!paused) return;
    // وأي صوت آخر يعمل الآن يُقطع: Gemini وحده يتكلم أثناء الجلسة الحية
    silence();
  }, [paused, silence]);

  // الاختصار العام: كزر المايك تماماً
  const toggleRef = useRef(toggleConversation);
  toggleRef.current = toggleConversation;
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    void onWake(() => toggleRef.current()).then((fn) => { if (alive) stop = fn; else fn(); });
    return () => { alive = false; stop?.(); };
  }, []);

  // الاستماع الدائم من النواة: «يا نيترون …» أو تصفيقتان أو أمر داخل نافذة الانتباه
  const busyRef = useRef(busy);
  busyRef.current = busy;
  const sayRef = useRef(say);
  sayRef.current = say;
  const startLiveRef = useRef(startLive);
  startLiveRef.current = startLive;
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    const handle = async (event: HearingEvent) => {
      const action = route(event, owner(pausedRef.current, talking.current.active), busyRef.current, geminiVoice());
      if (action.kind === 'note') return setNote(explain(action.text));
      if (action.kind === 'live') return void startLiveRef.current(action.opening);
      if (action.kind === 'greet') await sayRef.current(ar(settingsRef.current) ? 'نعم؟' : 'Yes?');
      if (action.kind === 'ask') await askRef.current(action.text);
      // بعد التحية أو الرد: الجملة التالية أمر دون ذكر الاسم
      if (action.kind === 'greet' || action.kind === 'ask') void handsFreeAttend(ATTEND_SECONDS).catch(() => undefined);
    };
    void onHearing((event) => void handle(event as HearingEvent)).then((fn) => {
      if (alive) stop = fn;
      else fn();
    });
    return () => {
      alive = false;
      stop?.();
    };
  }, [explain, setNote]);

  return { level, conversing, micMissing, say, toggleConversation, silence, listenTest };
}
