/**
 * كتالوج الإضافات. الحالة صادقة:
 * - ready: تعمل الآن عبر أدوات NETRON المدمجة.
 * - email: تعمل بعد ربط الحساب (Microsoft Graph أو IMAP) من هذه الصفحة.
 * - mcp: عنوان خادم MCP منشور لم يُتحقق منه بعد؛ يُعرض «اربط للتحقق» حتى ينجح mcp_connect فعلاً
 *   (oauth = تسجيل دخول بصفحة الخدمة، key = رمز وصول شخصي، open = بلا دخول).
 * - planned: غير مبنية بعد (تحتاج موصلاً حقيقياً)؛ لا تُعرض كأنها تعمل.
 */

import catalogData from './catalog.json';

export type ExtCategory = 'productivity' | 'creative' | 'business' | 'dev' | 'finance' | 'travel' | 'health';
export type ExtStatus = 'ready' | 'email' | 'mcp' | 'planned';

export interface Extension {
  id: string;
  name: string;
  /** الاسم بالإنجليزية إن لم يكن علامة تجارية. */
  nameEn?: string;
  category: ExtCategory;
  desc: string;
  descEn: string;
  status: ExtStatus;
  /** للجاهزة: مصدر القدرة؛ للبريد: gmail | microsoft | imap؛ لـ MCP: oauth | key | open. */
  kind: string;
  /** عنوان خادم MCP المنشور؛ لا يُعدّ عاملاً قبل نجاح الربط. */
  mcp?: string;
}

export const CATEGORIES: { id: 'all' | ExtCategory; ar: string; en: string }[] = [
  { id: 'all', ar: 'الكل', en: 'All' },
  { id: 'productivity', ar: 'الإنتاجية', en: 'Productivity' },
  { id: 'creative', ar: 'الإبداع', en: 'Creative' },
  { id: 'business', ar: 'الأعمال', en: 'Business' },
  { id: 'dev', ar: 'التطوير', en: 'Development' },
  { id: 'finance', ar: 'المال', en: 'Finance' },
  { id: 'travel', ar: 'السفر', en: 'Travel' },
  { id: 'health', ar: 'الصحة', en: 'Health' },
];

// البيانات في catalog.json؛ الأنواع والمنطق هنا.
export const EXTENSIONS: Extension[] = catalogData as Extension[];

/** الحالة المعروضة لكل إضافة: لا تُعدّ إضافة MCP عاملة قبل أن ينجح ربطها فعلاً (تظهر في mcp_list)، ولا بريد قبل ربط حساب. */
export type ExtView = 'working' | 'connected' | 'verify' | 'unavailable';

export function extensionView(ext: Extension, connected: ReadonlySet<string>): ExtView {
  if (ext.status === 'planned') return 'unavailable';
  if (ext.status === 'mcp' || ext.status === 'email') return connected.has(ext.id) ? 'connected' : 'verify';
  return 'working';
}

/** الاسم والوصف بلغة الواجهة. */
export const extName = (ext: Extension, lang: 'ar' | 'en') => (lang === 'en' ? ext.nameEn ?? ext.name : ext.name);
export const extDesc = (ext: Extension, lang: 'ar' | 'en') => (lang === 'en' ? ext.descEn : ext.desc);

/** البحث في الاسم والوصف باللغتين. */
export function matchesQuery(ext: Extension, query: string): boolean {
  const q = query.trim().toLowerCase();
  return !q || [ext.name, ext.nameEn, ext.desc, ext.descEn].some((text) => text?.toLowerCase().includes(q));
}

/** أعداد صادقة لرأس الصفحة: المتاح الآن، ما يحتاج ربطاً للتحقق، وغير المتاح بعد. */
export function catalogCounts(list: Extension[], connected: ReadonlySet<string>) {
  const counts = { available: 0, verify: 0, unavailable: 0 };
  for (const ext of list) {
    const view = extensionView(ext, connected);
    if (view === 'unavailable') counts.unavailable += 1;
    else if (view === 'verify') counts.verify += 1;
    else counts.available += 1;
  }
  return counts;
}
