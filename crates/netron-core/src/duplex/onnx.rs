//! بيئة ONNX Runtime واحدة لكل العملية: `ort` يرفض إنشاء أكثر من بيئة،
//! فتتشاركها كل النماذج (VAD الآن، وتحويل الكلام/الصوت لاحقاً).

use std::sync::OnceLock;

static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

pub fn environment() -> Result<&'static ort::environment::Environment, String> {
    ENV.get_or_init(|| ort::init().with_name("netron").build().map_err(|e| format!("ONNX Runtime init failed: {e}")))
        .as_ref()
        .map_err(Clone::clone)
}

/// يحمّل نموذجاً من الذاكرة بخيط حساب واحد (نماذج صغيرة، والأولوية لزمن الاستجابة).
pub fn session_from_memory(model: &[u8]) -> Result<ort::session::Session, String> {
    ort::session::Session::builder(environment()?)
        .and_then(|b| b.with_intra_threads(1)?.commit_from_memory(model))
        .map_err(|e| format!("Model load failed: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn environment_is_shared_across_threads() {
        let handles: Vec<_> = (0..4).map(|_| std::thread::spawn(|| super::environment().map(|e| e as *const _ as usize))).collect();
        let ptrs: Vec<usize> = handles.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
        assert!(ptrs.windows(2).all(|w| w[0] == w[1]));
    }
}
