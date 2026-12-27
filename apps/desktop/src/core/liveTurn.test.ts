import { describe, expect, it } from 'vitest';
import type { ChatLine } from './types';
import { withLiveTurn } from './useConversations';

const line = (role: ChatLine['role'], text: string): ChatLine => ({ role, text });

describe('reopening a conversation during its turn', () => {
  const earlier = [line('user', 'hi'), line('assistant', 'hello')];
  const live = [line('user', 'list files'), line('tool', 'list_dir')];

  it('does not repeat what the core already recorded', () => {
    expect(withLiveTurn([...earlier, line('user', 'list files'), line('assistant', 'I will look')], live)).toEqual([...earlier, ...live]);
  });
  it('keeps everything when nothing was recorded or nothing runs', () => {
    expect(withLiveTurn(earlier, live)).toEqual([...earlier, ...live]);
    expect(withLiveTurn(earlier, [])).toEqual(earlier);
  });
});
