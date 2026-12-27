/**
 * الترجمة: جدول واحد لكل لغة في locales/*.json (كانا ملفين مدموجين وقت البحث: i18n.ts وi18n-ui.ts).
 * المفتاح المفقود يعود للإنجليزية ثم للمفتاح نفسه.
 */
import ar from './locales/ar.json';
import en from './locales/en.json';

export type Lang = 'en' | 'ar';

export const strings: Record<Lang, Record<string, string>> = { en, ar };

export function t(lang: Lang, key: string, vars?: Record<string, string>): string {
  let value = strings[lang][key] ?? strings.en[key] ?? key;
  if (vars) {
    for (const [name, replacement] of Object.entries(vars)) value = value.replaceAll(`{{${name}}}`, replacement);
  }
  return value;
}
