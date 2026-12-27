//! المحادثة الحية (Duplex): طبقة الصوت منفصلة عن نموذج المهام.
//! - `bus`: ناقل المهام بين النموذج الصوتي ونموذج المهام الذي يختاره المستخدم.

pub mod audio;
pub mod bus;
pub mod ear;
pub mod echo;
pub mod facts;
pub mod gemini;
pub mod gemini_session;
pub mod live;
pub mod live_guard;
pub mod live_tasks;
pub mod mic;
pub mod onnx;
pub mod persona;
pub mod queue;
pub mod speaker;
pub mod stt;
pub mod tts;
pub mod vad;

pub use bus::{TaskBus, TaskEvent, TaskId, TaskWorker};
