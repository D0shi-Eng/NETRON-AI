//! ميكروفون مفتوح دائماً (cpal) → عينات 16 كيلوهرتز أحادية عبر قناة.
//! بلا زر تسجيل: البث مستمر حتى يُسقط `LiveMic`.

use std::sync::mpsc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::audio::{downmix, RATE};

/// ما وصل من تيار صوت عبر القناة.
#[derive(Debug, PartialEq)]
pub enum Received {
    Samples(Vec<f32>),
    /// لا شيء خلال المهلة؛ الجهاز ما زال موصولاً.
    Idle,
    /// انتهى التيار: cpal يُنهي خيطه عند فقد الجهاز فتُغلق القناة، وكل قراءة بعدها تعود فوراً.
    /// معاملتها كمهلة كانت حلقة دوران تستهلك نواة كاملة.
    Lost,
}

pub fn receive(rx: &mpsc::Receiver<Vec<f32>>, wait: std::time::Duration) -> Received {
    match rx.recv_timeout(wait) {
        Ok(samples) => Received::Samples(samples),
        Err(mpsc::RecvTimeoutError::Timeout) => Received::Idle,
        Err(mpsc::RecvTimeoutError::Disconnected) => Received::Lost,
    }
}

/// صمت القناة هذه المدة = الجهاز توقف دون خطأ (الميكروفون الصامت يرسل أصفاراً لا يتوقف).
pub const STALLED: std::time::Duration = std::time::Duration::from_secs(5);

/// اسم الميكروفون الافتراضي الآن (لاكتشاف تبديله أثناء الاستماع).
pub fn default_input_name() -> Option<String> {
    cpal::default_host().default_input_device().and_then(|device| device.name().ok())
}

/// طول مرشح التنعيم (فردي ليكون متناظراً حول عينة).
const TAPS: usize = 63;

/// معاملات مرشح تمرير منخفض (sinc بنافذة Hamming) قبل خفض المعدل: بلا ترشيح تنطوي الترددات
/// فوق نصف المعدل الجديد (حروف مثل س وش) على الكلام المسموع. None = المعدل لا ينخفض.
pub(crate) fn low_pass(from: u32, to: u32) -> Option<Vec<f32>> {
    if to >= from || to == 0 {
        return None;
    }
    let cutoff = 0.45 * f64::from(to) / f64::from(from);
    let middle = (TAPS / 2) as f64;
    let taps: Vec<f64> = (0..TAPS).map(|i| {
        let t = i as f64 - middle;
        let sinc = if t == 0.0 { 2.0 * cutoff } else { (std::f64::consts::TAU * cutoff * t).sin() / (std::f64::consts::PI * t) };
        sinc * (0.54 - 0.46 * (std::f64::consts::TAU * i as f64 / (TAPS - 1) as f64).cos())
    }).collect();
    let sum: f64 = taps.iter().sum();
    Some(taps.into_iter().map(|t| (t / sum) as f32).collect())
}

/// محوّل معدل عينات تدفقي (ترشيح ثم خطي) يحفظ الطور بين الدفعات، فلا انجراف ولا فجوات.
pub struct StreamResampler {
    step: f64,
    pos: f64,
    last: Option<f32>,
    taps: Option<Vec<f32>>,
    /// آخر عينات الدفعة السابقة: سياق المرشح.
    history: Vec<f32>,
}

impl StreamResampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self { step: from as f64 / to as f64, pos: 0.0, last: None, taps: low_pass(from, to), history: vec![0.0; TAPS - 1] }
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.step == 1.0 {
            return input.to_vec();
        }
        let filtered = self.filter(input);
        let input = filtered.as_deref().unwrap_or(input);
        // x = [آخر عينة من الدفعة السابقة] + الدفعة الحالية؛ `pos` موضع القراءة داخل x
        let mut x = Vec::with_capacity(input.len() + 1);
        x.extend(self.last);
        x.extend_from_slice(input);
        let mut out = Vec::with_capacity((input.len() as f64 / self.step) as usize + 1);
        while (self.pos.floor() as usize) + 1 < x.len() {
            let left = self.pos.floor() as usize;
            let frac = (self.pos - left as f64) as f32;
            out.push(x[left] * (1.0 - frac) + x[left + 1] * frac);
            self.pos += self.step;
        }
        if let Some(&tail) = x.last() {
            // نُبقي العينة الأخيرة جاراً أيسر للدفعة القادمة
            self.pos -= (x.len() - 1) as f64;
            self.last = Some(tail);
        }
        out
    }

    /// None = لا ترشيح (رفع المعدل).
    fn filter(&mut self, input: &[f32]) -> Option<Vec<f32>> {
        let taps = self.taps.as_ref()?;
        self.history.extend_from_slice(input);
        let out = self.history.windows(TAPS).map(|w| w.iter().zip(taps).map(|(s, t)| s * t).sum()).collect();
        self.history.drain(..input.len());
        Some(out)
    }
}

