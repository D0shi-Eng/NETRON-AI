
#![allow(clippy::too_many_arguments)]

/**
 * نواة نترون. تصميم الوكيل والأدوات والمهارات والذاكرة مستوحى من jcode
 * (جيريمي هوانغ، رخصة MIT)، والتنفيذ هنا مكتوب للتطبيق الأصلي.
 */
pub mod agent;
pub mod blast;
pub mod budget;
pub mod constraints;
pub mod cli;
pub mod cli_llm;
pub mod cli_tools;
pub mod compaction;
pub mod conversations;
pub mod desk;
pub mod duplex;
pub mod email;
pub mod folders;
pub mod fsx;
pub mod followup;
pub mod hearing;
pub mod hooks;
pub mod job;
pub mod language;
pub mod listen;
pub mod mcp;
pub mod memory;
pub mod pdfdoc;
pub mod permissions;
pub mod prompt;
pub mod quick;
pub mod providers;
pub mod runtime;
pub mod screen;
pub mod secrets;
pub mod settings;
pub mod skill_library;
pub mod skills;
pub mod swarm;
pub mod speech;
pub mod system;
pub mod tasks;
pub mod telegram;
pub mod tools;
pub mod undo;
pub mod utter;
pub mod voice;

pub use runtime::Runtime;
pub use settings::NetronSettings;
