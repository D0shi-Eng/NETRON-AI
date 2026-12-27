import { describe, expect, it } from 'vitest';
import { belongsTo } from './api';

describe('chat event isolation', () => {
  it('accepts only events tagged with the same request id', () => {
    expect(belongsTo({ type: 'text', requestId: 'a' }, 'a')).toBe(true);
    // حدث من محادثة أخرى جارية (صوت/تيليجرام) لا يصل لهذه المحادثة
    expect(belongsTo({ type: 'session', sessionId: 'other', requestId: 'b' }, 'a')).toBe(false);
    expect(belongsTo({ type: 'text' }, 'a')).toBe(false);
  });
});
