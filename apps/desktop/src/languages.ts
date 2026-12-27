/**
 * لغات الصوت المعتمدة وأصوات edge-tts الموافقة لها.
 */

import type { VoiceLanguageId } from './shared.js';

export type { VoiceLanguageId };

export interface VoiceLanguage {
  id: VoiceLanguageId;
  labelEn: string;
  labelAr: string;
  speech: string;
  edgeMale: string;
  edgeFemale: string;
}

export const VOICE_LANGUAGES: VoiceLanguage[] = [
  { id: 'ar-SA', labelEn: 'Arabic (Saudi)', labelAr: 'العربية (السعودية)', speech: 'ar-SA', edgeMale: 'ar-SA-HamedNeural', edgeFemale: 'ar-SA-ZariyahNeural' },
  { id: 'en-US', labelEn: 'English (US)', labelAr: 'الإنجليزية (أمريكا)', speech: 'en-US', edgeMale: 'en-US-GuyNeural', edgeFemale: 'en-US-JennyNeural' },
  { id: 'en-GB', labelEn: 'English (UK)', labelAr: 'الإنجليزية (بريطانيا)', speech: 'en-GB', edgeMale: 'en-GB-RyanNeural', edgeFemale: 'en-GB-SoniaNeural' },
  { id: 'de-DE', labelEn: 'German', labelAr: 'الألمانية', speech: 'de-DE', edgeMale: 'de-DE-ConradNeural', edgeFemale: 'de-DE-KatjaNeural' },
  { id: 'fr-FR', labelEn: 'French', labelAr: 'الفرنسية', speech: 'fr-FR', edgeMale: 'fr-FR-HenriNeural', edgeFemale: 'fr-FR-DeniseNeural' },
  { id: 'es-ES', labelEn: 'Spanish', labelAr: 'الإسبانية', speech: 'es-ES', edgeMale: 'es-ES-AlvaroNeural', edgeFemale: 'es-ES-ElviraNeural' },
  { id: 'it-IT', labelEn: 'Italian', labelAr: 'الإيطالية', speech: 'it-IT', edgeMale: 'it-IT-DiegoNeural', edgeFemale: 'it-IT-ElsaNeural' },
  { id: 'nl-NL', labelEn: 'Dutch', labelAr: 'الهولندية', speech: 'nl-NL', edgeMale: 'nl-NL-MaartenNeural', edgeFemale: 'nl-NL-FennaNeural' },
  { id: 'zh-CN', labelEn: 'Chinese', labelAr: 'الصينية', speech: 'zh-CN', edgeMale: 'zh-CN-YunxiNeural', edgeFemale: 'zh-CN-XiaoxiaoNeural' },
  { id: 'ja-JP', labelEn: 'Japanese', labelAr: 'اليابانية', speech: 'ja-JP', edgeMale: 'ja-JP-KeitaNeural', edgeFemale: 'ja-JP-NanamiNeural' },
  { id: 'ko-KR', labelEn: 'Korean', labelAr: 'الكورية', speech: 'ko-KR', edgeMale: 'ko-KR-InJoonNeural', edgeFemale: 'ko-KR-SunHiNeural' },
];

export function voiceLanguage(id: VoiceLanguageId): VoiceLanguage {
  return VOICE_LANGUAGES.find((language) => language.id === id) ?? VOICE_LANGUAGES[2];
}

export function edgeVoiceFor(id: VoiceLanguageId, gender: 'female' | 'male', override: string): string {
  if (override.trim()) return override.trim();
  const language = voiceLanguage(id);
  return gender === 'female' ? language.edgeFemale : language.edgeMale;
}
