import { describe, expect, it } from 'vitest';
import { VOICE_LANGUAGES, edgeVoiceFor } from './languages';
import type { VoiceLanguageId } from './shared';

const REQUIRED = ['ar-SA', 'en-US', 'en-GB', 'de-DE', 'fr-FR', 'es-ES', 'it-IT', 'nl-NL', 'zh-CN', 'ja-JP', 'ko-KR'];

describe('voice map', () => {
  it('maps a male and a female neural voice for every supported language', () => {
    expect(VOICE_LANGUAGES.map((language) => language.id)).toEqual(REQUIRED);
    for (const id of REQUIRED) {
      const male = edgeVoiceFor(id as VoiceLanguageId, 'male', '');
      const female = edgeVoiceFor(id as VoiceLanguageId, 'female', '');
      expect(male.startsWith(id)).toBe(true);
      expect(female.startsWith(id)).toBe(true);
      expect(male).not.toBe(female);
    }
  });
});
