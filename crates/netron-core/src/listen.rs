/**
 * التقاط الميكروفون ونسخ الهمس المحلي.
 * النموذج والأداة يُنزَّلان بضغطة واحدة إلى مجلد نترون، بلا تثبيت يدوي.
 */
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use crate::duplex::audio::{downmix, rms, write_wav16k};

const WHISPER_TAG: &str = "b5454";
/// نموذج base متعدد اللغات: أدق بكثير من tiny في العربية مع بقائه سريعاً على المعالج.
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub path: String,
    pub energies: Vec<f32>,
    pub heard: bool,
    pub sample_rate: u32,
    pub device: String,
    /// العينات 16 كيلوهرتز أحادية بعد رفع الكسب (لكاشف الكلام والخادم المقيم).
    pub samples: Vec<f32>,
}

pub fn model_path(home: &Path) -> PathBuf {
    home.join("models").join("ggml-base.bin")
}

pub fn bin_dir(home: &Path) -> PathBuf {
    home.join("bin").join("whisper")
}

fn asset_name() -> &'static str {
    if cfg!(windows) {
        "whisper-bin-x64.zip"
    } else if cfg!(target_arch = "aarch64") {
        "whisper-bin-ubuntu-arm64.tar.gz"
    } else {
        "whisper-bin-ubuntu-x64.tar.gz"
    }
}

/// بصمات SHA-256 الرسمية (من إصدار GitHub ‏b5454 ومؤشر LFS في Hugging Face).
/// ملف لا يطابق بصمته يُحذف ولا يُشغَّل أبداً: حماية من تنزيل معدَّل أو تالف.
const MODEL_SHA256: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";

