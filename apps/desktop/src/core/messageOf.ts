/** نص الخطأ كما يُعرض للمستخدم (أوامر تاوري ترفض بنص، وغيرها بكائن Error). */
export function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err || 'error');
}
