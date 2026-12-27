/**
 * العقد المشترك الذي تستقبله كل صفحة: المخزن، الصوت، اللغة، والتنقل.
 */

import type { NetronStore } from '../core/useNetron';
import type { VoiceControl } from '../core/useVoice';
import type { OutgoingImage, ViewId } from '../core/types';
import type { Lang } from '../i18n';
import type { NetronSettings } from '../shared';
import type { UiPrefs } from '../core/prefs';
import type { CharacterControl } from '../core/character';
import type { LiveControl } from '../core/useLive';

export interface ViewProps {
  store: NetronStore;
  settings: NetronSettings;
  voice: VoiceControl;
  lang: Lang;
  name: string;
  go: (view: ViewId) => void;
  /** يرسل سؤالاً للمساعد وينطق الرد إذا كان النطق مفعلاً. */
  send: (message: string, images?: OutgoingImage[]) => void;
  prefs: UiPrefs;
  setPrefs: (next: Partial<UiPrefs>) => void;
  character: CharacterControl;
  /** المحادثة الحية (Gemini Live). */
  live: LiveControl;
  /** هل تُرى النافذة الآن (توقف الرسم حين لا تُرى). */
  visible: boolean;
}