fn asset_sha256() -> &'static str {
    match asset_name() {
        "whisper-bin-x64.zip" => "6ba69e3482d7826214f90a6a9c84ca07782aec1e1d0c6a7c30c994fd5d816ccb",
        "whisper-bin-ubuntu-arm64.tar.gz" => "6b95ebfc60447df48e70ef00a73bdc3f41679ed2d01ef465827206a2ff325149",
        _ => "a72becf15d7917f990f6313867a52638b82b7f9ef237fb0c980dac56a135781c",
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn whisper_status(home: &Path) -> (bool, bool, String) {
    let model = model_path(home);
    let bin = find_whisper_bin(&bin_dir(home));
    let detail = match (&bin, model.exists()) {
        (Some(path), true) => format!("Ready ({})", path.display()),
        (Some(_), false) => "Recognizer is present. The speech model is not downloaded yet.".into(),
        (None, true) => "Model is present. The whisper.cpp binary is not downloaded yet.".into(),
        (None, false) => "Not downloaded yet. NETRON fetches whisper.cpp and the speech model automatically on first start.".into(),
    };
    (bin.is_some(), model.exists(), detail)
}

/// قفل يمنع تنزيلين متزامنين لنفس الملفات (بدء التشغيل + أول استماع).
static INSTALL_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();

pub async fn ensure_whisper(home: &Path) -> Result<(), String> {
    let _guard = INSTALL_LOCK.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;
    let model = model_path(home);
    if !model.exists() {
        download(MODEL_URL, &model, MODEL_SHA256).await?;
    }
    if !installed(&bin_dir(home)) {
        let archive = home.join("bin").join(asset_name());
        let url = format!("https://github.com/ggml-org/whisper.cpp/releases/download/{WHISPER_TAG}/{}", asset_name());
        download(&url, &archive, asset_sha256()).await?;
        let dest = bin_dir(home);
        tokio::task::spawn_blocking(move || {
            extract_whole(&archive, &dest)?;
            let _ = std::fs::remove_file(&archive);
            Ok::<(), String>(())
        })
        .await
        .map_err(|err| err.to_string())??;
    }
    if find_whisper_bin(&bin_dir(home)).is_none() || !model.exists() {
        return Err("Download finished but whisper.cpp is still missing.".into());
    }
    Ok(())
}

/// النسخة كاملة؟ وجود whisper-cli وحده لا يكفي: فك ضغط انقطع في منتصفه كان يُعدّ تثبيتاً للأبد.
/// يُفحص آخر ما يُستخرج (الخادم، ومكتبته على ويندوز).
fn installed(root: &Path) -> bool {
    let last: &[&str] = if cfg!(windows) { &["whisper-server.exe", "whisper.dll"] } else { &["whisper-server"] };
    find_whisper_bin(root).is_some_and(|cli| last.iter().all(|name| cli.with_file_name(name).exists()))
}

/// يفك الأرشيف في مجلد مؤقت ثم ينقله دفعة واحدة، فلا يبقى تثبيت ناقص عند الانقطاع.
fn extract_whole(archive: &Path, dest: &Path) -> Result<(), String> {
    let staging = dest.with_extension("unpacking");
    let _ = std::fs::remove_dir_all(&staging);
    extract(archive, &staging)?;
    let _ = std::fs::remove_dir_all(dest);
    std::fs::rename(&staging, dest).map_err(|err| err.to_string())
}

/// ينزّل إلى ملف ‎.partial‎ ويستأنفه في المحاولة التالية. المهلة لكل قراءة لا للملف كله:
/// حد 10 دقائق كان يُفشل الاتصال البطيء دائماً ويعيده من الصفر.
async fn download(url: &str, dest: &Path, sha256: &str) -> Result<(), String> {
    use sha2::Digest;
    use tokio::io::AsyncWriteExt;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".partial");
    let partial = dest.with_file_name(name);
    let (mut hasher, mut have) = hash_existing(partial.clone()).await?;
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|err| err.to_string())?;
    let mut request = client.get(url);
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let mut response = request.send().await.map_err(|err| format!("Download failed: {err}"))?;
    let status = response.status();
    // 416 = لا بقية للملف: المتبقي هو فحص البصمة
    let complete = have > 0 && status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE;
    if !complete {
        if !status.is_success() {
            return Err(format!("Download HTTP {status}"));
        }
        // خادم لا يدعم الاستئناف يعيد الملف كله
        if status != reqwest::StatusCode::PARTIAL_CONTENT {
            (hasher, have) = (sha2::Sha256::new(), 0);
        }
        let file = tokio::fs::OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(&partial).await.map_err(|err| err.to_string())?;
        let mut file = tokio::io::BufWriter::with_capacity(1 << 20, file);
        let result = loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    hasher.update(&chunk);
                    if let Err(err) = file.write_all(&chunk).await {
                        break Err(err.to_string());
                    }
                }
                Ok(None) => break Ok(()),
                Err(err) => break Err(format!("Download interrupted: {err}. It resumes from here next time.")),
            }
        };
        // ما وصل يُكتب حتى عند الانقطاع ليُستأنف منه
        file.flush().await.map_err(|err| err.to_string())?;
        result?;
    }
    let digest = hex(&hasher.finalize());
    if digest != sha256 {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(format!("Downloaded file failed its integrity check (SHA-256 {digest}); it was discarded."));
    }
    tokio::fs::rename(&partial, dest).await.map_err(|err| err.to_string())
}

/// بصمة ما نُزّل سابقاً وحجمه.
async fn hash_existing(path: PathBuf) -> Result<(sha2::Sha256, u64), String> {
    tokio::task::spawn_blocking(move || {
        use sha2::Digest;
        let mut hasher = sha2::Sha256::new();
        let size = match std::fs::File::open(&path) {
            Ok(mut file) => std::io::copy(&mut file, &mut hasher).map_err(|err| err.to_string())?,
            Err(_) => 0,
        };
        Ok((hasher, size))
    })
    .await
    .map_err(|err| err.to_string())?
}

