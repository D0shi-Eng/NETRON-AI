/**
 * آلة حالات جلسة Gemini Live: تحل محل منطقين منفصلين (running/starting) كانا يسمحان بتركيبات مستحيلة
 * وبسباق: حدث "connected" متأخر بعد ضغط إيقاف كان يعيد الجلسة للتشغيل في الواجهة.
 */

export type LivePhase = 'idle' | 'starting' | 'running' | 'stopping';

export type LiveEvent =
  | 'start'       // المستخدم طلب البدء
  | 'connected'   // النواة أكدت الاتصال
  | 'failed'      // فشل طلب البدء
  | 'stop'        // المستخدم طلب الإيقاف
  | 'ended'       // النواة أعلنت انتهاء الجلسة (أو اكتمل الإيقاف)
  | 'synced-on'   // استعلام الحالة الأولي: الجلسة تعمل
  | 'synced-off'; // استعلام الحالة الأولي: لا جلسة

/** جدول الانتقالات الصريح؛ أي حدث غير مذكور يُترك الحالة كما هي. */
const TABLE: Record<LivePhase, Partial<Record<LiveEvent, LivePhase>>> = {
  idle: { start: 'starting', 'synced-on': 'running' },
  starting: { connected: 'running', failed: 'idle', stop: 'stopping', 'synced-on': 'running' },
  running: { stop: 'stopping' },
  stopping: {},
};

export function liveTransition(phase: LivePhase, event: LiveEvent): LivePhase {
  if (event === 'ended') return 'idle';
  return TABLE[phase][event] ?? phase;
}

/** الجلسة تملك الميكروفون أو في طريقها لذلك. */
export const liveBusy = (phase: LivePhase): boolean => phase !== 'idle';
