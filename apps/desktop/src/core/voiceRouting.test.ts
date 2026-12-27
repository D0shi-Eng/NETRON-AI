import { describe, expect, it } from 'vitest';
import { owner, route } from './voiceRouting';

describe('one microphone owner at a time', () => {
  it('gives the microphone to Gemini Live over everything else', () => {
    expect(owner(true, true)).toBe('live');
    expect(owner(false, true)).toBe('conversation');
    expect(owner(false, false)).toBe('hands-free');
  });

  it('hands-free events are ignored while Live or a manual conversation listens', () => {
    const wake = { type: 'wake' as const, text: 'يا نيترون كم الساعة', command: 'كم الساعة' };
    expect(route(wake, 'live', false)).toEqual({ kind: 'ignore' });
    expect(route(wake, 'conversation', false)).toEqual({ kind: 'ignore' });
    expect(route(wake, 'hands-free', false)).toEqual({ kind: 'ask', text: 'كم الساعة' });
  });

  it('a bare wake word or a clap greets, a follow-up command asks', () => {
    expect(route({ type: 'wake', text: 'نيترون', command: '' }, 'hands-free', false)).toEqual({ kind: 'greet' });
    expect(route({ type: 'clap' }, 'hands-free', false)).toEqual({ kind: 'greet' });
    expect(route({ type: 'clap' }, 'hands-free', true)).toEqual({ kind: 'ignore' });
    expect(route({ type: 'command', text: ' وكم الحرارة؟ ' }, 'hands-free', false)).toEqual({ kind: 'ask', text: 'وكم الحرارة؟' });
    expect(route({ type: 'error', message: 'No microphone' }, 'live', false)).toEqual({ kind: 'note', text: 'No microphone' });
    // حدث حالة لا يُرسل للمساعد ولا يُسقط الواجهة
    expect(route({ type: 'listening', device: 'Mic' }, 'hands-free', false)).toEqual({ kind: 'ignore' });
  });
});

describe('Gemini Live chosen as the voice', () => {
  it('the wake word opens Gemini with the spoken command and nothing else answers', () => {
    expect(route({ type: 'wake', text: 'يا نيترون كم الساعة', command: 'كم الساعة' }, 'hands-free', false, true)).toEqual({ kind: 'live', opening: 'كم الساعة' });
    expect(route({ type: 'clap' }, 'hands-free', false, true)).toEqual({ kind: 'live', opening: '' });
    // أثناء الجلسة نفسها: Gemini يسمع، والاستماع الدائم لا يتدخل
    expect(route({ type: 'wake', text: 'نيترون', command: '' }, 'live', false, true)).toEqual({ kind: 'ignore' });
  });
});
