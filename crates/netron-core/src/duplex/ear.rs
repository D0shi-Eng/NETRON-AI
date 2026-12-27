//! الأذن الحية: ميكروفون مفتوح دائماً → إلغاء صدى → Silero VAD → أحداث.
//! المنطق هنا مستقل عن جهاز الصوت؛ `mic.rs` يغذّيه من cpal.

use super::echo::{EchoCanceller, FRAME};
use super::vad::{Segmenter, SegmenterConfig, SileroVad, VadEvent, CHUNK};

#[derive(Debug, Clone, PartialEq)]
pub enum EarEvent {
    /// المستخدم بدأ يتكلم (يُترجم إلى `machine::Event::SpeechStarted` = مقاطعة إن كان المساعد يتكلم).
    SpeechStarted,
    /// انتهى دور المستخدم: عينات 16 كيلوهرتز جاهزة لتحويل الكلام إلى نص.
    Utterance(Vec<f32>),
}

pub struct LiveEar {
    /// None = مستمع بلا مرجع سماعة: لا إلغاء صدى (لا شيء يُلغى، والأصفار مجرد معالجة وهمية).
    aec: Option<EchoCanceller>,
    vad: SileroVad,
    segmenter: Segmenter,
    capture_buf: Vec<f32>,
    render_buf: Vec<f32>,
    vad_buf: Vec<f32>,
}

impl LiveEar {
    pub fn new(delay_ms: i32, config: SegmenterConfig) -> Result<Self, String> {
        Self::build(Some(EchoCanceller::new(delay_ms)?), config)
    }

    /// أذن بلا إلغاء صدى للاستماع الدائم: لا يوجد مرجع حقيقي لما تشغّله السماعة هناك،
    /// وصوت نترون نفسه يُمنع بكتم الميكروفون أثناء النطق (مسار mute في hands_free).
    pub fn listener(config: SegmenterConfig) -> Result<Self, String> {
        Self::build(None, config)
    }

    fn build(aec: Option<EchoCanceller>, config: SegmenterConfig) -> Result<Self, String> {
        Ok(Self {
            aec,
            vad: SileroVad::new()?,
            segmenter: Segmenter::new(config),
            capture_buf: Vec::new(),
            render_buf: Vec::new(),
            vad_buf: Vec::new(),
        })
    }

    /// صوت يُشغَّل في السماعة (16 كيلوهرتز، أي طول). مرجع إلغاء الصدى.
    pub fn feed_render(&mut self, samples: &[f32]) -> Result<(), String> {
        self.render_buf.extend_from_slice(samples);
        while self.render_buf.len() >= FRAME {
            let frame: Vec<f32> = self.render_buf.drain(..FRAME).collect();
            if let Some(aec) = self.aec.as_mut() {
                aec.push_render(&frame)?;
            }
        }
        Ok(())
    }

    /// صوت الميكروفون (16 كيلوهرتز، أي طول). يعيد الأحداث الناتجة.
    pub fn feed_capture(&mut self, samples: &[f32]) -> Result<Vec<EarEvent>, String> {
        self.capture_buf.extend_from_slice(samples);
        let mut events = Vec::new();
        while self.capture_buf.len() >= FRAME {
            let frame: Vec<f32> = self.capture_buf.drain(..FRAME).collect();
            let clean = match self.aec.as_mut() {
                Some(aec) => aec.process_capture(&frame)?,
                None => frame,
            };
            self.vad_buf.extend(clean);
            // إطارات AEC (10ms) تُجمع إلى نوافذ VAD (32ms)
            while self.vad_buf.len() >= CHUNK {
                let chunk: Vec<f32> = self.vad_buf.drain(..CHUNK).collect();
                let prob = self.vad.probability(&chunk)?;
                match self.segmenter.push(prob, &chunk) {
                    Some(VadEvent::SpeechStarted) => events.push(EarEvent::SpeechStarted),
                    Some(VadEvent::SpeechEnded { samples }) => {
                        self.vad.reset();
                        events.push(EarEvent::Utterance(samples));
                    }
                    None => {}
                }
            }
        }
        Ok(events)
    }
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;
    use crate::duplex::audio::decode_wav_mono16k;

    async fn speech(text: &str) -> Vec<f32> {
        let wav = crate::speech::synthesize_sapi(text).await.expect("sapi");
        decode_wav_mono16k(&wav).expect("wav")
    }

    fn silence(ms: usize) -> Vec<f32> {
        vec![0.0; 16 * ms]
    }

    /// يغذّي الأذن بإطارات 10ms كما يفعل الميكروفون الحقيقي.
    fn run(ear: &mut LiveEar, render: &[f32], capture: &[f32]) -> Vec<EarEvent> {
        let mut events = Vec::new();
        for (r, c) in render.chunks(FRAME).zip(capture.chunks(FRAME)) {
            ear.feed_render(r).unwrap();
            events.extend(ear.feed_capture(c).unwrap());
        }
        events
    }

