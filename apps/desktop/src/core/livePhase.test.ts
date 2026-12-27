import { describe, expect, it } from 'vitest';
import { liveTransition, type LivePhase } from './livePhase';

describe('liveTransition', () => {
  it('يمر بالمسار الطبيعي idle → starting → running → stopping → idle', () => {
    let p: LivePhase = 'idle';
    p = liveTransition(p, 'start');
    expect(p).toBe('starting');
    p = liveTransition(p, 'connected');
    expect(p).toBe('running');
    p = liveTransition(p, 'stop');
    expect(p).toBe('stopping');
    p = liveTransition(p, 'ended');
    expect(p).toBe('idle');
  });

  it('حدث connected متأخر بعد الإيقاف لا يعيد الجلسة للتشغيل', () => {
    expect(liveTransition('stopping', 'connected')).toBe('stopping');
    expect(liveTransition('idle', 'connected')).toBe('idle');
  });

  it('فشل البدء يعيد إلى idle', () => {
    expect(liveTransition('starting', 'failed')).toBe('idle');
  });

  it('النقر المزدوج على البدء لا يكرر الجلسة', () => {
    expect(liveTransition('running', 'start')).toBe('running');
    expect(liveTransition('stopping', 'start')).toBe('stopping');
  });

  it('حالة النواة الأولية تُطبَّق فقط وهي خاملة', () => {
    expect(liveTransition('idle', 'synced-on')).toBe('running');
    expect(liveTransition('stopping', 'synced-on')).toBe('stopping');
    expect(liveTransition('running', 'synced-off')).toBe('running');
  });

  it('ended من أي حالة ينهي الجلسة', () => {
    for (const p of ['idle', 'starting', 'running', 'stopping'] as LivePhase[]) expect(liveTransition(p, 'ended')).toBe('idle');
  });
});