fn extract(archive: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|err| err.to_string())?;
    let name = archive.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.ends_with(".zip") {
        let file = std::fs::File::open(archive).map_err(|err| err.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|err| err.to_string())?;
        return extract_zip(&mut zip, dest);
    }
    let file = std::fs::File::open(archive).map_err(|err| err.to_string())?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    // tar يرفض «..» والمسارات المطلقة في unpack؛ نمنع الروابط أيضاً
    for entry in archive.entries().map_err(|err| err.to_string())? {
        let mut entry = entry.map_err(|err| err.to_string())?;
        let kind = entry.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            continue;
        }
        entry.unpack_in(dest).map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// استخراج محصور: لا روابط رمزية، ولا مسار يخرج من المجلد (RUSTSEC-2026-0368/0369)، ولا حجم مفرط.
fn extract_zip<R: std::io::Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, dest: &Path) -> Result<(), String> {
    const MAX_ENTRY: u64 = 2 * 1024 * 1024 * 1024;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|err| err.to_string())?;
        if entry.is_symlink() {
            continue;
        }
        let Some(relative) = entry.enclosed_name() else { continue };
        let target = dest.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|err| err.to_string())?;
            continue;
        }
        if entry.size() > MAX_ENTRY {
            return Err(format!("{} is too large to extract.", target.display()));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let mut out = std::fs::File::create(&target).map_err(|err| err.to_string())?;
        std::io::copy(&mut std::io::Read::take(&mut entry, MAX_ENTRY), &mut out).map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// يختار الأداة حسب الأولوية لا حسب ترتيب الملفات: whisper-cli أولاً،
/// لأن main.exe في الإصدارات الحديثة مجرد غلاف مهمل يطبع تحذيراً ويخرج بخطأ.
pub fn find_whisper_bin(root: &Path) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["whisper-cli.exe", "whisper.exe", "main.exe"] } else { &["whisper-cli", "whisper", "main"] };
    let mut hits: Vec<(usize, PathBuf)> = Vec::new();
    let _ = walk_files(root, &mut |path| {
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if let Some(rank) = names.iter().position(|name| *name == file_name) {
            hits.push((rank, path.to_path_buf()));
        }
    });
    hits.into_iter().min_by_key(|(rank, _)| *rank).map(|(_, path)| path)
}

fn walk_files(dir: &Path, found: &mut dyn FnMut(&Path)) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, found)?;
        } else {
            found(&path);
        }
    }
    Ok(())
}