    /// بلا مرجع سماعة حقيقي لا يُشغَّل إلغاء صدى وهمي (أصفار): الكاشف يرى صوت الميكروفون كما هو.
    #[tokio::test]
    async fn listener_without_render_reference_hears_raw_capture() {
        let mut capture = silence(500);
        capture.extend(speech("Open the browser and check my email please.").await);
        capture.extend(silence(1500));
        let mut ear = LiveEar::listener(SegmenterConfig::default()).unwrap();
        let mut utterance = None;
        for c in capture.chunks(FRAME) {
            for event in ear.feed_capture(c).unwrap() {
                if let EarEvent::Utterance(s) = event {
                    utterance = Some(s);
                }
            }
        }
        let utterance = utterance.expect("utterance");
        let found = (0..=capture.len().saturating_sub(utterance.len())).any(|i| capture[i..i + utterance.len()] == utterance[..]);
        assert!(found, "utterance must be a bit-exact slice of the capture");
    }

    #[tokio::test]
    async fn user_speech_gives_start_then_utterance() {
        let mut capture = silence(500);
        capture.extend(speech("Open the browser and check my email please.").await);
        capture.extend(silence(1500));
        let render = vec![0.0; capture.len()];
        let mut ear = LiveEar::new(20, SegmenterConfig::default()).unwrap();
        let events = run(&mut ear, &render, &capture);
        assert_eq!(events.first(), Some(&EarEvent::SpeechStarted), "{events:?}");
        let utterances: Vec<_> = events.iter().filter_map(|e| if let EarEvent::Utterance(s) = e { Some(s.len()) } else { None }).collect();
        assert_eq!(utterances.len(), 1, "{events:?}");
        assert!(utterances[0] > 16_000, "utterance too short: {}", utterances[0]);
    }

    /// المساعد يتكلم والميكروفون يلتقط صوته (صدى بتأخير 30ms وتوهين): يجب ألا يقاطع نفسه.
    #[tokio::test]
    async fn own_voice_echo_does_not_trigger_barge_in() {
        let mut render = silence(300);
        render.extend(speech("Good evening sir. Your report is ready, and I have sent it to your team.").await);
        render.extend(silence(1000));
        let delay = 16 * 30;
        let mut capture = vec![0.0; delay];
        capture.extend(render.iter().map(|s| s * 0.5));
        capture.truncate(render.len());
        let mut ear = LiveEar::new(30, SegmenterConfig::default()).unwrap();
        let events = run(&mut ear, &render, &capture);
        assert!(!events.contains(&EarEvent::SpeechStarted), "false barge-in: {events:?}");
    }

    /// المستخدم يقاطع أثناء كلام المساعد (صدى + كلام المستخدم): يجب اكتشاف المقاطعة.
    #[tokio::test]
    async fn user_barge_in_over_echo_is_detected() {
        let assistant = speech("Let me tell you about the weather for the whole week, starting with Monday which is sunny.").await;
        let user = speech("Stop, stop. Open my calendar.").await;
        let mut render = silence(300);
        render.extend(&assistant);
        let delay = 16 * 30;
        let mut capture = vec![0.0; delay];
        capture.extend(render.iter().map(|s| s * 0.5));
        capture.truncate(render.len());
        // المستخدم يبدأ بعد ثانيتين من بداية كلام المساعد
        let offset = 16 * 2300;
        for (i, s) in user.iter().enumerate() {
            if offset + i < capture.len() {
                capture[offset + i] += s;
            }
        }
        let mut ear = LiveEar::new(30, SegmenterConfig::default()).unwrap();
        let mut started_at = None;
        for (n, (r, c)) in render.chunks(FRAME).zip(capture.chunks(FRAME)).enumerate() {
            ear.feed_render(r).unwrap();
            if ear.feed_capture(c).unwrap().contains(&EarEvent::SpeechStarted) && started_at.is_none() {
                started_at = Some(n * FRAME);
            }
        }
        let at = started_at.expect("barge-in not detected");
        // نقيس من أول عينة مسموعة في كلام المستخدم، لا من بداية الملف (SAPI يبدأ بصمت)
        let lead = user.iter().position(|s| s.abs() > 0.01).unwrap_or(0);
        eprintln!("SAPI leading silence = {} ms", lead / 16);
        let latency_ms = (at as i64 - (offset + lead) as i64) / 16;
        eprintln!("barge-in detection latency = {latency_ms} ms");
        assert!((0..=400).contains(&latency_ms), "latency {latency_ms} ms");
    }
}
