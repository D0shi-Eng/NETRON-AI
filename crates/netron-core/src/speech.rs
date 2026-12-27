/**
 * نطق عصبي مدمج. لا يحتاج تثبيت edge-tts ولا بايثون.
 * المسار الأساسي يتصل بواجهة القراءة الجهرية في إيدج عبر مقبس ويب.
 * ويندوز SAPI احتياط أخير، ومفاتيح أوبن إيه آي وإليفِن لابز اختيارية.
 */
use crate::voice::{edge_voice, VOICE_LANGUAGES};
use msedge_tts::tts::SpeechConfig;

pub fn sample_phrase(language: &str) -> &'static str {
    match language {
        "ar-SA" => "نترون جاهز. الصوت يعمل من داخل التطبيق.",
        "en-US" => "NETRON is online. Speech is running inside the app.",
        "en-GB" => "NETRON is online. Speech is running inside the app.",
        "de-DE" => "NETRON ist bereit. Die Stimme läuft in der Anwendung.",
        "fr-FR" => "NETRON est prêt. La voix tourne dans l'application.",
        "es-ES" => "NETRON está listo. La voz funciona dentro de la aplicación.",
        "it-IT" => "NETRON è pronto. La voce funziona dentro l'applicazione.",
        "nl-NL" => "NETRON is gereed. De stem draait in de toepassing.",
        "zh-CN" => "NETRON 已就绪。语音在应用内部运行。",
        "ja-JP" => "NETRON の準備ができました。音声はアプリ内で動いています。",
        "ko-KR" => "NETRON 준비되었습니다. 음성은 앱 안에서 재생됩니다.",
        _ => "NETRON is online.",
    }
}

pub fn xml_escape(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_control() || *ch == '\n' || *ch == '\t')
        .take(1_200)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// نص داخل علامتي اقتباس مفردتين في PowerShell. PowerShell يعدّ ‎‘ ’ ‚ ‛‎ علامات اقتباس مفردة أيضاً،
/// فكان رد يحوي ‎’‎ ينهي النص وينفّذ ما بعده كأمر.
fn ps_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        if matches!(ch, '\'' | '\u{2018}'..='\u{201b}') {
            out.push(ch);
        }
        out.push(ch);
    }
    out
}

/// يبني نص باورشل الذي يكتب ملفاً صوتياً عبر أصوات SAPI المثبتة، ومنها Zira.
pub fn sapi_script(text: &str, wav: &std::path::Path) -> String {
    let spoken = ps_quoted(text);
    let path = ps_quoted(&wav.display().to_string());
    format!(
        "Add-Type -AssemblyName System.Speech; $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer; $synth.SetOutputToWaveFile('{path}'); $synth.Speak('{spoken}'); $synth.Dispose()"
    )
}

pub async fn synthesize_edge(text: &str, voice: &str, rate: f64, pitch: f64) -> Result<Vec<u8>, String> {
    synthesize_edge_format(text, voice, rate, pitch, "audio-24khz-48kbitrate-mono-mp3").await
}

/// مثل `synthesize_edge` مع اختيار صيغة الصوت (مثل `riff-24khz-16bit-mono-pcm` للبث الحي بلا فك MP3).
pub async fn synthesize_edge_format(text: &str, voice: &str, rate: f64, pitch: f64, format: &str) -> Result<Vec<u8>, String> {
    let spoken = xml_escape(text);
    if spoken.trim().is_empty() {
        return Err("Nothing to speak.".into());
    }
    let mut client = crate::duplex::tts::edge_connect().await?;
    let config = SpeechConfig {
        voice_name: voice.to_string(),
        audio_format: format.into(),
        pitch: (pitch.clamp(-20.0, 20.0) * 2.0) as i32,
        rate: (((rate.clamp(0.5, 1.6) - 1.0) * 100.0).round() as i32).clamp(-50, 60),
        volume: 0,
    };
    let audio = crate::duplex::tts::within(crate::duplex::tts::EDGE_TIMEOUT, "Edge speech", client.synthesize(&spoken, &config)).await?;
    if audio.audio_bytes.len() < 64 {
        return Err("Edge speech returned an empty clip.".into());
    }
    Ok(audio.audio_bytes)
}

/// أصوات gpt-4o-mini-tts المدعومة.
pub const OPENAI_VOICES: [&str; 11] = ["ash", "ballad", "coral", "echo", "sage", "verse", "onyx", "alloy", "fable", "nova", "shimmer"];

