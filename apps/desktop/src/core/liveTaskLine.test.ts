import { describe, expect, it } from 'vitest';
import { liveTaskLine } from './liveTaskLine';

describe('liveTaskLine', () => {
  it('shows the real outcome with the exact error', () => {
    expect(liveTaskLine({ kind: 'taskResult', id: 2, ok: false, text: 'Provider HTTP 429 Too Many Requests' }, 'ar')).toBe('✖ NETRON · مهمة #2 فشلت: Provider HTTP 429 Too Many Requests');
    expect(liveTaskLine({ kind: 'taskResult', id: 3, ok: true, text: 'SENT' }, 'ar')).toBe('✔ NETRON · مهمة #3 انتهت: SENT');
    expect(liveTaskLine({ kind: 'taskResult', id: 3, ok: true, text: 'SENT' }, 'en')).toBe('✔ NETRON · Task #3 finished: SENT');
  });

  it('marks a fabricated status and ignores other events', () => {
    expect(liveTaskLine({ kind: 'fabricated' }, 'en')).toContain('not real');
    expect(liveTaskLine({ kind: 'said', text: 'x' }, 'en')).toBeNull();
  });
});
