import { describe, expect, it } from 'vitest';
import { healthScore } from '../views/command/panels';
import { t } from '../i18n';
import { strings } from '../i18n';

describe('health score', () => {
  it('stays perfect under normal load and drops under pressure', () => {
    expect(healthScore(20, 40)).toBe(100);
    expect(healthScore(95, 90)).toBeLessThan(60);
    expect(healthScore(100, 100)).toBeGreaterThanOrEqual(0);
  });
});

describe('ui strings', () => {
  it('has an Arabic translation for every English UI key', () => {
    expect(Object.keys(strings.en).filter((key) => !(key in strings.ar))).toEqual([]);
  });
  it('interpolates the assistant name in both languages', () => {
    expect(t('en', 'talkTo', { name: 'NETRON' })).toBe('Talk to NETRON');
    expect(t('ar', 'talkTo', { name: 'نترون' })).toContain('نترون');
  });
});

import { statusOf } from '../views/tasks/status';
import { defaultSettings, mergeSettings } from '../shared';

describe('task board columns', () => {
  it('uses the core status and falls back to done flag', () => {
    expect(statusOf({ id: '1', title: 'a', done: false, status: 'blocked' })).toBe('blocked');
    expect(statusOf({ id: '2', title: 'b', done: true })).toBe('done');
    expect(statusOf({ id: '3', title: 'c', done: false, status: 'weird' })).toBe('todo');
  });
});

describe('settings migration', () => {
  it('turns the dead browser speech engine into whisper and keeps new voice fields', () => {
    const legacy = { ...defaultSettings(), voice: { ...defaultSettings().voice, sttEngine: 'browser' } };
    const merged = mergeSettings(legacy);
    expect(merged.voice.sttEngine).toBe('whisper');
    expect(merged.voice.openaiVoice).toBe('ash');
  });
});
