//! كشف الكلام بنموذج Silero VAD v5.1.2 (مضمّن في الملف التنفيذي، لا تنزيل وقت التشغيل)
//! + مقطّع كلام بعتبتين (hysteresis) يحوّل الاحتمالات إلى أحداث.

/// نموذج Silero VAD v5.1.2 — sha256 2623a2953f6ff3d2c1e61740c6cdb7168133479b267dfef114a4a3cc5bdd788f
static MODEL: &[u8] = include_bytes!("../../assets/silero_vad.onnx");

/// عدد العينات في كل نافذة (32 مللي ثانية عند 16 كيلوهرتز).
pub const CHUNK: usize = 512;

/// غلاف Silero: نافذة 512 عينة → احتمال وجود كلام.
pub struct SileroVad {
    session: ort::session::Session,
    state: Vec<f32>,
    context: Vec<f32>,
}

/// Silero v5 يتوقع 64 عينة من النافذة السابقة قبل كل نافذة جديدة.
const CONTEXT: usize = 64;
const STATE_LEN: usize = 2 * 128;

impl SileroVad {
    pub fn new() -> Result<Self, String> {
        let session = super::onnx::session_from_memory(MODEL)?;
        Ok(Self { session, state: vec![0.0; STATE_LEN], context: vec![0.0; CONTEXT] })
    }

    /// يعيد احتمال الكلام في نافذة طولها `CHUNK` بالضبط.
    pub fn probability(&mut self, chunk: &[f32]) -> Result<f32, String> {
        use ort::value::Tensor;
        if chunk.len() != CHUNK {
            return Err(format!("VAD needs {CHUNK} samples, got {}.", chunk.len()));
        }
        let mut input = Vec::with_capacity(CONTEXT + CHUNK);
        input.extend_from_slice(&self.context);
        input.extend_from_slice(chunk);
        let err = |e: ort::Error| e.to_string();
        let outputs = self
            .session
            .run(ort::inputs![
                "input" => Tensor::from_array(([1usize, CONTEXT + CHUNK], input)).map_err(err)?,
                "state" => Tensor::from_array(([2usize, 1, 128], self.state.clone())).map_err(err)?,
                "sr" => Tensor::from_array(((), vec![16_000i64])).map_err(err)?,
            ])
            .map_err(err)?;
        let (_, prob) = outputs["output"].try_extract_tensor::<f32>().map_err(err)?;
        let prob = *prob.first().ok_or("VAD returned no output.")?;
        let (_, state) = outputs["stateN"].try_extract_tensor::<f32>().map_err(err)?;
        self.state.copy_from_slice(state);
        self.context.copy_from_slice(&chunk[CHUNK - CONTEXT..]);
        Ok(prob)
    }

    pub fn reset(&mut self) {
        self.state.fill(0.0);
        self.context.fill(0.0);
    }
}

/// أحداث المقطّع.
#[derive(Debug, Clone, PartialEq)]
pub enum VadEvent {
    SpeechStarted,
    /// انتهى الكلام: العينات كاملة مع ما قبل البداية (pre-roll).
    SpeechEnded { samples: Vec<f32> },
}

#[derive(Debug, Clone)]
pub struct SegmenterConfig {
    pub start_threshold: f32,
    pub end_threshold: f32,
    /// نوافذ متتالية فوق عتبة البدء قبل إعلان الكلام.
    pub start_chunks: usize,
    /// نوافذ متتالية تحت عتبة النهاية قبل إعلان انتهاء الدور.
    pub end_chunks: usize,
    /// نوافذ تُحفظ قبل البداية حتى لا يضيع أول المقطع.
    pub preroll_chunks: usize,
}

impl Default for SegmenterConfig {
    fn default() -> Self {
        // بدء ≈ 96ms، نهاية ≈ 640ms، ما قبل البداية ≈ 320ms
        Self { start_threshold: 0.5, end_threshold: 0.35, start_chunks: 3, end_chunks: 20, preroll_chunks: 10 }
    }
}

/// أقصى طول للمقطع الواحد (30 ث عند 16 كيلوهرتز): ضجيج متصل كان يُبقي «الكلام» مفتوحاً
/// فيكبر المخزن بلا حد. عند الحد يُغلق المقطع كأن الكلام انتهى.
pub const MAX_UTTERANCE_SAMPLES: usize = 30 * 16_000;

/// مقطّع نقي: (احتمال، نافذة) → أحداث.
pub struct Segmenter {
    config: SegmenterConfig,
    speaking: bool,
    above: usize,
    below: usize,
    preroll: std::collections::VecDeque<Vec<f32>>,
    buffer: Vec<f32>,
}

impl Segmenter {
    pub fn new(config: SegmenterConfig) -> Self {
        Self { config, speaking: false, above: 0, below: 0, preroll: Default::default(), buffer: Vec::new() }
    }

