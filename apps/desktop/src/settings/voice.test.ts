import { describe, expect, it } from 'vitest';
import { defaultSettings, mergeSettings } from '../shared';
describe('live voice settings', () => {
  it('old settings files get live defaults and drop removed fields', () => {
    const merged = mergeSettings({ live: { engine: 'local', endSilenceMs: 640, geminiVoice: 'Puck' } });
    expect(merged.live).toEqual({ ...defaultSettings().live, geminiVoice: 'Puck' });
    expect('engine' in merged.live).toBe(false);
  });

  it('keeps valid task brain choices', () => {
    expect(mergeSettings({ live: { taskBrain: 'claude-cli' } }).live.taskBrain).toBe('claude-cli');
    expect(mergeSettings({ live: { taskBrain: 'skynet' } }).live.taskBrain).toBe('none');
  });
});

import { cleanReplyLanguages } from '../shared';

describe('reply languages', () => {
  it('keeps known unique codes in order and never ends empty', () => {
    expect(cleanReplyLanguages(['en', 'ar', 'en', 'xx'])).toEqual(['en', 'ar']);
    expect(cleanReplyLanguages([])).toEqual(['ar', 'en']);
    expect(cleanReplyLanguages(undefined)).toEqual(['ar', 'en']);
  });
});

import { chooseModel } from '../shared';

describe('choosing a model on the Models page', () => {
  it('makes it the task brain too (was: brain stayed on Codex while the owner chose Gemini)', () => {
    const s = mergeSettings({ live: { taskBrain: 'codex-cli' } });
    const next = chooseModel(s, 'gemini', 'gemini-3.5-flash-lite');
    expect(next.providers.active).toEqual({ providerId: 'gemini', model: 'gemini-3.5-flash-lite' });
    expect(next.live.taskBrain).toBe('provider');
  });
});
