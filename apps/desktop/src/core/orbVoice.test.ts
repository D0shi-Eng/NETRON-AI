import { describe, expect, it } from 'vitest';
import { orbTint, SPEAKER_COLORS } from './orbVoice';

const base = { accent: '#00e5ff', accent2: '#0077ff' };
const quiet = { you: 0, netron: 0 };

describe('orbTint', () => {
  it('keeps theme colors in silence', () => {
    expect(orbTint(base, 'idle', quiet, 0)).toMatchObject({ speaker: 'none', ...base });
  });
  it('turns warm when the user speaks live', () => {
    expect(orbTint(base, 'idle', { you: 0.6, netron: 0 }, 0)).toMatchObject({ speaker: 'you', ...SPEAKER_COLORS.you, amp: 0.6 });
  });
  it('turns violet when NETRON speaks live', () => {
    expect(orbTint(base, 'idle', { you: 0.02, netron: 0.5 }, 0)).toMatchObject({ speaker: 'netron', ...SPEAKER_COLORS.netron });
  });
  it('ignores background noise below the speech threshold', () => {
    expect(orbTint(base, 'idle', { you: 0.05, netron: 0.03 }, 0).speaker).toBe('none');
  });
  it('uses mode for the non-live voice path', () => {
    expect(orbTint(base, 'listening', quiet, 0.4).speaker).toBe('you');
    expect(orbTint(base, 'listening', quiet, 0.01).speaker).toBe('none');
    expect(orbTint(base, 'speaking', quiet, 0).speaker).toBe('netron');
  });
});