/// نطق OpenAI بنموذج gpt-4o-mini-tts: طبيعي جداً ومتعدد اللغات، ويقبل تعليمات النبرة.
pub async fn synthesize_openai(api_key: &str, text: &str, voice: &str, style: &str) -> Result<Vec<u8>, String> {
    let voice = if OPENAI_VOICES.contains(&voice) { voice } else { "ash" };
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build().map_err(|err| err.to_string())?;
    let mut audio = Vec::new();
    for part in crate::utter::chunks(text, 3_500) {
        let mut body = serde_json::json!({ "model": "gpt-4o-mini-tts", "voice": voice, "input": part, "response_format": "mp3" });
        if !style.trim().is_empty() {
            body["instructions"] = serde_json::Value::String(style.trim().to_string());
        }
        let response = client.post("https://api.openai.com/v1/audio/speech").bearer_auth(api_key).json(&body).send().await.map_err(|err| err.to_string())?;
        let status = response.status();
        let bytes = response.bytes().await.map_err(|err| err.to_string())?;
        if !status.is_success() {
            return Err(format!("OpenAI speech HTTP {status}: {}", String::from_utf8_lossy(&bytes).chars().take(200).collect::<String>()));
        }
        audio.extend_from_slice(&bytes);
    }
    if audio.len() < 64 {
        return Err("OpenAI speech returned an empty clip.".into());
    }
    Ok(audio)
}

/// صوت من ElevenLabs بالصوت والنموذج المختارين (MP3).
pub async fn synthesize_eleven(api_key: &str, text: &str, voice_id: &str, model: &str) -> Result<Vec<u8>, String> {
    let voice_id = voice_id.trim();
    if voice_id.is_empty() || !voice_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Choose a valid ElevenLabs voice ID.".into());
    }
    let model = if model.trim().is_empty() { "eleven_flash_v2_5" } else { model.trim() };
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(40)).build().map_err(|err| err.to_string())?;
    let response = client
        .post(format!("https://api.elevenlabs.io/v1/text-to-speech/{voice_id}?output_format=mp3_44100_128"))
        .header("xi-api-key", api_key)
        .json(&serde_json::json!({ "text": text.chars().take(4500).collect::<String>(), "model_id": model }))
        .send()
        .await
        .map_err(|err| err.to_string())?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!("ElevenLabs HTTP {status}: {}", eleven_error(&bytes)));
    }
    if bytes.len() < 64 {
        return Err("ElevenLabs returned an empty clip.".into());
    }
    Ok(bytes.to_vec())
}

/// رسالة الخطأ المقروءة من رد ElevenLabs (detail.message أو detail النصي).
fn eleven_error(body: &[u8]) -> String {
    let value: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    value["detail"]["message"].as_str().or_else(|| value["detail"].as_str()).unwrap_or("request failed").chars().take(240).collect()
}

/// صوت في حساب ElevenLabs.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ElevenVoice {
    pub voice_id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub preview_url: String,
}