pub fn capture_utterance(dest: &Path, max_secs: f32) -> Result<Capture, String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or_else(|| "No microphone is available on this machine.".to_string())?;
    let device_name = device.name().unwrap_or_else(|_| "microphone".into());
    let supported = device.default_input_config().map_err(|err| format!("Microphone config failed: {err}"))?;
    let channels = supported.channels().max(1) as usize;
    let source_rate = supported.sample_rate().0;
    let config = supported.config();
    let (tx, rx) = mpsc::channel::<Vec<f32>>();
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => {
            let tx = tx.clone();
            device.build_input_stream(&config, move |data: &[f32], _| { let _ = tx.send(downmix(data, channels, |s| s)); }, |err| eprintln!("mic {err}"), None)
        }
        cpal::SampleFormat::I16 => {
            let tx = tx.clone();
            device.build_input_stream(&config, move |data: &[i16], _| {
                let floats: Vec<f32> = data.iter().map(|sample| *sample as f32 / i16::MAX as f32).collect();
                let _ = tx.send(downmix(&floats, channels, |s| s));
            }, |err| eprintln!("mic {err}"), None)
        }
        cpal::SampleFormat::U16 => {
            let tx = tx.clone();
            device.build_input_stream(&config, move |data: &[u16], _| {
                let floats: Vec<f32> = data.iter().map(|sample| (*sample as f32 / u16::MAX as f32) * 2.0 - 1.0).collect();
                let _ = tx.send(downmix(&floats, channels, |s| s));
            }, |err| eprintln!("mic {err}"), None)
        }
        other => return Err(format!("This microphone format is not supported: {other:?}")),
    }
    .map_err(|err| format!("Could not open the microphone: {err}"))?;
    stream.play().map_err(|err| format!("Could not start the microphone: {err}"))?;
    let started = std::time::Instant::now();
    let limit = std::time::Duration::from_secs_f32(max_secs.clamp(1.0, 15.0));
    let mut samples = Vec::<f32>::new();
    let mut gate = SpeechGate::new(source_rate);
    while started.elapsed() < limit {
        match rx.recv_timeout(std::time::Duration::from_millis(250)) {
            Ok(frame) => {
                let done = gate.push_frame(rms(&frame), frame.len());
                samples.extend(frame);
                if done {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(stream);
    let mut resampled = resample(&samples, source_rate, 16_000);
    let energies = frame_energy(&resampled, 320);
    let heard = gate.heard();
    // الميكروفونات الهادئة تُرفع إلى مستوى يفهمه الهمس
    normalize_gain(&mut resampled);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    write_wav16k(dest, &resampled).map_err(|err| err.to_string())?;
    Ok(Capture { path: dest.display().to_string(), energies, heard, sample_rate: 16_000, device: device_name, samples: resampled })
}

/// كاشف كلام متكيّف: يقدّر ضجيج الخلفية من الإطارات الهادئة ويعتبر الكلام
/// ما تجاوز أضعاف الضجيج، فيعمل مع الميكروفونات الهادئة والصاخبة معاً.
#[derive(Debug, Default)]
pub struct SpeechGate {
    noise: f32,
    frames: u32,
    speech: bool,
    /// معدل العينات (0 = 16 كيلوهرتز): العدّ بالعينات لا بعدد استدعاءات الجهاز.
    rate: u32,
    voiced: usize,
    silence: usize,
}

impl SpeechGate {
    const MIN_THRESHOLD: f32 = 0.0025;
    const MAX_THRESHOLD: f32 = 0.02;
    /// 1.2 ثانية صمت بعد الكلام تُنهي الجملة؛ كانت 120 «استدعاء» فتختلف المدة حسب حجم إطار الجهاز
    const END_SILENCE_MS: usize = 1_200;
    /// 30ms فوق العتبة على الأقل حتى لا تُحسب نقرة كلاماً
    const MIN_VOICED_MS: usize = 30;

    pub fn new(rate: u32) -> Self {
        Self { rate, ..Self::default() }
    }

    fn samples_for(&self, ms: usize) -> usize {
        let rate = if self.rate == 0 { 16_000 } else { self.rate as usize };
        rate * ms / 1_000
    }

    pub fn threshold(&self) -> f32 {
        (self.noise * 3.5).clamp(Self::MIN_THRESHOLD, Self::MAX_THRESHOLD)
    }

    /// يضيف طاقة إطار مدته 10ms؛ يعيد true عندما تنتهي الجملة.
    pub fn push(&mut self, energy: f32) -> bool {
        let len = self.samples_for(10);
        self.push_frame(energy, len)
    }

    /// يضيف طاقة إطار طوله `len` عينة؛ يعيد true عندما تنتهي الجملة.
    pub fn push_frame(&mut self, energy: f32, len: usize) -> bool {
        self.frames += 1;
        if self.frames == 1 {
            self.noise = energy;
        }
        if energy > self.threshold() {
            self.voiced += len;
            if self.voiced >= self.samples_for(Self::MIN_VOICED_MS) {
                self.speech = true;
            }
            self.silence = 0;
        } else {
            self.voiced = 0;
            // تحديث الضجيج من الإطارات الهادئة فقط
            self.noise = self.noise * 0.95 + energy * 0.05;
            if self.speech {
                self.silence += len;
            }
        }
        self.speech && self.silence > self.samples_for(Self::END_SILENCE_MS)
    }

    pub fn heard(&self) -> bool {
        self.speech
    }
}

/// يرفع الذروة إلى 0.9 بحد أقصى 40 ضعفاً، ولا يضخّم الصمت المحض.
pub fn normalize_gain(samples: &mut [f32]) {
    let peak = samples.iter().fold(0.0f32, |max, s| max.max(s.abs()));
    if peak < 1e-4 {
        return;
    }
    let gain = (0.9 / peak).min(40.0);
    if gain > 1.05 {
        samples.iter_mut().for_each(|s| *s = (*s * gain).clamp(-1.0, 1.0));
    }
}

pub(crate) fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if input.is_empty() || from == 0 || from == to {
        return input.to_vec();
    }
    let filtered = crate::duplex::mic::low_pass(from, to).map(|taps| convolve(input, &taps));
    let input = filtered.as_deref().unwrap_or(input);
    // f64: دقة f32 لا تكفي لموضع العينة في المقاطع الطويلة
    let ratio = f64::from(from) / f64::from(to);
    let out_len = (input.len() as f64 / ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for index in 0..out_len {
        let pos = index as f64 * ratio;
        let left = (pos.floor() as usize).min(input.len() - 1);
        let right = (left + 1).min(input.len() - 1);
        let frac = (pos - left as f64) as f32;
        out.push(input[left] * (1.0 - frac) + input[right] * frac);
    }
    out
}

/// التفاف متمركز بلا تأخير؛ خارج الحدود صمت.
fn convolve(input: &[f32], taps: &[f32]) -> Vec<f32> {
    let half = taps.len() / 2;
    let mut padded = vec![0.0; half];
    padded.extend_from_slice(input);
    padded.resize(input.len() + taps.len() - 1, 0.0);
    padded.windows(taps.len()).map(|w| w.iter().zip(taps).map(|(s, t)| s * t).sum()).collect()
}

fn frame_energy(samples: &[f32], frame: usize) -> Vec<f32> {
    samples.chunks(frame.max(1)).map(rms).collect()
}

pub async fn transcribe_file(home: &Path, wav: &Path, language: &str) -> Result<String, String> {
    let (has_bin, has_model, detail) = whisper_status(home);
    if !has_bin || !has_model {
        return Err(detail);
    }
    let bin = find_whisper_bin(&bin_dir(home)).ok_or(detail)?;
    let model = model_path(home);
    let lang = whisper_lang(language);
    use crate::job::NoWindow;
    let output = tokio::process::Command::new(&bin)
        .no_window()
        .arg("-m")
        .arg(&model)
        .arg("-f")
        .arg(wav)
        .arg("-l")
        .arg(lang)
        .arg("-nt")
        .arg("-np")
        .arg("-t")
        .arg(whisper_threads().to_string())
        .output()
        .await
        .map_err(|err| format!("whisper.cpp failed to start: {err}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("whisper.cpp exited {}: {err}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(clean_transcript(&text))
}

/// عدد خيوط المعالجة: نصف الأنوية بحد أدنى 2 وأقصى 8 حتى لا يُخنق الجهاز.
pub(crate) fn whisper_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(4).clamp(2, 8)
}

fn whisper_lang(language: &str) -> &'static str {
    match language.get(..2).unwrap_or("en") {
        "ar" => "ar",
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        "it" => "it",
        "nl" => "nl",
        "zh" => "zh",
        "ja" => "ja",
        "ko" => "ko",
        _ => "en",
    }
}

/// وسوم الأصوات التي يكتبها الهمس بدل الكلام: (crying) أو *chewing* أو ♪ موسيقى.
fn is_sound_tag(line: &str) -> bool {
    let t = line.trim();
    let wrapped = |open: char, close: char| t.starts_with(open) && t.ends_with(close);
    wrapped('(', ')') || wrapped('*', '*') || wrapped('[', ']') || t.chars().all(|c| c == '♪' || c.is_whitespace() || c.is_ascii_punctuation())
}

pub fn clean_transcript(text: &str) -> String {
    text.lines()
        .map(|line| {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix('[') {
                if let Some(end) = rest.find(']') {
                    return rest[end + 1..].trim();
                }
            }
            line
        })
        .filter(|line| !line.is_empty() && *line != "BLANK_AUDIO" && !is_sound_tag(line))
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

pub async fn transcribe_openai(api_key: &str, wav: &Path, language: &str) -> Result<String, String> {
    let bytes = tokio::fs::read(wav).await.map_err(|err| err.to_string())?;
    let part = reqwest::multipart::Part::bytes(bytes).file_name("speech.wav").mime_str("audio/wav").map_err(|err| err.to_string())?;
    let form = reqwest::multipart::Form::new().part("file", part).text("model", "whisper-1").text("language", whisper_lang(language));
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build().map_err(|err| err.to_string())?;
    let response = client.post("https://api.openai.com/v1/audio/transcriptions").bearer_auth(api_key).multipart(form).send().await.map_err(|err| err.to_string())?;
    let status = response.status();
    let payload: serde_json::Value = response.json().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!("OpenAI transcription HTTP {status}"));
    }
    Ok(payload["text"].as_str().unwrap_or("").trim().to_string())
}

pub async fn transcribe_deepgram(api_key: &str, wav: &Path, language: &str) -> Result<String, String> {
    let bytes = tokio::fs::read(wav).await.map_err(|err| err.to_string())?;
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build().map_err(|err| err.to_string())?;
    let url = format!("https://api.deepgram.com/v1/listen?model=nova-2&language={}", whisper_lang(language));
    let response = client.post(url).header("Authorization", format!("Token {api_key}")).header("Content-Type", "audio/wav").body(bytes).send().await.map_err(|err| err.to_string())?;
    let status = response.status();
    let payload: serde_json::Value = response.json().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!("Deepgram HTTP {status}"));
    }
    Ok(payload["results"]["channels"][0]["alternatives"][0]["transcript"].as_str().unwrap_or("").trim().to_string())
}

