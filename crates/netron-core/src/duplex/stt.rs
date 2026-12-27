//! تحويل الكلام إلى نص: خادم whisper.cpp مقيم (النموذج يبقى محمّلاً في الذاكرة)
//! بدل تشغيل whisper-cli لكل جملة، فيُلغى زمن تحميل النموذج من كل دور.

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;

#[async_trait]
pub trait Transcriber: Send + Sync {
    /// `language`: رمز مثل "ar" أو "en"، أو "auto".
    async fn transcribe(&self, samples: &[f32], language: &str) -> Result<String, String>;
}

/// عملية whisper-server تُغلق تلقائياً عند إسقاط الكائن.
pub struct WhisperServer {
    child: std::sync::Mutex<tokio::process::Child>,
    url: String,
    client: reqwest::Client,
}

impl WhisperServer {
    /// يشغّل الخادم على منفذ حر وينتظر جاهزيته (حتى `ready_timeout`).
    /// كان المنفذ ثابتاً، فخادم مستخدم آخر على الجهاز نفسه يرد مكانه ويستلم الصوت.
    pub async fn start(bin: &Path, model: &Path, ready_timeout: Duration) -> Result<Self, String> {
        if !bin.exists() {
            return Err(format!("whisper-server not found at {}.", bin.display()));
        }
        let threads = crate::listen::whisper_threads();
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| format!("No free local port: {e}"))?.port();
        use crate::job::NoWindow;
        let mut child = tokio::process::Command::new(bin)
            .no_window()
            .args(["-m", &model.display().to_string(), "--host", "127.0.0.1", "--port", &port.to_string(), "-t", &threads.to_string(), "-nt"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("Could not start whisper-server: {e}"))?;
        // يموت مع نترون حتى عند الإغلاق القسري
        crate::job::adopt(child.id());
        let url = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::builder().timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + ready_timeout;
        // ننتظر حتى يرد الخادم (تحميل النموذج) أو تموت العملية
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!("whisper-server exited early: {status}"));
            }
            if client.get(&url).timeout(Duration::from_millis(500)).send().await.is_ok() {
                // الرد من خادمنا فقط إن كانت عمليته ما زالت حية
                if let Ok(Some(status)) = child.try_wait() {
                    return Err(format!("whisper-server exited early: {status}"));
                }
                return Ok(Self { child: std::sync::Mutex::new(child), url, client });
            }
            if std::time::Instant::now() > deadline {
                return Err("whisper-server did not become ready in time.".into());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// العملية ما زالت تعمل؟
    pub fn alive(&self) -> bool {
        matches!(self.child.lock().unwrap_or_else(|p| p.into_inner()).try_wait(), Ok(None))
    }
}

#[async_trait]
impl Transcriber for WhisperServer {
    async fn transcribe(&self, samples: &[f32], language: &str) -> Result<String, String> {
        let wav = super::audio::encode_wav16k(samples);
        let part = reqwest::multipart::Part::bytes(wav).file_name("turn.wav").mime_str("audio/wav").map_err(|e| e.to_string())?;
        let form = reqwest::multipart::Form::new()
            .part("file", part)
            .text("response_format", "json")
            .text("temperature", "0.0")
            .text("language", language.to_string());
        let response = self.client.post(format!("{}/inference", self.url)).multipart(form).send().await.map_err(|e| e.to_string())?;
        let status = response.status();
        let payload: serde_json::Value = response.json().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("whisper-server HTTP {status}: {payload}"));
        }
        // وسوم مثل [BLANK_AUDIO] ليست كلاماً: كانت تصل للمساعد كأمر
        Ok(crate::listen::clean_transcript(payload["text"].as_str().unwrap_or("")))
    }
}

/// اسم ملف النموذج حسب الإعداد `live.whisperModel` (قيمة غير معروفة → base).
pub fn whisper_model_file(model_id: &str) -> &'static str {
    match model_id {
        // q5_0: أصغر بثلاث مرات من f16 بفقد دقة طفيف
        "large-v3-turbo" => "ggml-large-v3-turbo-q5_0.bin",
        _ => "ggml-base.bin",
    }
}

/// مثل `whisper_server_paths` لكن بنموذج محدد؛ يعيد None إن لم يُنزَّل النموذج.
pub fn whisper_server_paths_for(home: &Path, model_id: &str) -> Option<(PathBuf, PathBuf)> {
    let bin = whisper_server_bin(home)?;
    let model = home.join("models").join(whisper_model_file(model_id));
    (bin.exists() && model.exists()).then_some((bin, model))
}