/// يمسك تيار الميكروفون حياً؛ إسقاطه يوقف الالتقاط.
pub struct LiveMic {
    _stream: cpal::Stream,
    pub device: String,
    pub source_rate: u32,
}

impl LiveMic {
    /// يفتح الميكروفون الافتراضي ويرسل دفعات 16 كيلوهرتز إلى `tx`.
    pub fn open(tx: mpsc::Sender<Vec<f32>>) -> Result<Self, String> {
        let device = cpal::default_host().default_input_device().ok_or("No microphone is available on this machine.")?;
        let name = device.name().unwrap_or_else(|_| "microphone".into());
        let supported = device.default_input_config().map_err(|e| format!("Microphone config failed: {e}"))?;
        let channels = supported.channels().max(1) as usize;
        let source_rate = supported.sample_rate().0;
        let config = supported.config();
        let mut resampler = StreamResampler::new(source_rate, RATE);
        // يحوّل أي صيغة إلى f32 أحادي ثم إلى 16 كيلوهرتز
        let mut deliver = move |mono: Vec<f32>| {
            let _ = tx.send(resampler.process(&mono));
        };
        let on_err = |e| eprintln!("live mic: {e}");
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(&config, move |d: &[f32], _| deliver(downmix(d, channels, |s| s)), on_err, None),
            cpal::SampleFormat::I16 => device.build_input_stream(&config, move |d: &[i16], _| deliver(downmix(d, channels, |s| s as f32 / i16::MAX as f32)), on_err, None),
            cpal::SampleFormat::U16 => device.build_input_stream(&config, move |d: &[u16], _| deliver(downmix(d, channels, |s| s as f32 / u16::MAX as f32 * 2.0 - 1.0)), on_err, None),
            other => return Err(format!("This microphone format is not supported: {other:?}")),
        }
        .map_err(|e| format!("Could not open the microphone: {e}"))?;
        stream.play().map_err(|e| format!("Could not start the microphone: {e}"))?;
        Ok(Self { _stream: stream, device: name, source_rate })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(len: usize, rate: f32) -> Vec<f32> {
        (0..len).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate).sin()).collect()
    }

    #[test]
    fn length_follows_ratio_without_drift() {
        let mut r = StreamResampler::new(48_000, 16_000);
        let input = tone(48_000, 48_000.0);
        let total: usize = input.chunks(441).map(|c| r.process(c).len()).sum();
        assert!((total as i64 - 16_000).abs() <= 1, "total {total}");
    }

    #[test]
    fn chunked_equals_continuous() {
        let input = tone(9_600, 44_100.0);
        let whole = StreamResampler::new(44_100, 16_000).process(&input);
        let mut r = StreamResampler::new(44_100, 16_000);
        let parts: Vec<f32> = input.chunks(137).flat_map(|c| r.process(c)).collect();
        assert!((whole.len() as i64 - parts.len() as i64).abs() <= 1);
        let n = whole.len().min(parts.len());
        let max_diff = whole[..n].iter().zip(&parts[..n]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(max_diff < 1e-4, "max diff {max_diff}");
    }

    /// فصل الميكروفون يغلق القناة: يُكشف كفقد لا كمهلة (كانت الحلقة تدور بلا توقف).
    #[test]
    fn a_closed_channel_is_a_lost_device_not_a_timeout() {
        let wait = std::time::Duration::from_millis(5);
        let (tx, rx) = mpsc::channel();
        assert_eq!(receive(&rx, wait), Received::Idle);
        tx.send(vec![0.5]).unwrap();
        assert_eq!(receive(&rx, wait), Received::Samples(vec![0.5]));
        drop(tx);
        assert_eq!(receive(&rx, wait), Received::Lost);
    }

    /// 11kHz فوق نصف المعدل الجديد: كانت تظهر كصفير 5kHz؛ والكلام (1kHz) يمر كما هو.
    #[test]
    fn frequencies_above_the_new_rate_do_not_fold_into_speech() {
        let sine = |hz: f32| -> Vec<f32> { (0..48_000).map(|i| (i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin()).collect() };
        for resampled in [StreamResampler::new(48_000, 16_000).process(&sine(11_000.0)), crate::listen::resample(&sine(11_000.0), 48_000, 16_000)] {
            assert!(super::super::audio::rms(&resampled[200..15_000]) < 0.01);
        }
        for resampled in [StreamResampler::new(48_000, 16_000).process(&sine(1_000.0)), crate::listen::resample(&sine(1_000.0), 48_000, 16_000)] {
            assert!((super::super::audio::rms(&resampled[200..15_000]) - 0.707).abs() < 0.02);
        }
    }

    #[test]
    fn same_rate_is_passthrough() {
        let mut r = StreamResampler::new(16_000, 16_000);
        assert_eq!(r.process(&[0.1, 0.2, 0.3]), vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn downmix_averages_channels() {
        assert_eq!(downmix(&[1.0f32, 0.0, 0.5, 0.5], 2, |s| s), vec![0.5, 0.5]);
    }
}
