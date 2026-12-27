//! إلغاء صدى السماعة (WebRTC AEC3 منقول إلى Rust عبر crate `aec3`).
//! المرجع (render) = ما يُشغَّل في السماعة؛ الالتقاط (capture) = الميكروفون.

/// إطار 10 مللي ثانية عند 16 كيلوهرتز.
pub const FRAME: usize = 160;

pub struct EchoCanceller {
    pipeline: aec3::pipelines::linear::LinearPipeline,
}

impl EchoCanceller {
    /// `delay_ms`: تقدير أولي للتأخير بين التشغيل والالتقاط.
    pub fn new(delay_ms: i32) -> Result<Self, String> {
        let format = aec3::nodes::audio::AudioFormat::ten_ms(super::audio::RATE, 1);
        // نعطّل رفع الكسب حتى لا يضخّم بقايا الصدى؛ المقطّع يتعامل مع المستوى
        let pipeline = aec3::pipelines::linear::builder(format, format)
            .initial_delay_ms(delay_ms)
            .enable_gain_controller2(false)
            .build()
            .map_err(|e| format!("AEC init failed: {e:?}"))?;
        Ok(Self { pipeline })
    }

    /// يسجّل إطار ما يُشغَّل في السماعة (طوله `FRAME`).
    pub fn push_render(&mut self, frame: &[f32]) -> Result<(), String> {
        check(frame)?;
        self.pipeline.handle_render_frame(frame).map_err(|e| format!("AEC render: {e:?}"))
    }

    /// يعالج إطار الميكروفون ويعيد الإطار بعد حذف الصدى.
    pub fn process_capture(&mut self, frame: &[f32]) -> Result<Vec<f32>, String> {
        check(frame)?;
        let mut out = vec![0.0; FRAME];
        self.pipeline.process_capture_frame(frame, &mut out).map_err(|e| format!("AEC capture: {e:?}"))?;
        Ok(out)
    }
}

fn check(frame: &[f32]) -> Result<(), String> {
    if frame.len() == FRAME {
        Ok(())
    } else {
        Err(format!("AEC needs {FRAME}-sample frames, got {}.", frame.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplex::audio::rms;

    fn noise(len: usize, seed: &mut u32) -> Vec<f32> {
        (0..len)
            .map(|_| {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((*seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.5
            })
            .collect()
    }

    #[test]
    fn rejects_wrong_frame_size() {
        let mut aec = EchoCanceller::new(0).unwrap();
        assert!(aec.process_capture(&[0.0; 10]).is_err());
        assert!(aec.push_render(&[0.0; 10]).is_err());
    }

    /// صدى خالص (السماعة مسموعة في الميكروفون بتأخير 20ms وتوهين) يجب أن يُخفَّض ≥ 10 ديسيبل بعد التقارب.
    #[test]
    fn suppresses_pure_echo_after_convergence() {
        let mut aec = EchoCanceller::new(20).unwrap();
        let mut seed = 42u32;
        let delay = 2; // إطاران = 20ms
        let mut history: Vec<Vec<f32>> = Vec::new();
        let (mut cap_energy, mut out_energy) = (0.0f32, 0.0f32);
        for i in 0..500 {
            let render = noise(FRAME, &mut seed);
            aec.push_render(&render).unwrap();
            history.push(render);
            let capture: Vec<f32> = if i >= delay { history[i - delay].iter().map(|s| s * 0.6).collect() } else { vec![0.0; FRAME] };
            let out = aec.process_capture(&capture).unwrap();
            assert_eq!(out.len(), FRAME);
            if i >= 300 {
                cap_energy += rms(&capture);
                out_energy += rms(&out);
            }
        }
        let erle_db = 20.0 * (cap_energy / out_energy.max(1e-9)).log10();
        eprintln!("ERLE = {erle_db:.1} dB");
        assert!(erle_db >= 10.0, "ERLE {erle_db:.1} dB");
    }

    /// كلام المستخدم القريب (بلا تشغيل) يجب أن يمر دون أن يُمحى.
    #[test]
    fn keeps_near_end_speech_without_render() {
        let mut aec = EchoCanceller::new(20).unwrap();
        let mut seed = 9u32;
        let (mut cap, mut out) = (0.0f32, 0.0f32);
        for i in 0..300 {
            aec.push_render(&[0.0; FRAME]).unwrap();
            let capture = noise(FRAME, &mut seed);
            let result = aec.process_capture(&capture).unwrap();
            if i >= 100 {
                cap += rms(&capture);
                out += rms(&result);
            }
        }
        let loss_db = 20.0 * (cap / out.max(1e-9)).log10();
        eprintln!("near-end loss = {loss_db:.1} dB");
        assert!(loss_db < 6.0, "near-end loss {loss_db:.1} dB");
    }
}

#[cfg(test)]
mod speed {
    // قياس: هل يعالج إلغاء الصدى ثانية صوت في أقل من ثانية؟ (وإلا يتراكم التأخير)
    #[test]
    #[ignore]
    fn aec_runs_faster_than_real_time() {
        let mut aec = super::EchoCanceller::new(40).unwrap();
        let frame = vec![0.01_f32; super::FRAME];
        let t = std::time::Instant::now();
        for _ in 0..1000 { aec.push_render(&frame).unwrap(); aec.process_capture(&frame).unwrap(); }
        let ms = t.elapsed().as_millis();
        println!("10 s of audio took {ms} ms");
        assert!(ms < 10_000);
    }
}