/// يحلل رد GET /v1/voices.
pub fn parse_eleven_voices(value: &serde_json::Value) -> Vec<ElevenVoice> {
    value["voices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let labels = v["labels"].as_object().map(|m| m.values().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" · ")).unwrap_or_default();
            Some(ElevenVoice {
                voice_id: v["voice_id"].as_str()?.to_string(),
                name: v["name"].as_str().unwrap_or("Voice").to_string(),
                category: v["category"].as_str().unwrap_or("").to_string(),
                description: labels,
                preview_url: v["preview_url"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect()
}

/// أصوات الحساب (المضافة من المكتبة والمستنسخة والجاهزة).
pub async fn eleven_voices(api_key: &str) -> Result<Vec<ElevenVoice>, String> {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().map_err(|err| err.to_string())?;
    let response = client.get("https://api.elevenlabs.io/v1/voices").header("xi-api-key", api_key).send().await.map_err(|err| err.to_string())?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!("ElevenLabs HTTP {status}: {}", eleven_error(&bytes)));
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|err| err.to_string())?;
    Ok(parse_eleven_voices(&value))
}

/// ملف مؤقت يُحذف مهما كانت النتيجة (كان يبقى في TEMP بنص الرد عند الفشل).
pub(crate) struct TempAudio(pub std::path::PathBuf);

impl TempAudio {
    pub(crate) fn new(engine: &str) -> Self {
        Self(std::env::temp_dir().join(format!("netron-{engine}-{}.wav", uuid::Uuid::new_v4())))
    }
}

impl Drop for TempAudio {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// أقصى زمن لأداة نطق محلية.
pub(crate) const LOCAL_TTS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

pub async fn synthesize_sapi(text: &str) -> Result<Vec<u8>, String> {
    if !cfg!(windows) {
        return Err("Windows speech is only available on Windows. This PC can still use the built-in Edge voice.".into());
    }
    let file = TempAudio::new("sapi");
    let script = sapi_script(text, &file.0);
    use crate::job::NoWindow;
    let mut command = tokio::process::Command::new("powershell.exe");
    command.no_window().args(["-NoProfile", "-NonInteractive", "-Command", &script]).stdin(std::process::Stdio::null()).kill_on_drop(true);
    let status = tokio::time::timeout(LOCAL_TTS_TIMEOUT, command.status())
        .await
        .map_err(|_| "Windows speech did not finish in time.".to_string())?
        .map_err(|err| err.to_string())?;
    if !status.success() {
        return Err("Windows SAPI did not produce audio.".into());
    }
    let bytes = tokio::fs::read(&file.0).await.map_err(|err| err.to_string())?;
    if bytes.len() < 64 {
        return Err("Windows SAPI wrote an empty file.".into());
    }
    Ok(bytes)
}

pub fn looks_like_audio(bytes: &[u8]) -> bool {
    bytes.len() > 64 && (bytes.starts_with(b"ID3") || bytes.starts_with(b"RIFF") || bytes.first() == Some(&0xFF))
}

pub fn language_ids() -> Vec<&'static str> {
    VOICE_LANGUAGES.iter().map(|item| item.id).collect()
}

pub fn voice_for(language: &str, gender: &str, override_voice: &str) -> String {
    edge_voice(language, gender, override_voice)
}

#[cfg(test)]
mod eleven_tests {
    use super::*;

    #[test]
    fn smart_quotes_cannot_end_the_powershell_string() {
        let script = sapi_script("a\u{2019}); Start-Process calc; (\u{2018}b 'c'", std::path::Path::new("x.wav"));
        assert!(script.contains("a\u{2019}\u{2019}); Start-Process calc; (\u{2018}\u{2018}b ''c''"), "{script}");
    }

    #[test]
    fn parses_account_voices_with_labels() {
        let value = serde_json::json!({"voices":[{"voice_id":"abc123","name":"Adam","category":"premade","labels":{"accent":"american","gender":"male"},"preview_url":"https://x/p.mp3"},{"name":"broken"}]});
        let voices = parse_eleven_voices(&value);
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].voice_id, "abc123");
        assert!(voices[0].description.contains("american"));
        assert_eq!(eleven_error(br#"{"detail":{"message":"Invalid API key"}}"#), "Invalid API key");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_markup_and_builds_a_sapi_script() {
        assert!(xml_escape("a <b> & c").contains("&lt;b&gt;"));
        let script = sapi_script("it's ready", std::path::Path::new(r"C:\Temp\netron.wav"));
        assert!(script.contains("System.Speech"));
        assert!(script.contains("it''s ready"));
        assert!(script.contains(r"C:\Temp\netron.wav"));
    }

    #[test]
    fn temporary_speech_files_never_stay_behind() {
        let file = TempAudio::new("test");
        std::fs::write(&file.0, b"spoken reply").unwrap();
        let path = file.0.clone();
        drop(file);
        assert!(!path.exists());
    }

    #[tokio::test]
    #[ignore = "needs network"]
    async fn each_language_returns_a_real_clip() {
        for language in language_ids() {
            let voice = voice_for(language, "female", "");
            let audio = synthesize_edge(sample_phrase(language), &voice, 1.0, 0.0).await.unwrap_or_else(|err| panic!("{language} {voice}: {err}"));
            assert!(looks_like_audio(&audio), "{language} produced {} bytes", audio.len());
        }
    }
}

#[cfg(test)]
mod live_voice {
    /// تشخيص حي: `cargo test -p netron-core live_voice -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs network"]
    async fn live_voice_matrix() {
        for v in crate::voice::VOICE_GALLERY {
            let text = if v.locale.starts_with("ar") || v.multilingual { "مرحباً، أنا نترون." } else { "Good evening, I am NETRON." };
            match super::synthesize_edge(text, v.id, 1.0, 0.0).await {
                Ok(bytes) => println!("{} -> {} bytes", v.id, bytes.len()),
                Err(err) => println!("{} -> ERROR {err}", v.id),
            }
        }
    }

    /// صوت ويندوز المدمج (SAPI) بلا شبكة: يجب أن ينتج ملف WAV حقيقياً.
    #[tokio::test]
    #[ignore]
    async fn windows_sapi_speaks() {
        let wav = super::synthesize_sapi("NETRON voice check.").await.expect("sapi");
        println!("sapi -> {} bytes", wav.len());
        assert!(wav.len() > 8_000 && &wav[..4] == b"RIFF", "not a wav: {} bytes", wav.len());
    }
}