/// أسماء الميكروفونات دون حجز خيط async: التعداد يفحص صيغ كل جهاز وقد يأخذ مئات المللي ثانية.
pub async fn microphones() -> Vec<String> {
    tokio::task::spawn_blocking(mic_devices).await.unwrap_or_default()
}

pub fn mic_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices().map(|devices| devices.filter_map(|device| device.name().ok()).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha256_matches_the_known_vector_and_every_asset_has_a_pin() {
        use sha2::Digest;
        assert_eq!(hex(&sha2::Sha256::digest(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(asset_sha256().len(), 64);
        assert_eq!(MODEL_SHA256.len(), 64);
    }

    #[test]
    fn zip_extraction_stays_inside_the_folder() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("netron-zip-{}", uuid::Uuid::new_v4()));
        let dest = dir.join("out");
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("bin/whisper-cli.exe", options).unwrap();
            writer.write_all(b"ok").unwrap();
            writer.start_file("../escape.txt", options).unwrap();
            writer.write_all(b"bad").unwrap();
            writer.finish().unwrap();
        }
        buffer.set_position(0);
        let mut archive = zip::ZipArchive::new(buffer).unwrap();
        extract_zip(&mut archive, &dest).unwrap();
        assert_eq!(std::fs::read(dest.join("bin/whisper-cli.exe")).unwrap(), b"ok");
        assert!(!dir.join("escape.txt").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    use super::*;

    #[test]
    fn wav_header_matches_sixteen_kilohertz_mono() {
        let path = std::env::temp_dir().join(format!("netron-wav-{}.wav", uuid::Uuid::new_v4()));
        let tone: Vec<f32> = (0..160).map(|index| (index as f32 / 16.0).sin() * 0.2).collect();
        write_wav16k(&path, &tone).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"RIFF"));
        assert_eq!(&bytes[8..12], b"WAVE");
        assert!(bytes.len() > 44 + 100);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn transcript_cleaner_drops_blank_markers() {
        assert_eq!(clean_transcript("[00:00.000 --> 00:01.000] hello netron\n"), "hello netron");
        assert_eq!(clean_transcript("BLANK_AUDIO"), "");
        assert_eq!(clean_transcript("(crying)"), "");
        assert_eq!(clean_transcript(" *chewing* "), "");
        assert_eq!(clean_transcript("مرحباً"), "مرحباً");
    }

    #[test]
    fn gate_detects_quiet_microphone_speech() {
        // ميكروفون هادئ: ضجيج 0.0008 وكلام 0.006 (أقل بكثير من العتبة القديمة 0.02)
        let mut gate = SpeechGate::default();
        for _ in 0..50 { gate.push(0.0008); }
        for _ in 0..40 { gate.push(0.006); }
        assert!(gate.heard());
    }

    #[test]
    fn gate_ignores_steady_background_noise() {
        let mut gate = SpeechGate::default();
        for _ in 0..300 { gate.push(0.004); }
        assert!(!gate.heard());
    }

    #[test]
    fn gate_ends_after_trailing_silence() {
        let mut gate = SpeechGate::default();
        for _ in 0..30 { gate.push(0.001); }
        for _ in 0..30 { assert!(!gate.push(0.05)); }
        let ended = (0..200).any(|_| gate.push(0.001));
        assert!(ended);
    }

    /// نهاية الجملة بالزمن لا بعدد الاستدعاءات: جهاز يرسل إطارات 40ms ينتهي بعد ~1.2 ث صمت
    /// مثل جهاز يرسل إطارات 10ms (كان الأول ينتظر 4.8 ث).
    #[test]
    fn gate_end_of_speech_is_time_based_across_devices() {
        for frame_ms in [10usize, 40] {
            let rate = 48_000u32;
            let len = rate as usize * frame_ms / 1000;
            let mut gate = SpeechGate::new(rate);
            for _ in 0..(300 / frame_ms) { gate.push_frame(0.001, len); }
            for _ in 0..(500 / frame_ms) { assert!(!gate.push_frame(0.05, len)); }
            let mut silent_ms = 0;
            while !gate.push_frame(0.001, len) {
                silent_ms += frame_ms;
                assert!(silent_ms < 3_000, "never ended with {frame_ms}ms frames");
            }
            assert!((1_100..=1_300).contains(&silent_ms), "{frame_ms}ms frames ended after {silent_ms}ms");
        }
    }

    #[test]
    fn gain_lifts_quiet_audio_and_keeps_silence() {
        let mut quiet = vec![0.0f32, 0.03, -0.03, 0.01];
        normalize_gain(&mut quiet);
        assert!((quiet[1] - 0.9).abs() < 1e-3);
        let mut silent = vec![0.0f32; 8];
        normalize_gain(&mut silent);
        assert!(silent.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn prefers_whisper_cli_over_deprecated_main() {
        let root = std::env::temp_dir().join(format!("netron-bin-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("Release")).unwrap();
        let ext = if cfg!(windows) { ".exe" } else { "" };
        std::fs::write(root.join("Release").join(format!("main{ext}")), b"").unwrap();
        std::fs::write(root.join("Release").join(format!("whisper-cli{ext}")), b"").unwrap();
        let found = find_whisper_bin(&root).unwrap();
        assert_eq!(found.file_name().unwrap().to_str().unwrap(), format!("whisper-cli{ext}"));
        let _ = std::fs::remove_dir_all(root);
    }

    /// ملف HTTP محلي يقطع الاتصال في منتصفه مرة، ثم يخدم طلب Range: التنزيل يُستأنف ولا يُعاد.
    #[tokio::test]
    async fn an_interrupted_download_resumes_and_is_verified() {
        use sha2::Digest;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let body: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
        let digest = hex(&sha2::Sha256::digest(&body));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let served = body.clone();
        let server = tokio::spawn(async move {
            let mut ranges = Vec::new();
            for turn in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = vec![0u8; 4096];
                let n = socket.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..n]).to_lowercase();
                let from: usize = request.split("range: bytes=").nth(1).and_then(|r| r.split('-').next()).and_then(|r| r.parse().ok()).unwrap_or(0);
                ranges.push(from);
                let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                let rest = &served[from..];
                socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len()).as_bytes()).await.unwrap();
                socket.write_all(if turn == 0 { &rest[..20_000] } else { rest }).await.unwrap();
                socket.shutdown().await.unwrap();
            }
            ranges
        });
        let dir = std::env::temp_dir().join(format!("netron-dl-{}", uuid::Uuid::new_v4()));
        let dest = dir.join("model.bin");
        assert!(download(&url, &dest, &digest).await.unwrap_err().contains("interrupted"));
        assert!(!dest.exists(), "a half file is never installed");
        download(&url, &dest, &digest).await.expect("resumed");
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        assert_eq!(server.await.unwrap(), vec![0, 20_000]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// فك ضغط انقطع: whisper-cli موجود والخادم أو مكتبته غائبان = ليس تثبيتاً.
    #[test]
    fn a_half_extracted_install_is_not_accepted() {
        let root = std::env::temp_dir().join(format!("netron-half-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("Release")).unwrap();
        let ext = if cfg!(windows) { ".exe" } else { "" };
        std::fs::write(root.join("Release").join(format!("whisper-cli{ext}")), b"").unwrap();
        assert!(!installed(&root));
        std::fs::write(root.join("Release").join(format!("whisper-server{ext}")), b"").unwrap();
        std::fs::write(root.join("Release").join("whisper.dll"), b"").unwrap();
        assert!(installed(&root));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    #[ignore = "needs network"]
    async fn transcribes_a_known_english_phrase() {
        let home = std::env::temp_dir().join("netron-whisper-home");
        std::fs::create_dir_all(&home).unwrap();
        ensure_whisper(&home).await.expect("whisper download");
        let mp3 = home.join("sample.mp3");
        let audio = crate::speech::synthesize_edge("This is a test.", "en-US-JennyNeural", 1.0, 0.0).await.expect("tts");
        std::fs::write(&mp3, audio).unwrap();
        let wav = home.join("sample.wav");
        let status = std::process::Command::new("ffmpeg").args(["-y", "-i"]).arg(&mp3).args(["-ar", "16000", "-ac", "1"]).arg(&wav).status().unwrap();
        assert!(status.success());
        let text = transcribe_file(&home, &wav, "en-US").await.expect("transcript");
        assert!(text.to_lowercase().contains("test"), "{text}");
    }

    #[tokio::test]
    #[ignore = "needs network"]
    async fn transcribes_saudi_arabic_speech() {
        let home = std::env::temp_dir().join("netron-whisper-home");
        std::fs::create_dir_all(&home).unwrap();
        ensure_whisper(&home).await.expect("whisper download");
        let mp3 = home.join("sample-ar.mp3");
        let audio = crate::speech::synthesize_edge("مرحبا، كيف حالك اليوم؟", "ar-SA-HamedNeural", 1.0, 0.0).await.expect("tts");
        std::fs::write(&mp3, audio).unwrap();
        let wav = home.join("sample-ar.wav");
        let status = std::process::Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-i"]).arg(&mp3).args(["-ar", "16000", "-ac", "1"]).arg(&wav).status().unwrap();
        assert!(status.success());
        let text = transcribe_file(&home, &wav, "ar-SA").await.expect("transcript");
        println!("arabic transcript: {text}");
        assert!(text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)), "{text}");
    }
}
