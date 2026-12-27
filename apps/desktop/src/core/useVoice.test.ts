import { describe, expect, it } from 'vitest';
import { createMuteHold } from './useVoice';

describe('hands-free mute hold', () => {
  it('unmutes on cleanup when the component unmounts mid-utterance', () => {
    const calls: boolean[] = [];
    const hold = createMuteHold((muted) => calls.push(muted));
    hold.mute();
    hold.dispose();
    expect(calls).toEqual([true, false]);
  });

  it('does not unmute twice or unmute what it never muted', () => {
    const calls: boolean[] = [];
    const hold = createMuteHold((muted) => calls.push(muted));
    hold.dispose();
    hold.mute();
    hold.unmute();
    hold.dispose();
    expect(calls).toEqual([true, false]);
  });
});
