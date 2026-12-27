import { describe, expect, it } from 'vitest';
import { ConversationGate } from './conversationGate';

describe('ConversationGate', () => {
  it('يبدأ مطفأً', () => {
    const g = new ConversationGate();
    expect(g.active).toBe(false);
  });

  it('الدورة الجارية حية حتى الإيقاف', () => {
    const g = new ConversationGate();
    const turn = g.open();
    expect(g.active).toBe(true);
    expect(g.alive(turn)).toBe(true);
    g.close();
    expect(g.alive(turn)).toBe(false);
    expect(g.active).toBe(false);
  });

  it('إيقاف ثم تشغيل سريع: الحلقة القديمة تموت ولا تعمل حلقتان معاً', () => {
    const g = new ConversationGate();
    const old = g.open();
    g.close();
    const fresh = g.open();
    expect(g.alive(old)).toBe(false);
    expect(g.alive(fresh)).toBe(true);
  });

  it('انتهاء حلقة قديمة لا يطفئ الحلقة الأحدث', () => {
    const g = new ConversationGate();
    const old = g.open();
    g.close();
    const fresh = g.open();
    g.finish(old);
    expect(g.active).toBe(true);
    expect(g.alive(fresh)).toBe(true);
    g.finish(fresh);
    expect(g.active).toBe(false);
  });

  it('current يشير إلى أحدث دورة', () => {
    const g = new ConversationGate();
    const a = g.open();
    g.close();
    const b = g.open();
    expect(g.current).toBe(b);
    expect(g.current).not.toBe(a);
  });
});