    pub fn push(&mut self, probability: f32, chunk: &[f32]) -> Option<VadEvent> {
        if self.speaking {
            self.buffer.extend_from_slice(chunk);
            // المنطقة بين العتبتين لا تبدأ عدّ الصمت ولا تصفّره
            if probability < self.config.end_threshold {
                self.below += 1;
            } else if probability >= self.config.start_threshold {
                self.below = 0;
            }
            if self.below >= self.config.end_chunks || self.buffer.len() + CHUNK > MAX_UTTERANCE_SAMPLES {
                self.speaking = false;
                self.below = 0;
                return Some(VadEvent::SpeechEnded { samples: std::mem::take(&mut self.buffer) });
            }
            return None;
        }
        self.above = if probability >= self.config.start_threshold { self.above + 1 } else { 0 };
        self.preroll.push_back(chunk.to_vec());
        // نحتفظ بما قبل البداية + نوافذ البدء نفسها
        while self.preroll.len() > self.config.preroll_chunks + self.config.start_chunks {
            self.preroll.pop_front();
        }
        if self.above >= self.config.start_chunks {
            self.speaking = true;
            self.above = 0;
            self.buffer = self.preroll.drain(..).flatten().collect();
            return Some(VadEvent::SpeechStarted);
        }
        None
    }

    pub fn in_speech(&self) -> bool {
        self.speaking
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(v: f32) -> Vec<f32> {
        vec![v; CHUNK]
    }

    fn cfg() -> SegmenterConfig {
        SegmenterConfig { start_threshold: 0.5, end_threshold: 0.35, start_chunks: 2, end_chunks: 3, preroll_chunks: 1 }
    }

    #[test]
    fn needs_consecutive_chunks_to_start() {
        let mut s = Segmenter::new(cfg());
        assert_eq!(s.push(0.9, &chunk(0.1)), None);
        assert_eq!(s.push(0.1, &chunk(0.1)), None);
        assert_eq!(s.push(0.9, &chunk(0.1)), None);
        assert_eq!(s.push(0.9, &chunk(0.1)), Some(VadEvent::SpeechStarted));
        assert!(s.in_speech());
    }

    #[test]
    fn ends_after_silence_with_preroll_and_speech() {
        let mut s = Segmenter::new(cfg());
        s.push(0.0, &chunk(0.01));
        s.push(0.9, &chunk(0.2));
        s.push(0.9, &chunk(0.3));
        s.push(0.1, &chunk(0.0));
        s.push(0.1, &chunk(0.0));
        match s.push(0.1, &chunk(0.0)) {
            Some(VadEvent::SpeechEnded { samples }) => {
                assert_eq!(samples.len(), CHUNK * 6);
                assert_eq!(samples[0], 0.01);
                assert_eq!(samples[CHUNK], 0.2);
            }
            other => panic!("expected end, got {other:?}"),
        }
        assert!(!s.in_speech());
    }

    /// ضجيج متصل يُبقي «الكلام» مفتوحاً: المخزن محدود ويُغلق المقطع عند الحد.
    #[test]
    fn continuous_noise_does_not_grow_the_buffer_forever() {
        let mut s = Segmenter::new(cfg());
        let mut ended = None;
        for _ in 0..(MAX_UTTERANCE_SAMPLES / CHUNK + 10) {
            if let Some(VadEvent::SpeechEnded { samples }) = s.push(0.9, &chunk(0.1)) {
                ended = Some(samples.len());
                break;
            }
        }
        let len = ended.expect("a never-ending utterance must be cut");
        assert!(len <= MAX_UTTERANCE_SAMPLES, "{len}");
    }

    #[test]
    fn mid_band_does_not_end_speech() {
        let mut s = Segmenter::new(cfg());
        s.push(0.9, &chunk(0.1));
        s.push(0.9, &chunk(0.1));
        for _ in 0..10 {
            assert_eq!(s.push(0.4, &chunk(0.1)), None);
        }
        assert!(s.in_speech());
    }

    #[test]
    fn silero_rejects_silence_and_noise() {
        let mut vad = SileroVad::new().expect("load");
        for _ in 0..20 {
            assert!(vad.probability(&chunk(0.0)).unwrap() < 0.2);
        }
        let mut seed = 7u32;
        for _ in 0..20 {
            let noise: Vec<f32> = (0..CHUNK)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.02
                })
                .collect();
            assert!(vad.probability(&noise).unwrap() < 0.3);
        }
    }

    #[test]
    fn silero_rejects_wrong_chunk_size() {
        let mut vad = SileroVad::new().expect("load");
        assert!(vad.probability(&[0.0; 100]).is_err());
    }

    /// يستخدم صوت ويندوز (SAPI) دون إنترنت لتوليد كلام حقيقي.
    #[tokio::test]
    #[cfg(windows)]
    async fn silero_detects_real_speech() {
        let wav = crate::speech::synthesize_sapi("Hello, this is a test of the live voice detector.").await.expect("sapi");
        let samples = crate::duplex::audio::decode_wav_mono16k(&wav).expect("wav");
        let mut vad = SileroVad::new().expect("load");
        let probs: Vec<f32> = samples.as_chunks::<CHUNK>().0.iter().map(|c| vad.probability(c).unwrap()).collect();
        let voiced = probs.iter().filter(|p| **p > 0.5).count();
        assert!(voiced * 3 > probs.len(), "voiced {voiced}/{}", probs.len());
    }
}
