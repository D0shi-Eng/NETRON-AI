/**
 * سطر نتيجة مهمة حقيقية في المحادثة الحية: يأتي من NETRON (حدث taskResult) لا من رواية Gemini.
 * قد ينطق النموذج الصوتي «نجحت المهمة» لمهمة لم تُشغَّل، فالسطر المعروض من النواة لا منه.
 */
import { t, type Lang } from '../i18n';

export interface LiveEventLike {
  kind?: unknown;
  id?: unknown;
  ok?: unknown;
  text?: unknown;
}

/** النص المعروض لحدث نتيجة/تصحيح، أو null لغيرهما. */
export function liveTaskLine(event: LiveEventLike, lang: Lang): string | null {
  if (event.kind === 'fabricated') return `⚠ NETRON: ${t(lang, 'liveFabricated')}`;
  if (event.kind !== 'taskResult') return null;
  const line = t(lang, event.ok === true ? 'liveTaskDone' : 'liveTaskFailed', { id: String(Number(event.id)), text: String(event.text ?? '').trim() });
  return `${event.ok === true ? '✔' : '✖'} NETRON · ${line}`;
}
