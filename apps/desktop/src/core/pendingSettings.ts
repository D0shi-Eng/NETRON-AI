/**
 * حفظ الإعدادات: تأخير قصير لتجميع التعديلات، وحفظ واحد في كل مرة، وعند الرفض تعود آخر إعدادات محفوظة.
 * مستقل عن React ليُختبر وحده.
 */

export interface SaverDeps<T> {
  save: (value: T) => Promise<T>;
  /** فشل الحفظ أو رفضه المستخدم: تُعرض القيمة المحفوظة من جديد مع السبب. */
  onRejected: (saved: T | null, reason: unknown) => void;
  delay?: number;
}

export class PendingSettings<T> {
  private pending: T | null = null;
  private saved: T | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private running: Promise<void> | null = null;
  /** يزيد مع كل تعديل أو حفظ: قراءة بدأت قبله قديمة. */
  private changes = 0;

  constructor(private readonly deps: SaverDeps<T>) {}

  /** يُؤخذ قبل طلب القراءة ويُعاد مع نتيجته في `receive`. */
  mark(): number {
    return this.changes;
  }

  /** قيمة قُرئت من النواة: التعديل المعلق، وما حُفظ بعد بدء القراءة، يغلبانها فلا تمحو ما كتبه المستخدم. */
  receive(fresh: T, mark: number): T {
    if (mark === this.changes || this.saved === null) this.saved = fresh;
    return this.pending ?? this.saved;
  }

  queue(next: T): void {
    this.pending = next;
    this.changes += 1;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), this.deps.delay ?? 350);
  }

  /** يحفظ المعلق الآن وينتظر اكتماله. */
  flush(): Promise<void> {
    clearTimeout(this.timer);
    this.running ??= this.drain().finally(() => { this.running = null; });
    return this.running;
  }

  private async drain(): Promise<void> {
    while (this.pending) {
      const value: T = this.pending;
      try {
        await this.deps.save(value);
        this.saved = value;
        this.changes += 1;
        if (this.pending === value) this.pending = null;
      } catch (err) {
        // تعديل أحدث وصل أثناء الحفظ مبني على المرفوض: يسقط معه
        this.pending = null;
        this.deps.onRejected(this.saved, err);
      }
    }
  }
}
