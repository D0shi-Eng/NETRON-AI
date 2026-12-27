import { describe, expect, it } from 'vitest';
import { integrationRows, onlineCount } from './integrations';

const state = (rows: ReturnType<typeof integrationRows>, name: string) => rows.find((r) => r.name === name)?.state;

describe('integrationRows', () => {
  it('local servers are not online just because a URL is configured', () => {
    const rows = integrationRows({ telegramEnabled: false, keys: [], detected: [] });
    expect(state(rows, 'Ollama')).toBe('offline');
    expect(state(rows, 'LM Studio')).toBe('offline');
    expect(onlineCount(rows)).toBe(0);
  });

  it('local server is online only when detection found it', () => {
    const rows = integrationRows({ telegramEnabled: false, keys: [], detected: ['ollama'] });
    expect(state(rows, 'Ollama')).toBe('online');
    expect(state(rows, 'LM Studio')).toBe('offline');
    expect(onlineCount(rows)).toBe(1);
  });

  it('shows checking before detection finishes', () => {
    const rows = integrationRows({ telegramEnabled: false, keys: [], detected: null });
    expect(state(rows, 'Ollama')).toBe('checking');
  });

  it('a saved API key is "key saved", never online', () => {
    const rows = integrationRows({ telegramEnabled: true, keys: ['anthropic', 'telegram'], detected: [] });
    expect(state(rows, 'Claude API')).toBe('keySaved');
    expect(state(rows, 'OpenAI API')).toBe('noKey');
    expect(state(rows, 'Telegram')).toBe('enabled');
    expect(onlineCount(rows)).toBe(0);
  });
});
