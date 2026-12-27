//! أدوات صوت مشتركة لطبقة المحادثة الحية.

/// معدل العينة الموحد داخل طبقة الصوت الحي.
pub const RATE: u32 = 16_000;

/// يفك ملف WAV بصيغة PCM16 إلى عينات أحادية بمعدل 16 كيلوهرتز.
pub fn decode_wav_mono16k(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let (mono, rate) = decode_wav(bytes)?;
    Ok(crate::listen::resample(&mono, rate, RATE))
}

/// يفك WAV PCM16 إلى عينات أحادية بمعدلها الأصلي.
pub fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Not a RIFF/WAVE file.".into());
    }
    let (mut rate, mut channels, mut bits, mut data) = (0u32, 0u16, 0u16, None);
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &bytes[pos + 8..(pos + 8 + size).min(bytes.len())];
        match id {
            b"fmt " if body.len() >= 16 => {
                channels = u16::from_le_bytes([body[2], body[3]]);
                rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                bits = u16::from_le_bytes([body[14], body[15]]);
            }
            b"data" => data = Some(body),
            _ => {}
        }
        // المقاطع ذات الطول الفردي تُحشى ببايت واحد
        pos += 8 + size + (size & 1);
    }
    let data = data.ok_or("WAV has no data chunk.")?;
    if bits != 16 || channels == 0 || rate == 0 {
        return Err(format!("Unsupported WAV format: {bits}-bit, {channels} ch, {rate} Hz."));
    }
    let ch = channels as usize;
    let mono: Vec<f32> = data
        .chunks_exact(2 * ch)
        .map(|frame| frame.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32767.0).sum::<f32>() / ch as f32)
        .collect();
    Ok((mono, rate))
}

/// يفك MP3 (مخرجات Edge) إلى عينات أحادية بمعدلها الأصلي، عبر symphonia (Rust خالص).
pub fn decode_mp3(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
    use symphonia::core::meta::MetadataOptions;

    let source = Box::new(std::io::Cursor::new(bytes.to_vec()));
    let stream = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("MP3 probe failed: {e}"))?;
    let track = format.default_track(TrackType::Audio).ok_or("MP3 has no audio track.")?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("MP3 track has no audio parameters.")?.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| format!("MP3 decoder failed: {e}"))?;
    let (mut mono, mut rate, mut interleaved) = (Vec::new(), 0u32, Vec::<f32>::new());
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::IoError(_)) => break,
            Err(e) => return Err(format!("MP3 read failed: {e}")),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buffer = match decoder.decode(&packet) {
            Ok(b) => b,
            // إطار تالف واحد لا يُسقط المقطع كله
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("MP3 decode failed: {e}")),
        };
        rate = buffer.spec().rate();
        let channels = buffer.spec().channels().count().max(1);
        interleaved.clear();
        buffer.copy_to_vec_interleaved(&mut interleaved);
        mono.extend(interleaved.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
    }
    if mono.is_empty() || rate == 0 {
        return Err("MP3 contained no audio.".into());
    }
    Ok((mono, rate))
}

/// يرمّز عينات 16 كيلوهرتز أحادية إلى WAV PCM16 في الذاكرة (بلا ملف مؤقت).
pub fn encode_wav16k(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // أحادي
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    out
}

/// يكتب عينات 16 كيلوهرتز أحادية ملف WAV PCM16 (الكاتب الوحيد في النواة).
pub fn write_wav16k(path: &std::path::Path, samples: &[f32]) -> std::io::Result<()> {
    std::fs::write(path, encode_wav16k(samples))
}

/// متوسط القنوات (لا القناة الأولى فقط) حتى لا يضيع صوت ميكروفون على القناة الثانية.
pub fn downmix<T: Copy>(data: &[T], channels: usize, to_f32: impl Fn(T) -> f32) -> Vec<f32> {
    data.chunks(channels.max(1)).map(|frame| frame.iter().map(|s| to_f32(*s)).sum::<f32>() / frame.len() as f32).collect()
}

/// جذر متوسط المربعات (الدالة الوحيدة في النواة).
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + data_len).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(channels.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * channels as u32 * 2).to_le_bytes());
        out.extend((channels * 2).to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(data_len.to_le_bytes());
        for s in samples {
            out.extend(s.to_le_bytes());
        }
        out
    }

    #[test]
    fn decodes_mono_16k() {
        let got = decode_wav_mono16k(&wav(16_000, 1, &[0, 16384, -16384])).unwrap();
        assert_eq!(got.len(), 3);
        assert!((got[1] - 0.5).abs() < 0.01 && (got[2] + 0.5).abs() < 0.01);
    }

    #[test]
    fn downmixes_and_resamples() {
        let stereo: Vec<i16> = (0..32_000).map(|i| if i % 2 == 0 { 8000 } else { 0 }).collect();
        let got = decode_wav_mono16k(&wav(32_000, 2, &stereo)).unwrap();
        assert!((got.len() as i64 - 8_000).abs() <= 2, "len {}", got.len());
        assert!((got[100] - 8000.0 / 32767.0 / 2.0).abs() < 0.01);
    }

    #[test]
    fn encode_then_decode_roundtrips() {
        let input = vec![0.0, 0.25, -0.5, 0.999, -1.0];
        let back = decode_wav_mono16k(&encode_wav16k(&input)).unwrap();
        assert_eq!(back.len(), input.len());
        assert!(input.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-3));
    }

    /// كاتب WAV واحد لكل النواة (كان في listen.rs نسخة ثانية).
    #[test]
    fn wav_file_roundtrips_through_the_single_writer() {
        let path = std::env::temp_dir().join(format!("netron-wav-{}.wav", uuid::Uuid::new_v4()));
        let input = vec![0.0, 0.25, -0.5];
        write_wav16k(&path, &input).unwrap();
        let back = decode_wav_mono16k(&std::fs::read(&path).unwrap()).unwrap();
        let _ = std::fs::remove_file(path);
        assert!(input.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-3));
    }

    /// خفض القنوات بالمتوسط في كل مكان (كان listen يأخذ القناة الأولى وحدها).
    #[test]
    fn shared_downmix_averages_channels() {
        assert_eq!(downmix(&[1.0f32, 0.0, 0.5, 0.5], 2, |s| s), vec![0.5, 0.5]);
        assert_eq!(downmix(&[0.0f32, 0.8], 2, |s| s), vec![0.4], "a mic on the second channel is not lost");
        assert_eq!(downmix(&[0.3f32], 1, |s| s), vec![0.3]);
    }

    #[test]
    fn mp3_rejects_garbage() {
        assert!(decode_mp3(b"definitely not an mp3 stream at all").is_err());
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_wav_mono16k(b"not a wav").is_err());
    }
}
