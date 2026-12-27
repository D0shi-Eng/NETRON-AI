/**
 * توجيه أحداث الاستماع الحي (نقي، قابل للاختبار): من يملك الميكروفون، وماذا نفعل بكل حدث.
 * مالك واحد في كل لحظة: Gemini Live، أو الحوار اليدوي، أو الاستماع الدائم — لا اثنان معاً
 * (كان الحوار اليدوي يستمر أثناء Gemini Live فيرد نموذجان على السؤال نفسه ويختلط الصوت).
 */

export type HearingEvent =
  | { type: 'wake'; text: string; command: string }
  | { type: 'command'; text: string }
  | { type: 'clap' }
  | { type: 'error'; message: string }
  | { type: 'listening'; device: string };

export type MicOwner = 'live' | 'conversation' | 'hands-free';

export type Action = { kind: 'ignore' } | { kind: 'ask'; text: string } | { kind: 'greet' } | { kind: 'note'; text: string } | { kind: 'live'; opening: string };

export function owner(liveActive: boolean, conversing: boolean): MicOwner {
  if (liveActive) return 'live';
  if (conversing) return 'conversation';
  return 'hands-free';
}

/**
 * ماذا يفعل حدث الاستماع الدائم الآن.
 * `geminiVoice` = المستخدم اختار Gemini Live صوتاً للرد: التنبيه يفتح الجلسة (مع الأمر إن قيل)
 * ولا يرد أي نموذج آخر.
 */
export function route(event: HearingEvent, mic: MicOwner, busy: boolean, geminiVoice = false): Action {
  if (event.type === 'error') return { kind: 'note', text: event.message };
  // مالك آخر يسمع الآن: الاستماع الدائم لا يتدخل
  if (mic !== 'hands-free') return { kind: 'ignore' };
  if (geminiVoice) {
    if (event.type === 'wake') return { kind: 'live', opening: event.command.trim() };
    if (event.type === 'clap') return { kind: 'live', opening: '' };
    if (event.type === 'command' && typeof event.text === 'string' && event.text.trim()) return { kind: 'live', opening: event.text.trim() };
    return { kind: 'ignore' };
  }
  if (event.type === 'clap') return busy ? { kind: 'ignore' } : { kind: 'greet' };
  if (event.type === 'wake') {
    const command = event.command.trim();
    if (command.length > 1) return { kind: 'ask', text: command };
    return busy ? { kind: 'ignore' } : { kind: 'greet' };
  }
  // أحداث حالة (مثل listening) أو غير معروفة لا تُرسل للمساعد
  if (event.type !== 'command' || typeof event.text !== 'string') return { kind: 'ignore' };
  return event.text.trim() ? { kind: 'ask', text: event.text.trim() } : { kind: 'ignore' };
}

/** مدة الانتباه بعد الرد أو التحية (ثوانٍ): الجملة التالية أمر بلا ذكر الاسم. */
export const ATTEND_SECONDS = 10;
