//! السماعة: تسحب من طابور التشغيل بمعدل الجهاز، وتمرر نسخة أحادية مما شُغّل فعلاً
//! إلى إلغاء الصدى (مرجع render) عبر قناة.

use std::sync::{mpsc, Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::queue::PlaybackQueue;

/// منطق استدعاء السماعة (نقي، قابل للاختبار): يملأ `out` متعدد القنوات من الطابور
/// ويعيد النسخة الأحادية التي شُغّلت (تشمل الصمت حتى يبقى المرجع متزامناً مع الميكروفون).
pub fn fill(queue: &Mutex<PlaybackQueue>, out: &mut [f32], channels: usize, scratch: &mut Vec<f32>) -> Vec<f32> {
    fill_as(queue, out, channels, scratch)
}

/// مثل `fill` لأي صيغة عينات يدعمها الجهاز (f32 أو i16 أو u16): التحويل من f32 عند الكتابة فقط.
pub fn fill_as<T: cpal::SizedSample + cpal::FromSample<f32>>(queue: &Mutex<PlaybackQueue>, out: &mut [T], channels: usize, scratch: &mut Vec<f32>) -> Vec<f32> {
    let channels = channels.max(1);
    let frames = out.len() / channels;
    scratch.clear();
    scratch.resize(frames, 0.0);
    // try_lock: خيط الصوت لا ينتظر أبداً؛ عند التزاحم نادراً يُشغَّل صمت لإطار واحد
    if let Ok(mut q) = queue.try_lock() {
        q.pull(scratch);
    }
    for (frame, sample) in out.chunks_mut(channels).zip(scratch.iter()) {
        frame.fill(T::from_sample(*sample));
    }
    scratch.clone()
}

/// يمسك تيار السماعة حياً.
pub struct Speaker {
    _stream: cpal::Stream,
    pub rate: u32,
    pub device: String,
}

impl Speaker {
    /// يفتح جهاز الخرج الافتراضي. `tap` يستقبل ما شُغّل (أحادي، بمعدل الجهاز).
    pub fn open(queue: Arc<Mutex<PlaybackQueue>>, tap: mpsc::Sender<Vec<f32>>) -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("No speaker is available on this machine.")?;
        let name = device.name().unwrap_or_else(|_| "speaker".into());
        let supported = device.default_output_config().map_err(|e| format!("Speaker config failed: {e}"))?;
        let channels = supported.channels().max(1) as usize;
        let rate = supported.sample_rate().0;
        let config = supported.config();
        let on_err = |e: cpal::StreamError| eprintln!("speaker: {e}");
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, queue, tap, channels, on_err),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, queue, tap, channels, on_err),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, queue, tap, channels, on_err),
            other => return Err(format!("This speaker format is not supported yet: {other:?}")),
        }
        .map_err(|e| format!("Could not open the speaker: {e}"))?;
        stream.play().map_err(|e| format!("Could not start the speaker: {e}"))?;
        Ok(Self { _stream: stream, rate, device: name })
    }
}

/// تيار خرج بصيغة `T`.
fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    queue: Arc<Mutex<PlaybackQueue>>,
    tap: mpsc::Sender<Vec<f32>>,
    channels: usize,
    on_err: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    let mut scratch = Vec::new();
    device.build_output_stream(
        config,
        move |out: &mut [T], _| {
            let _ = tap.send(fill_as(&queue, out, channels, &mut scratch));
        },
        on_err,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_mono_to_all_channels_and_taps_mono() {
        let q = Mutex::new(PlaybackQueue::default());
        q.lock().unwrap().push("hi", vec![0.1, 0.2, 0.3]);
        let mut out = [9.0f32; 8]; // 4 إطارات × قناتان
        let mut scratch = Vec::new();
        let tapped = fill(&q, &mut out, 2, &mut scratch);
        assert_eq!(out, [0.1, 0.1, 0.2, 0.2, 0.3, 0.3, 0.0, 0.0]);
        assert_eq!(tapped, vec![0.1, 0.2, 0.3, 0.0]);
    }

    /// سماعات بصيغة I16 أو U16 (شائعة في أجهزة USB/Bluetooth) تعمل بدل رفضها.
    #[test]
    fn fills_integer_output_formats() {
        let q = Mutex::new(PlaybackQueue::default());
        q.lock().unwrap().push("hi", vec![0.5, -1.0]);
        let mut out = [7i16; 4];
        let tapped = fill_as(&q, &mut out, 1, &mut Vec::new());
        assert_eq!(out, [16_384, -32_768, 0, 0]);
        assert_eq!(tapped, vec![0.5, -1.0, 0.0, 0.0]);
        let q = Mutex::new(PlaybackQueue::default());
        q.lock().unwrap().push("hi", vec![1.0]);
        let mut out = [7u16; 2];
        fill_as(&q, &mut out, 1, &mut Vec::new());
        assert_eq!(out, [65_535, 32_768]);
    }

    #[test]
    fn silence_when_idle_still_taps_frames() {
        let q = Mutex::new(PlaybackQueue::default());
        let mut out = [1.0f32; 6];
        let tapped = fill(&q, &mut out, 1, &mut Vec::new());
        assert_eq!(out, [0.0; 6]);
        assert_eq!(tapped.len(), 6);
    }
}
