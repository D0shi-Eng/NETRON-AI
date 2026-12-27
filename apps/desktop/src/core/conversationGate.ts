/**
 * حالة الحوار اليدوي المتصل (زر المايك): مطفأ أو يعمل بدورة مرقّمة.
 * كان علماً منطقياً واحداً (talking): الإيقاف ثم التشغيل السريع أثناء التقاط معلّق
 * يجعل الحلقة القديمة ترى العلم صحيحاً من جديد فتعمل حلقتان على الميكروفون معاً.
 * الرقم يجعل كل حلقة تعرف أنها لم تعد الحالية.
 */
export class ConversationGate {
  private turn = 0;
  private open_ = false;

  /** الحوار يعمل الآن. */
  get active(): boolean {
    return this.open_;
  }

  /** رقم أحدث دورة بدأت. */
  get current(): number {
    return this.turn;
  }

  /** يبدأ دورة جديدة ويعيد رقمها لتتحقق منه الحلقة. */
  open(): number {
    this.turn += 1;
    this.open_ = true;
    return this.turn;
  }

  /** طلب إيقاف من المستخدم أو من بدء Gemini Live. */
  close(): void {
    this.open_ = false;
  }

  /** هل ما زالت هذه الحلقة هي الحالية والحوار مفتوح. */
  alive(turn: number): boolean {
    return this.open_ && turn === this.turn;
  }

  /** نهاية حلقة (صمت أو خطأ): تُطفئ الحوار فقط إن كانت هي الحالية. */
  finish(turn: number): void {
    if (turn === this.turn) this.open_ = false;
  }
}
