/** معرفات تيليجرام من نص حر: أرقام صحيحة موجبة وآمنة فقط، وما لا يُفهم يُعاد ليُعرض بدل حذفه بصمت. */
export function parseTelegramIds(text: string): { ids: number[]; invalid: string[] } {
  const ids = new Set<number>();
  const invalid: string[] = [];
  for (const part of text.split(/[\s,،;]+/).filter(Boolean)) {
    const id = /^\d+$/.test(part) ? Number(part) : NaN;
    if (Number.isSafeInteger(id) && id > 0) ids.add(id);
    else invalid.push(part);
  }
  return { ids: [...ids], invalid };
}
