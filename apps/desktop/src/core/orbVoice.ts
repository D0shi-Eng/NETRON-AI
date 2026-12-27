/**
 * تلوين البلورة حسب المتكلم: ذهبي/برتقالي حين يتكلم المستخدم، بنفسجي/وردي حين يتكلم NETRON،
 * وألوان الثيم الأصلية في الصمت. يعمل في المحادثة الحية (مستويات الصوت) وفي الصوت العادي (الوضع).
 */

import type { CoreMode } from './types';

export type Speaker = 'you' | 'netron' | 'none';

export const SPEAKER_COLORS: Record<Exclude<Speaker, 'none'>, { accent: string; accent2: string }> = {
  you: { accent: '#ffc24d', accent2: '#ff6a3d' },
  netron: { accent: '#b77bff', accent2: '#ff5fd2' },
};

/** عتبة الكلام: ما دونها ضوضاء خلفية لا تغيّر اللون. */
const SPEECH = 0.08;

export interface OrbTint { speaker: Speaker; accent: string; accent2: string; amp: number }

export function orbTint(
  base: { accent: string; accent2: string },
  mode: CoreMode,
  live: { you: number; netron: number },
  micLevel: number,
): OrbTint {
  let speaker: Speaker = 'none';
  let amp = 0;
  if (live.you >= SPEECH || live.netron >= SPEECH) {
    // المقاطعة: الأعلى صوتاً يفوز
    speaker = live.you > live.netron ? 'you' : 'netron';
    amp = Math.max(live.you, live.netron);
  } else if (mode === 'listening' && micLevel >= SPEECH) {
    speaker = 'you';
    amp = micLevel;
  } else if (mode === 'speaking') {
    speaker = 'netron';
    amp = Math.max(micLevel, 0.35);
  }
  if (speaker === 'none') {
    const idle = micLevel || (mode === 'thinking' ? 0.4 : mode === 'listening' ? 0.25 : 0.08);
    return { speaker, ...base, amp: idle };
  }
  return { speaker, ...SPEAKER_COLORS[speaker], amp };
}
