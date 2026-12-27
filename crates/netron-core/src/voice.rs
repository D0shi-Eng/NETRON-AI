/**
 * لغات الصوت وكشف التصفيق المزدوج من طاقة الإطارات.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceLanguage {
    pub id: &'static str,
    pub label_en: &'static str,
    pub label_ar: &'static str,
    pub edge_male: &'static str,
    pub edge_female: &'static str,
}

pub const VOICE_LANGUAGES: &[VoiceLanguage] = &[
    VoiceLanguage { id: "ar-SA", label_en: "Arabic (Saudi)", label_ar: "العربية (السعودية)", edge_male: "ar-SA-HamedNeural", edge_female: "ar-SA-ZariyahNeural" },
    VoiceLanguage { id: "en-US", label_en: "English (US)", label_ar: "الإنجليزية (أمريكا)", edge_male: "en-US-GuyNeural", edge_female: "en-US-JennyNeural" },
    VoiceLanguage { id: "en-GB", label_en: "English (UK)", label_ar: "الإنجليزية (بريطانيا)", edge_male: "en-GB-RyanNeural", edge_female: "en-GB-SoniaNeural" },
    VoiceLanguage { id: "de-DE", label_en: "German", label_ar: "الألمانية", edge_male: "de-DE-ConradNeural", edge_female: "de-DE-KatjaNeural" },
    VoiceLanguage { id: "fr-FR", label_en: "French", label_ar: "الفرنسية", edge_male: "fr-FR-HenriNeural", edge_female: "fr-FR-DeniseNeural" },
    VoiceLanguage { id: "es-ES", label_en: "Spanish", label_ar: "الإسبانية", edge_male: "es-ES-AlvaroNeural", edge_female: "es-ES-ElviraNeural" },
    VoiceLanguage { id: "it-IT", label_en: "Italian", label_ar: "الإيطالية", edge_male: "it-IT-DiegoNeural", edge_female: "it-IT-ElsaNeural" },
    VoiceLanguage { id: "nl-NL", label_en: "Dutch", label_ar: "الهولندية", edge_male: "nl-NL-MaartenNeural", edge_female: "nl-NL-FennaNeural" },
    VoiceLanguage { id: "zh-CN", label_en: "Chinese", label_ar: "الصينية", edge_male: "zh-CN-YunxiNeural", edge_female: "zh-CN-XiaoxiaoNeural" },
    VoiceLanguage { id: "ja-JP", label_en: "Japanese", label_ar: "اليابانية", edge_male: "ja-JP-KeitaNeural", edge_female: "ja-JP-NanamiNeural" },
    VoiceLanguage { id: "ko-KR", label_en: "Korean", label_ar: "الكورية", edge_male: "ko-KR-InJoonNeural", edge_female: "ko-KR-SunHiNeural" },
];

/// صوت عصبي في معرض الأصوات.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryVoice {
    pub id: &'static str,
    pub locale: &'static str,
    pub gender: &'static str,
    pub label: &'static str,
    /// يتكلم عدة لغات بنفس الصوت (يصلح للعربية والإنجليزية معاً).
    pub multilingual: bool,
}

const fn gv(id: &'static str, locale: &'static str, gender: &'static str, label: &'static str, multilingual: bool) -> GalleryVoice {
    GalleryVoice { id, locale, gender, label, multilingual }
}

/// أصوات مختارة بعناية من محرك إيدج العصبي المجاني.
pub const VOICE_GALLERY: &[GalleryVoice] = &[
    gv("ar-SA-HamedNeural", "ar-SA", "male", "Hamed · Saudi", false),
    gv("ar-SA-ZariyahNeural", "ar-SA", "female", "Zariyah · Saudi", false),
    gv("ar-AE-HamdanNeural", "ar-AE", "male", "Hamdan · Emirati", false),
    gv("ar-AE-FatimaNeural", "ar-AE", "female", "Fatima · Emirati", false),
    gv("ar-EG-ShakirNeural", "ar-EG", "male", "Shakir · Egyptian", false),
    gv("en-US-AndrewMultilingualNeural", "en-US", "male", "Andrew · Multilingual", true),
    gv("en-US-BrianMultilingualNeural", "en-US", "male", "Brian · Multilingual", true),
    gv("en-US-AvaMultilingualNeural", "en-US", "female", "Ava · Multilingual", true),
    gv("en-US-EmmaMultilingualNeural", "en-US", "female", "Emma · Multilingual", true),
    gv("en-GB-RyanNeural", "en-GB", "male", "Ryan · British", false),
    gv("en-GB-ThomasNeural", "en-GB", "male", "Thomas · British", false),
    gv("en-GB-SoniaNeural", "en-GB", "female", "Sonia · British", false),
    gv("en-GB-LibbyNeural", "en-GB", "female", "Libby · British", false),
    gv("en-US-ChristopherNeural", "en-US", "male", "Christopher · US", false),
    gv("en-US-JennyNeural", "en-US", "female", "Jenny · US", false),
    gv("de-DE-ConradNeural", "de-DE", "male", "Conrad · German", false),
    gv("de-DE-KatjaNeural", "de-DE", "female", "Katja · German", false),
    gv("fr-FR-HenriNeural", "fr-FR", "male", "Henri · French", false),
    gv("fr-FR-DeniseNeural", "fr-FR", "female", "Denise · French", false),
    gv("es-ES-AlvaroNeural", "es-ES", "male", "Alvaro · Spanish", false),
    gv("es-ES-ElviraNeural", "es-ES", "female", "Elvira · Spanish", false),
    gv("it-IT-DiegoNeural", "it-IT", "male", "Diego · Italian", false),
    gv("it-IT-ElsaNeural", "it-IT", "female", "Elsa · Italian", false),
    gv("nl-NL-MaartenNeural", "nl-NL", "male", "Maarten · Dutch", false),
    gv("nl-NL-FennaNeural", "nl-NL", "female", "Fenna · Dutch", false),
    gv("zh-CN-YunxiNeural", "zh-CN", "male", "Yunxi · Mandarin", false),
    gv("zh-CN-XiaoxiaoNeural", "zh-CN", "female", "Xiaoxiao · Mandarin", false),
    gv("ja-JP-KeitaNeural", "ja-JP", "male", "Keita · Japanese", false),
    gv("ja-JP-NanamiNeural", "ja-JP", "female", "Nanami · Japanese", false),
    gv("ko-KR-InJoonNeural", "ko-KR", "male", "InJoon · Korean", false),
    gv("ko-KR-SunHiNeural", "ko-KR", "female", "SunHi · Korean", false),
];

fn prefix(locale: &str) -> &str {
    locale.get(..2).unwrap_or(locale)
}

/// يختار الصوت للغة الرد: الصوت المحدد يُستخدم إن كان متعدد اللغات أو من نفس اللغة،
/// وإلا الصوت الافتراضي للغة الرد وجنس الصوت. هذا يمنع قراءة العربية بصوت إنجليزي.
pub fn edge_voice(language: &str, gender: &str, override_voice: &str) -> String {
    let chosen = override_voice.trim();
    if !chosen.is_empty() {
        // الأصوات متعددة اللغات إنجليزية الأصل: تنطق العربية بلكنة ركيكة، فلا تُستخدم للعربية
        let multilingual = chosen.contains("Multilingual") && prefix(language) != "ar";
        if multilingual || prefix(chosen) == prefix(language) {
            return chosen.to_string();
        }
    }
    let lang = VOICE_LANGUAGES
        .iter()
        .find(|item| item.id == language)
        .or_else(|| VOICE_LANGUAGES.iter().find(|item| prefix(item.id) == prefix(language)))
        .unwrap_or(&VOICE_LANGUAGES[2]);
    if gender == "female" { lang.edge_female } else { lang.edge_male }.to_string()
}

pub fn wake_phrases(name: &str, extra: &[String]) -> Vec<String> {
    let mut phrases = Vec::new();
    let trimmed = name.trim().to_lowercase();
    if !trimmed.is_empty() {
        phrases.push(trimmed.clone());
    }
    if trimmed == "netron" {
        // تهجئات يكتبها الهمس فعلاً لاسم نترون بالعربية والإنجليزية
        for variant in ["نيترون", "نترون", "نيترن", "نيوترون", "ناترون", "neutron", "netrun", "net ron", "natron", "nitron"] {
            phrases.push(variant.into());
        }
    }
    for phrase in extra {
        let value = phrase.trim().to_lowercase();
        if !value.is_empty() && !phrases.contains(&value) {
            phrases.push(value);
        }
    }
    phrases
}

/// ذروتان قصيرتان بعد صمت، بينهما نافذة زمنية، تُعد تصفيقاً مزدوجاً.
/// القيم هي جذر متوسط الطاقة لكل إطار مدته 20 مللي ثانية.
pub fn detect_double_clap(energies: &[f32], sensitivity: f32) -> bool {
    if energies.len() < 8 {
        return false;
    }
    let sensitivity = sensitivity.clamp(0.05, 1.0);
    let threshold = 0.05 + (1.0 - sensitivity) * 0.28;
    let mut peaks = Vec::new();
    for i in 2..energies.len().saturating_sub(1) {
        let start = i.saturating_sub(6);
        let prev = &energies[start..i];
        let avg = prev.iter().sum::<f32>() / prev.len().max(1) as f32;
        let loud = energies[i] > threshold && energies[i] > energies[i - 1] && energies[i] >= energies[i + 1];
        if loud && energies[i] > avg * 3.2 && energies[i] > 0.04 && peaks.last().copied().is_none_or(|last: usize| i - last > 3) {
            peaks.push(i);
        }
    }
    let min_gap = 8; // نحو 160 مللي ثانية
    let max_gap = 37; // نحو 750 مللي ثانية
    peaks.windows(2).any(|pair| {
        let gap = pair[1] - pair[0];
        gap >= min_gap && gap <= max_gap
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_supported_language_has_two_neural_voices() {
        let ids = ["ar-SA", "en-US", "en-GB", "de-DE", "fr-FR", "es-ES", "it-IT", "nl-NL", "zh-CN", "ja-JP", "ko-KR"];
        assert_eq!(VOICE_LANGUAGES.len(), ids.len());
        for id in ids {
            let male = edge_voice(id, "male", "");
            let female = edge_voice(id, "female", "");
            assert!(male.contains(id), "{male}");
            assert!(female.contains(id), "{female}");
            assert_ne!(male, female);
        }
        assert_eq!(edge_voice("en-GB", "male", "en-GB-LibbyNeural"), "en-GB-LibbyNeural");
    }

    #[test]
    fn clap_accepts_two_spikes_and_ignores_one() {
        let mut once = vec![0.01; 40];
        once[8] = 0.8;
        assert!(!detect_double_clap(&once, 0.6));
        let mut twice = vec![0.01; 50];
        twice[6] = 0.9;
        twice[22] = 0.85;
        assert!(detect_double_clap(&twice, 0.6));
    }

    #[test]
    fn default_name_wakes_in_arabic_spelling() {
        let phrases = wake_phrases("NETRON", &[]);
        assert!(phrases.iter().any(|phrase| phrase == "نيترون"));
    }
}

#[cfg(test)]
mod voice_pick_tests {
    use super::*;

    #[test]
    fn english_override_does_not_read_arabic() {
        assert_eq!(edge_voice("ar-SA", "male", "en-GB-RyanNeural"), "ar-SA-HamedNeural");
        assert_eq!(edge_voice("en-GB", "male", "en-GB-ThomasNeural"), "en-GB-ThomasNeural");
        // متعدد اللغات لا يقرأ العربية (لكنة ركيكة) لكنه يقرأ الألمانية
        assert_eq!(edge_voice("ar-SA", "male", "en-US-AndrewMultilingualNeural"), "ar-SA-HamedNeural");
        assert_eq!(edge_voice("de-DE", "male", "en-US-AndrewMultilingualNeural"), "en-US-AndrewMultilingualNeural");
    }
}