/// مجلد نسخة CUDA من whisper.cpp (تُفضَّل عند وجودها: turbo على البطاقة بدل المعالج).
pub fn cuda_bin_dir(home: &Path) -> PathBuf {
    home.join("bin").join("whisper-cuda")
}

/// خادم whisper: نسخة CUDA أولاً إن وُجدت، وإلا نسخة المعالج.
pub fn whisper_server_bin(home: &Path) -> Option<PathBuf> {
    let server = if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" };
    [cuda_bin_dir(home), crate::listen::bin_dir(home)]
        .iter()
        .filter_map(|root| crate::listen::find_whisper_bin(root))
        .map(|cli| cli.with_file_name(server))
        .find(|bin| bin.exists())
}

/// موقع خادم whisper ونموذج base في مجلد NETRON (تنزّلهما `listen::ensure_whisper`).
pub fn whisper_server_paths(home: &Path) -> Option<(PathBuf, PathBuf)> {
    whisper_server_paths_for(home, "base")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        PathBuf::from(std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap()).join(".netron")
    }

    #[test]
    fn model_ids_map_to_files() {
        assert_eq!(whisper_model_file("base"), "ggml-base.bin");
        assert_eq!(whisper_model_file("large-v3-turbo"), "ggml-large-v3-turbo-q5_0.bin");
        assert_eq!(whisper_model_file("nonsense"), "ggml-base.bin");
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    #[test]
    fn prefers_cuda_server_when_present() {
        let dir = std::env::temp_dir().join(format!("netron-stt-{}", uuid::Uuid::new_v4()));
        let exe = |name: &str| if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
        touch(&dir.join("bin/whisper/Release").join(exe("whisper-cli")));
        touch(&dir.join("bin/whisper/Release").join(exe("whisper-server")));
        assert_eq!(whisper_server_bin(&dir), Some(dir.join("bin/whisper/Release").join(exe("whisper-server"))));
        touch(&dir.join("bin/whisper-cuda/Release").join(exe("whisper-cli")));
        touch(&dir.join("bin/whisper-cuda/Release").join(exe("whisper-server")));
        assert_eq!(whisper_server_bin(&dir), Some(dir.join("bin/whisper-cuda/Release").join(exe("whisper-server"))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_server_anywhere_is_none() {
        let dir = std::env::temp_dir().join(format!("netron-stt-{}", uuid::Uuid::new_v4()));
        assert_eq!(whisper_server_bin(&dir), None);
    }

    #[test]
    fn paths_for_missing_model_is_none() {
        let dir = std::env::temp_dir().join(format!("netron-stt-{}", uuid::Uuid::new_v4()));
        assert!(whisper_server_paths_for(&dir, "large-v3-turbo").is_none());
    }

    /// يطبّع النص العربي للمقارنة: يحذف التشكيل والترقيم ويوحّد الألف والياء والتاء المربوطة.
    fn norm(text: &str) -> String {
        let mut out = String::new();
        for c in text.to_lowercase().chars() {
            let c = match c {
                'أ' | 'إ' | 'آ' => 'ا',
                'ى' => 'ي',
                'ة' => 'ه',
                c if ('\u{064B}'..='\u{065F}').contains(&c) => continue,
                c if c.is_alphanumeric() || c.is_whitespace() => c,
                _ => ' ',
            };
            out.push(c);
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// 1 - مسافة ليفنشتاين / الطول، على مستوى المحارف.
    fn similarity(a: &str, b: &str) -> f32 {
        let (a, b): (Vec<char>, Vec<char>) = (norm(a).chars().collect(), norm(b).chars().collect());
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut cur = vec![i + 1];
            for (j, cb) in b.iter().enumerate() {
                cur.push((prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
            }
            prev = cur;
        }
        1.0 - prev[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
    }

    /// دقة العربي والإنجليزي بصوت Edge حقيقي ولغة تلقائية، base مقابل large-v3-turbo.
    #[tokio::test]
    #[ignore = "needs network"]
    async fn arabic_and_english_accuracy_by_model() {
        use crate::duplex::tts::{EdgeSynth, Synthesizer};
        let home = home();
        let phrases = [
            "افتح المتصفح وتحقق من بريدي الإلكتروني",
            "ذكرني بالاجتماع غداً الساعة العاشرة صباحاً",
            "هل تستطيع أن تلخص لي آخر الأخبار التقنية",
            "Open the browser and check my email please",
        ];
        let edge = EdgeSynth::default();
        let mut clips = Vec::new();
        for p in phrases {
            let clip = edge.synthesize(p).await.expect("edge");
            clips.push(crate::listen::resample(&clip.samples, clip.rate, 16_000));
        }
        let mut turbo_scores = Vec::new();
        for model in ["base", "large-v3-turbo"] {
            let Some((bin, path)) = whisper_server_paths_for(&home, model) else {
                eprintln!("SKIP {model}: not downloaded");
                continue;
            };
            let server = WhisperServer::start(&bin, &path, Duration::from_secs(60)).await.expect("start");
            server.transcribe(&clips[3], "auto").await.expect("warmup");
            for (phrase, clip) in phrases.iter().zip(&clips) {
                let t = std::time::Instant::now();
                let text = server.transcribe(clip, "auto").await.expect("transcribe");
                let score = similarity(phrase, &text);
                eprintln!("{model:>15} | {:>5} ms | {score:.2} | {text}", t.elapsed().as_millis());
                if model == "large-v3-turbo" {
                    turbo_scores.push(score);
                }
            }
        }
        if !turbo_scores.is_empty() {
            assert!(turbo_scores.iter().all(|s| *s >= 0.8), "turbo scores {turbo_scores:?}");
        }
    }

    /// رد الخادم يُنقّى من الوسوم، وموت عمليته يُكشف فلا يبقى مخزّناً يفشل مع كل جملة.
    #[tokio::test]
    async fn sound_tags_are_dropped_and_a_dead_server_is_noticed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for text in [" [BLANK_AUDIO]\\n", " open the mail\\n"] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0u8; 65_536];
                let mut seen = Vec::new();
                while !String::from_utf8_lossy(&seen).contains("name=\"language\"") {
                    let n = socket.read(&mut buffer).await.unwrap();
                    seen.extend_from_slice(&buffer[..n]);
                }
                let body = format!("{{\"text\":\"{text}\"}}");
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            }
        });
        let mut command = if cfg!(windows) { tokio::process::Command::new("cmd") } else { tokio::process::Command::new("sleep") };
        let child = command.args(if cfg!(windows) { &["/C", "pause"][..] } else { &["30"][..] }).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).kill_on_drop(true).spawn().unwrap();
        let server = WhisperServer { child: std::sync::Mutex::new(child), url, client: reqwest::Client::new() };
        assert_eq!(server.transcribe(&[0.0; 160], "en").await.unwrap(), "");
        assert_eq!(server.transcribe(&[0.0; 160], "en").await.unwrap(), "open the mail");
        assert!(server.alive());
        server.child.lock().unwrap().start_kill().unwrap();
        for _ in 0..100 {
            if !server.alive() { break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!server.alive());
    }

    #[tokio::test]
    async fn missing_binary_is_an_error() {
        let err = WhisperServer::start(Path::new("no-such-whisper.exe"), Path::new("x.bin"), Duration::from_secs(2)).await;
        assert!(err.is_err());
    }

    /// يستخدم ملفات whisper المنزّلة مسبقاً إن وُجدت، وصوت SAPI بلا إنترنت.
    #[tokio::test]
    #[cfg(windows)]
    async fn transcribes_live_speech_with_resident_server() {
        let Some((bin, model)) = whisper_server_paths(&home()) else {
            eprintln!("SKIP: whisper-server not installed");
            return;
        };
        let wav = crate::speech::synthesize_sapi("Please open the browser and check my email.").await.unwrap();
        let samples = crate::duplex::audio::decode_wav_mono16k(&wav).unwrap();
        let server = WhisperServer::start(&bin, &model, Duration::from_secs(30)).await.expect("start");
        // الدور الأول يسخّن الخادم؛ نقيس الثاني كما في المحادثة الفعلية
        server.transcribe(&samples, "en").await.expect("warmup");
        let t = std::time::Instant::now();
        let text = server.transcribe(&samples, "en").await.expect("transcribe");
        let ms = t.elapsed().as_millis();
        eprintln!("whisper-server base: {ms} ms for {:.2}s audio → {text:?}", samples.len() as f32 / 16_000.0);
        let lower = text.to_lowercase();
        assert!(lower.contains("browser") && lower.contains("email"), "{text}");
    }
}
