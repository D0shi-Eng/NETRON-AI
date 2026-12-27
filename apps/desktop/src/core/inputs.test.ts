import { describe, expect, it } from 'vitest';
import { hotkeyOf } from './hotkeyText';
import { parseTelegramIds } from './telegramIds';
import { mergeApprovals } from './useNetron';
import { strings } from '../i18n';

describe('telegram ids', () => {
  it('reads several ids and reports what is not one instead of merging or dropping it', () => {
    expect(parseTelegramIds('123456789, 987654321 555')).toEqual({ ids: [123456789, 987654321, 555], invalid: [] });
    // رقم أكبر من الآمن كان يصل النواة 1e+26 فترفض الإعدادات كلها
    expect(parseTelegramIds('123456789987654321555111222, -4, abc, 7')).toEqual({ ids: [7], invalid: ['123456789987654321555111222', '-4', 'abc'] });
    expect(parseTelegramIds('  ')).toEqual({ ids: [], invalid: [] });
  });
});

describe('hotkey capture', () => {
  const press = (code: string, mods: Partial<Record<'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey', boolean>> = {}) =>
    hotkeyOf({ code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods });
  it('writes the format the shell parses and waits for a full combination', () => {
    expect(press('Space', { ctrlKey: true, shiftKey: true })).toBe('Ctrl+Shift+Space');
    expect(press('KeyK', { altKey: true })).toBe('Alt+K');
    expect(press('F9')).toBe('F9');
    expect(press('ControlLeft', { ctrlKey: true })).toBeNull();
    expect(press('KeyK')).toBeNull();
  });
});

describe('approval cards after a reload', () => {
  const card = (id: string) => ({ id, summary: id, detail: id, risk: 'moderate' });
  it('keeps what the core still waits for, adds late arrivals, and never revives a closed card', () => {
    const arrived = new Map([['old', 10], ['late', 60]]);
    const shown = [card('old'), card('late')];
    expect(mergeApprovals([card('core'), card('closed')], shown, arrived, 50, new Set(['closed'])).map((a) => a.id)).toEqual(['core', 'late']);
  });
});

describe('translations', () => {
  it('match key for key, with the same placeholders', () => {
    expect(Object.keys(strings.ar).sort()).toEqual(Object.keys(strings.en).sort());
    const holes = (text: string) => (text.match(/\{\{\w+\}\}/g) ?? []).sort();
    for (const key of Object.keys(strings.en)) expect(holes(strings.ar[key]), key).toEqual(holes(strings.en[key]));
  });
});
