/**
 * تفضيلات واجهة محلية لا تخص النواة (تُحفظ في التخزين المحلي للنافذة فقط).
 */

import { useCallback, useState } from 'react';

const KEY = 'netron.ui.prefs';

export interface UiPrefs {
  speakReplies: boolean;
  /** معرّفات لوحات مركز القيادة المخفية. */
  hiddenPanels: string[];
  /** عرض الشخصية المخصصة بدل البلورة. */
  useCharacter: boolean;
}

const DEFAULTS: UiPrefs = { speakReplies: true, hiddenPanels: [], useCharacter: false };

function read(): UiPrefs {
  try {
    return { ...DEFAULTS, ...(JSON.parse(localStorage.getItem(KEY) || '{}') as Partial<UiPrefs>) };
  } catch {
    return DEFAULTS;
  }
}

export function usePrefs(): [UiPrefs, (next: Partial<UiPrefs>) => void] {
  const [prefs, setPrefs] = useState<UiPrefs>(read);
  const update = useCallback((next: Partial<UiPrefs>) => {
    setPrefs((prev) => {
      const merged = { ...prev, ...next };
      localStorage.setItem(KEY, JSON.stringify(merged));
      return merged;
    });
  }, []);
  return [prefs, update];
}
