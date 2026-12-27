/**
 * سطر أوامر netron: الحالة، المزوّدون، النماذج، المفاتيح، والذاكرة.
 * يُستدعى من الثنائي نفسه عندما تُمرَّر وسائط، ومن `cargo run -p netron-core` لا،
 * بل من نقطة دخول التطبيق.
 */
use crate::cli_llm::{resolve, CLI_PROVIDERS};
use crate::providers::key_account;
use crate::voice::VOICE_LANGUAGES;
use clap::{Parser, Subcommand};
use std::io::{self, Read};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "netron", version, about = "NETRON local assistant")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Status of local models, keys, installed CLIs and voice
    Doctor,
    /// List the providers
    Providers,
    /// List the models of a provider
    Models { provider: Option<String> },
    /// Check with one word that a model answers. --tool also checks tool calls. Nothing is saved.
    Probe { provider: String, model: String, #[arg(long)] tool: bool },
    /// Choose the active model
    Use { provider: String, model: String },
    /// Balance or usage, when the provider reveals it
    Account { provider: Option<String> },
    /// Save or delete a key: keys set <account> reads it from standard input
    Keys { action: String, account: String, value: Option<String> },
    /// List the installed CLIs (claude, codex, gemini, grok, hermes, ollama)
    Clis,
    /// Run an installed CLI
    ClisRun { id: String, args: Vec<String> },
    /// Search and manage memories
    Memory { action: String, rest: Vec<String> },
    /// Send one message
    Chat { message: Vec<String> },
    /// Run one task and ask y/N for each approval. The conversation is not kept.
    Task { provider: String, model: String, goal: Vec<String> },
    /// Check the microphone and speech recognition by recording a few seconds
    Voice { seconds: Option<f32> },
    /// List the Gemini models your key can use for live conversation
    LiveModels,
    /// Measure the reply time of Gemini Live with a WAV file (16-bit PCM) in place of the microphone
    LiveFeed {
        wav: PathBuf,
        /// Amplitude of constant white noise (0 = none)
        #[arg(long, default_value_t = 0.0)]
        noise: f32,
        #[arg(long, default_value = "gemini-3.1-flash-live-preview")]
        model: String,
        /// Use NETRON's own instructions and reply languages
        #[arg(long)]
        netron: bool,
    },
    /// Print speech detection events from the microphone for a while
    Listen { seconds: Option<f32> },
    /// Install the skills of a folder that contains skills/<name>/SKILL.md
    SkillsInstall { repo: PathBuf },
    /// Print the instructions given to the voice model
    Persona {
        #[arg(long, default_value = "local")]
        engine: String,
    },
    /// Talk with Gemini Live from the terminal (needs a Gemini key)
    Talk {
        #[arg(long, default_value_t = 120.0)]
        seconds: f32,
        #[arg(long, default_value = "gemini-3.1-flash-live-preview")]
        gemini_model: String,
        #[arg(long, default_value = "Charon")]
        gemini_voice: String,
        /// First message, sent as text
        #[arg(long)]
        opening: Option<String>,
    },
}

pub fn run(args: &[String]) -> Result<(), String> {
    let cli = Cli::parse_from(std::iter::once("netron".into()).chain(args.iter().cloned()));
    let home = std::env::var("NETRON_HOME").map(PathBuf::from).unwrap_or_else(|_| {
        std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).map(|h| PathBuf::from(h).join(".netron")).unwrap_or_else(|_| PathBuf::from(".netron"))
    });
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|err| err.to_string())?;
    runtime.block_on(async move {
        match cli.command {
            None | Some(Commands::Doctor) => doctor(&runtime_open(&home)).await,
            Some(Commands::Providers) => providers(&runtime_open(&home)).await,
            Some(Commands::Models { provider }) => models(&runtime_open(&home), provider.as_deref()).await,
            Some(Commands::Task { provider, model, goal }) => task(&runtime_open(&home), &provider, &model, &goal.join(" ")).await,
            Some(Commands::Probe { provider, model, tool }) => {
                match runtime_open(&home).probe(&provider, &model, tool).await {
                    Ok((text, called, ms)) => {
                        let tool_line = match called { Some(true) => " · tool call: PASS", Some(false) => " · tool call: FAIL (no echo call)", None => "" };
                        println!("{provider}/{model}: PASS in {ms} ms · reply: {}{tool_line}", text.trim().chars().take(80).collect::<String>());
                        Ok(())
                    }
                    Err(err) => Err(format!("{provider}/{model}: FAIL · {err}")),
                }
            }
            Some(Commands::Use { provider, model }) => use_model(&runtime_open(&home), &provider, &model).await,
            Some(Commands::Account { provider }) => account(&runtime_open(&home), provider.as_deref()).await,
            Some(Commands::Keys { action, account, value }) => keys(&runtime_open(&home), &action, &account, value).await,
            Some(Commands::Clis) => { print_clis().await; Ok(()) }
            Some(Commands::ClisRun { id, args }) => run_cli(&id, &args).await,
            Some(Commands::Memory { action, rest }) => memory_cmd(&runtime_open(&home), &action, &rest).await,
            Some(Commands::Voice { seconds }) => voice_check(&runtime_open(&home), seconds.unwrap_or(4.0)).await,
            Some(Commands::Talk { gemini_model, gemini_voice, seconds, opening }) => {
                // المفتاح من متغير البيئة أو من مخزن أسرار NETRON (لا يُطبع أبداً)
                let api_key = match std::env::var("GEMINI_API_KEY").ok().filter(|k| !k.trim().is_empty()) {
                    Some(k) => k,
                    None => runtime_open(&home).voice_key("gemini").await.ok_or("No Gemini key. Set GEMINI_API_KEY or save it in Voice → Gemini Live.")?,
                };
                let persona = voice_persona(&home, "gemini-live", &gemini_model).await;
                let config = crate::duplex::live::GeminiLiveConfig { api_key: api_key.trim().to_string(), persona, languages: crate::settings::NetronSettings::load(&home.join("settings.json")).reply_languages(), model: gemini_model, voice: gemini_voice, seconds, events: None, stop: None, opening, vision: None, vision_rx: None };
                crate::duplex::live::run_gemini(config, std::sync::Arc::new(crate::duplex::live::UnconfiguredWorker)).await
            }
            Some(Commands::Listen { seconds }) => listen_live(seconds.unwrap_or(20.0)),
            Some(Commands::LiveModels) => {
                let key = runtime_open(&home).voice_key("gemini").await.ok_or("No Gemini key saved in Voice → Gemini Live.")?;
                let body: serde_json::Value = reqwest::Client::new()
                    .get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000")
                    .header("x-goog-api-key", key.trim())
                    .send().await.map_err(|e| e.to_string())?
                    .json().await.map_err(|e| e.to_string())?;
                for m in body["models"].as_array().into_iter().flatten() {
                    let live = m["supportedGenerationMethods"].as_array().into_iter().flatten().any(|x| x == "bidiGenerateContent");
                    if live { println!("{}", m["name"].as_str().unwrap_or_default()); }
                }
                Ok(())
            }
            Some(Commands::LiveFeed { wav, noise, model, netron }) => {
                let api_key = runtime_open(&home).voice_key("gemini").await.ok_or("No Gemini key saved in Voice → Gemini Live.")?;
                let persona = if netron {
                    let languages = crate::settings::NetronSettings::load(&home.join("settings.json")).reply_languages();
                    Some((voice_persona(&home, "gemini-live", &model).await, languages))
                } else {
                    None
                };
                live_feed(api_key.trim(), &wav, noise, &model, persona).await
            }
            Some(Commands::SkillsInstall { repo }) => {
                let dest = home.join("skills").join("library");
                let report = crate::skill_library::install(&repo, &dest)?;
                println!("installed {} skills into {}", report.installed, dest.display());
                for (name, reason) in &report.rejected {
                    println!("rejected {name}: {reason}");
                }
                Ok(())
            }
            Some(Commands::Persona { engine }) => {
                let model = if engine == "gemini-live" { "gemini-3.1-flash-live-preview" } else { "Qwen3-4B-Instruct-2507" };
                println!("{}", voice_persona(&home, &engine, model).await);
                Ok(())
            }
            Some(Commands::Chat { message }) => chat(&runtime_open(&home), &message.join(" ")).await,
        }
    })
}

fn runtime_open(home: &std::path::Path) -> RuntimeHandle {
    crate::Runtime::open(home.to_path_buf())
}

type RuntimeHandle = std::sync::Arc<crate::Runtime>;

async fn doctor(runtime: &RuntimeHandle) -> Result<(), String> {
    let settings = runtime.settings().await;
    println!("NETRON {}", env!("CARGO_PKG_VERSION"));
    println!("assistant   {}", settings.assistant_name());
    println!("active      {} {}", settings.providers.active.provider_id, settings.providers.active.model);
    println!("voice       {} ({})", settings.voice.language, settings.voice.gender);
    println!("languages   {}", VOICE_LANGUAGES.len());
    let hits = runtime.detect().await;
    println!("local");
    if hits.is_empty() { println!("  none reachable"); }
    for hit in hits { println!("  {}  {}  {} model(s)", hit.name, hit.base_url, hit.models.len()); }
    let accounts = runtime.bootstrap().await["keys"].as_array().cloned().unwrap_or_default();
    println!("stored keys");
    for id in KEY_ACCOUNTS {
        let present = accounts.iter().any(|value| value.as_str() == Some(*id));
        println!("  {id:<14} {}", if present { "key stored" } else { "no key" });
    }
    print_clis().await;
    Ok(())
}

/// كل حساب يُحفظ له مفتاح.
const KEY_ACCOUNTS: &[&str] = &["openai", "anthropic", "gemini", "groq", "deepseek", "xai", "openrouter", "nous", "compatible", "elevenlabs", "deepgram", "openai-voice", "gemini-voice", "telegram"];
/// مزوّدو النماذج السحابية (من الحسابات أعلاه).
const CLOUD_PROVIDERS: &[&str] = &["openai", "anthropic", "gemini", "groq", "deepseek", "xai", "openrouter", "nous", "compatible"];

async fn providers(runtime: &RuntimeHandle) -> Result<(), String> {
    let hits = runtime.detect().await;
    for id in ["ollama", "lmstudio", "llamacpp"] {
        if let Some(hit) = hits.iter().find(|hit| hit.id == id) {
            println!("{id:<14} local    online · {} models", hit.models.len());
        } else {
            println!("{id:<14} local    offline");
        }
    }
    for id in CLOUD_PROVIDERS {
        println!("{id:<14} cloud    {}", if runtime.key_for(id).await.is_some() { "key stored" } else { "no key" });
    }
    for cli in &CLI_PROVIDERS {
        println!("{:<14} cli      {}", cli.provider, if resolve(cli.program).is_some() { "installed" } else { "not installed" });
    }
    println!("{:<14} offline  always available", "reflex");
    Ok(())
}

async fn models(runtime: &RuntimeHandle, provider: Option<&str>) -> Result<(), String> {
    let id = provider.unwrap_or("ollama");
    for model in runtime.models(id).await {
        println!("{}", model.id);
    }
    Ok(())
}

async fn use_model(runtime: &RuntimeHandle, provider: &str, model: &str) -> Result<(), String> {
    let mut settings = runtime.settings().await;
    settings.providers.active.provider_id = provider.into();
    settings.providers.active.model = model.into();
    let value = serde_json::to_value(&settings).map_err(|err| err.to_string())?;
    runtime.save_settings(value).await?;
    println!("Active model is now {provider} / {model}");
    Ok(())
}

async fn account(runtime: &RuntimeHandle, provider: Option<&str>) -> Result<(), String> {
    let ids: Vec<&str> = provider.map(|id| vec![id]).unwrap_or_else(|| CLOUD_PROVIDERS.to_vec());
    for id in ids {
        let status = runtime.account(id).await;
        println!("{id}");
        println!("  {}", status.summary);
        if let Some(fields) = status.reported {
            for field in fields { println!("  {}: {}", field.label, field.value); }
        }
        println!("  {}", status.limitation);
    }
    Ok(())
}

async fn keys(runtime: &RuntimeHandle, action: &str, account: &str, value: Option<String>) -> Result<(), String> {
    if !KEY_ACCOUNTS.contains(&account) && key_account(account).is_none() {
        return Err(format!("Unknown account. Use one of: {}.", KEY_ACCOUNTS.join(", ")));
    }
    if action == "delete" {
        runtime.delete_key(account).await?;
        println!("Deleted {account}");
        return Ok(());
    }
    if action != "set" { return Err("action must be set or delete".into()); }
    let secret = match value {
        Some(value) => value,
        None => {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf).map_err(|err| err.to_string())?;
            buf.trim().to_string()
        }
    };
    if secret.is_empty() { return Err("No secret provided.".into()); }
    runtime.set_key(account, &secret).await?;
    println!("Stored {account}. The value was not printed.");
    Ok(())
}

async fn print_clis() {
    for (id, label) in CLI_PROVIDERS.iter().map(|cli| (cli.program, cli.label)).chain([("ollama", "Ollama")]) {
        let Some(program) = resolve(id) else {
            println!("{id:<10} missing    {label}");
            continue;
        };
        let mut command = tokio::process::Command::new(&program);
        command.arg("--version").stdin(std::process::Stdio::null()).kill_on_drop(true);
        let version = match tokio::time::timeout(std::time::Duration::from_secs(15), command.output()).await {
            Ok(Ok(output)) if output.status.success() => String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or("").trim().to_string(),
            _ => "(--version did not answer)".into(),
        };
        println!("{id:<10} installed  {version}");
    }
}

async fn run_cli(id: &str, args: &[String]) -> Result<(), String> {
    if id != "ollama" && !CLI_PROVIDERS.iter().any(|cli| cli.program == id) {
        return Err("Unknown CLI. Use claude, codex, gemini, grok, hermes, or ollama.".into());
    }
    // المسار الكامل: أدوات npm على ويندوز ملفات ‎.cmd‎ لا يجدها Command بالاسم وحده
    let program = resolve(id).ok_or_else(|| format!("{id} is not installed or not on PATH."))?;
    let output = tokio::process::Command::new(&program).args(args).output().await.map_err(|err| err.to_string())?;
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if output.status.success() { Ok(()) } else { Err(format!("exit {}", output.status.code().unwrap_or(1))) }
}

async fn memory_cmd(runtime: &RuntimeHandle, action: &str, rest: &[String]) -> Result<(), String> {
    match action {
        "list" => {
            for item in runtime.bootstrap().await["memories"].as_array().cloned().unwrap_or_default() {
                println!("{}  {}", item["id"].as_str().unwrap_or(""), item["content"].as_str().unwrap_or(""));
            }
            Ok(())
        }
        "add" => {
            let content = rest.join(" ");
            let _ = runtime.chat(&format!("Remember this exactly using the memory tool: {content}"), None, |_| {}).await;
            println!("Asked the assistant to remember it. If no model is connected, use the HUD memory panel after a model is linked.");
            Ok(())
        }
        _ => Err("memory action must be list or add".into()),
    }
}

/// يتحقق من سلسلة الصوت كاملة على الجهاز الفعلي ويطبع ما سُمع.
async fn voice_check(runtime: &RuntimeHandle, seconds: f32) -> Result<(), String> {
    println!("microphones: {:?}", crate::listen::mic_devices());
    println!("preparing whisper…");
    runtime.ensure_whisper().await?;
    println!("speak now for up to {seconds:.0}s…");
    let result = runtime.listen_once(seconds).await?;
    println!("{}", serde_json::to_string_pretty(&result).map_err(|err| err.to_string())?);
    Ok(())
}

async fn task(runtime: &RuntimeHandle, provider: &str, model: &str, goal: &str) -> Result<(), String> {
    if goal.trim().is_empty() { return Err("goal is required".into()); }
    let conversation = runtime.conversation_new(None, "NETRON task (temporary)").await;
    let id = conversation["id"].as_str().unwrap_or_default().to_string();
    let route = crate::settings::RouteChoice { provider_id: provider.into(), model: model.into() };
    let started = std::time::Instant::now();
    // بطاقات الموافقة تُعرض على المشغّل ويُجاب عنها من لوحة المفاتيح (كانت تُهمل فتنتهي مهلتها كلها):
    // البوابة نفسها لم تتغير، والجواب من إنسان أمام الطرفية لا من الكود.
    let asker = runtime.clone();
    let (ask_tx, mut ask_rx) = tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
    let answering = tokio::spawn(async move {
        while let Some(card) = ask_rx.recv().await {
            let id = card["id"].as_str().unwrap_or_default().to_string();
            println!("\n=== APPROVAL [{}] {} ({}) · {:.0} s\n{}\nAllow? [y/N]: ", card["sessionId"].as_str().unwrap_or("-"), card["tool"].as_str().unwrap_or(""), card["risk"].as_str().unwrap_or(""), started.elapsed().as_secs_f64(), card["detail"].as_str().or(card["summary"].as_str()).unwrap_or(""));
            let line = tokio::task::spawn_blocking(|| { let mut l = String::new(); let _ = std::io::stdin().read_line(&mut l); l }).await.unwrap_or_default();
            let allow = matches!(line.trim().to_lowercase().as_str(), "y" | "yes" | "نعم");
            if !line.trim().is_empty() || allow {
                println!("  approval {} -> {}", id, if asker.resolve(&id, allow).await { if allow { "allowed" } else { "denied" } } else { "expired already" });
            } else {
                println!("  approval {id}: no answer (left to time out)");
            }
        }
    });
    let text = runtime.chat_with(&crate::runtime::jobs::task_goal(goal), Some(id.clone()), route, move |event| {
        let at = started.elapsed().as_secs_f64();
        match event["type"].as_str() {
            Some("approval") if event["id"] != "blocked" => { let _ = ask_tx.send(event.clone()); }
            Some("approval_expired") => println!("[{at:.1}s] approval {} EXPIRED", event["id"].as_str().unwrap_or("")),
            Some("tool-start") => println!("[{at:.1}s] tool {} {}", event["name"].as_str().unwrap_or(""), event["detail"].as_str().unwrap_or("").chars().take(160).collect::<String>()),
            Some("tool-end") => println!("[{at:.1}s]  -> {}", event["output"].as_str().unwrap_or("").replace('\n', " ⏎ ").chars().take(400).collect::<String>()),
            Some("error") => eprintln!("error: {}", event["message"].as_str().unwrap_or("")),
            _ => {}
        }
    }).await;
    answering.abort();
    runtime.conversation_delete(&id).await;
    println!("=== result ({:.0} s)
{text}", started.elapsed().as_secs_f64());
    Ok(())
}

async fn chat(runtime: &RuntimeHandle, message: &str) -> Result<(), String> {
    if message.trim().is_empty() { return Err("message is required".into()); }
    let text = runtime.chat(message, None, |event| {
        if event["type"] == "text" {
            if let Some(text) = event["text"].as_str() { println!("{text}"); }
        }
        if event["type"] == "tool-start" {
            println!("tool {}", event["name"].as_str().unwrap_or(""));
        }
        // الأخطاء كانت تُبتلع فيظهر سطر فارغ دون سبب
        if event["type"] == "error" {
            eprintln!("error: {}", event["message"].as_str().unwrap_or(""));
        }
    }).await;
    if text.is_empty() { println!("(no reply)"); }
    Ok(())
}


async fn live_feed(api_key: &str, wav: &std::path::Path, noise: f32, model: &str, persona: Option<(String, Vec<String>)>) -> Result<(), String> {
    use crate::duplex::gemini_session::{self, GeminiConfig, GeminiOut};
    use std::time::{Duration, Instant};
    let speech = crate::duplex::audio::decode_wav_mono16k(&std::fs::read(wav).map_err(|e| e.to_string())?)?;
    let (mic_tx, mic_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel();
    let (_vision_tx, vision_rx) = tokio::sync::mpsc::unbounded_channel();
    let (bus, events) = crate::duplex::bus::TaskBus::new(std::sync::Arc::new(crate::duplex::live::UnconfiguredWorker));
    let config = GeminiConfig { url: format!("{}?key={api_key}", crate::duplex::gemini::ENDPOINT), model: model.into(), voice: "Charon".into(), persona: String::new(), opening: None, languages: Vec::new(), screen: Default::default() };
    let (persona, languages) = persona.unwrap_or_else(|| ("You are a helpful voice assistant. Answer in one short sentence.".into(), vec!["en".into()]));
    let config = GeminiConfig { persona, languages, ..config };
    let session = tokio::spawn(gemini_session::run(config, mic_rx, std::sync::Arc::new(bus), events, out_tx, vision_rx));
    match tokio::time::timeout(Duration::from_secs(15), out_rx.recv()).await {
        Ok(Some(GeminiOut::Ready)) => {}
        other => return Err(format!("Gemini did not connect: {other:?}")),
    }
    // مولد ضجيج حتمي بسيط
    let mut seed = 12345u32;
    let mut noisy = move |chunk: &mut Vec<f32>| {
        for s in chunk.iter_mut() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *s += ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 2.0 * noise;
        }
    };
    let (silence_before, tail) = (vec![0.0f32; 16_000], vec![0.0f32; 16_000 * 40]);
    let mut stream: Vec<f32> = silence_before;
    stream.extend_from_slice(&speech);
    let speech_end_offset = stream.len();
    stream.extend_from_slice(&tail);
    let start = Instant::now();
    let feeder = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        for (i, piece) in stream.chunks(1_600).enumerate() {
            tick.tick().await;
            let mut chunk = piece.to_vec();
            noisy(&mut chunk);
            if mic_tx.send(chunk).is_err() { break; }
            if (i + 1) * 1_600 >= speech_end_offset && (i * 1_600) < speech_end_offset {
                println!("speech ended at {:.1} s (clock {})", start.elapsed().as_secs_f32(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 100_000).unwrap_or(0));
            }
        }
    });
    let speech_end = Duration::from_secs_f32(speech_end_offset as f32 / 16_000.0);
    let deadline = tokio::time::sleep(Duration::from_secs(45));
    tokio::pin!(deadline);
    let mut first_audio = None;
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            o = out_rx.recv() => match o {
                Some(GeminiOut::Audio(_)) if first_audio.is_none() => {
                    let t = start.elapsed();
                    first_audio = Some(t);
                    println!("first reply audio at {:.1} s → latency after speech {:.2} s (clock {})", t.as_secs_f32(), t.as_secs_f32() - speech_end.as_secs_f32(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 100_000).unwrap_or(0));
                }
                Some(GeminiOut::Heard(t)) => println!("heard: {t}"),
                Some(GeminiOut::Said(t)) => print!("{t}"),
                Some(GeminiOut::Error(e)) => println!("error: {e}"),
                // قياس المقاطعة: الخادم أوقف ردّه لأن المستخدم تكلم فوقه
                Some(GeminiOut::Hush) => println!("\ninterrupted at {:.1} s", start.elapsed().as_secs_f32()),
                Some(_) => {}
                None => break,
            }
        }
        // لا ننهي قبل نهاية الملف كله (قد يحوي كلاماً ثانياً يقاطع الرد)
        if first_audio.is_some_and(|t| start.elapsed() > t.max(speech_end) + Duration::from_secs(4)) { break; }
    }
    println!();
    feeder.abort();
    session.abort();
    match first_audio {
        Some(_) => Ok(()),
        None => Err("NO REPLY within 45 s of the start.".into()),
    }
}

/// تجربة يدوية للأذن الحية: تكلّم واصمت وستظهر الأحداث مع توقيتها.
fn listen_live(seconds: f32) -> Result<(), String> {
    use crate::duplex::{ear::{EarEvent, LiveEar}, mic::{receive, LiveMic, Received}, vad::SegmenterConfig};
    let (tx, rx) = std::sync::mpsc::channel();
    let mic = LiveMic::open(tx)?;
    println!("Listening on {} ({} Hz) for {seconds:.0}s. Speak any time; no button needed.", mic.device, mic.source_rate);
    let mut ear = LiveEar::new(30, SegmenterConfig::default())?;
    let started = std::time::Instant::now();
    let limit = std::time::Duration::from_secs_f32(seconds.clamp(1.0, 600.0));
    while started.elapsed() < limit {
        let samples = match receive(&rx, std::time::Duration::from_millis(200)) {
            Received::Samples(samples) => samples,
            Received::Idle => continue,
            Received::Lost => return Err("The microphone was disconnected.".into()),
        };
        // لا تشغيل صوتي في هذه التجربة، فالمرجع صمت بنفس الطول
        ear.feed_render(&vec![0.0; samples.len()])?;
        for event in ear.feed_capture(&samples)? {
            let at = started.elapsed().as_secs_f32();
            match event {
                EarEvent::SpeechStarted => println!("[{at:6.2}s] speech started"),
                EarEvent::Utterance(s) => println!("[{at:6.2}s] utterance ended ({:.2}s of audio)", s.len() as f32 / 16_000.0),
            }
        }
    }
    Ok(())
}

/// يبني تعليمات الهوية من إعدادات المستخدم. عقل المهام غير مربوط بعد في سطر الأوامر،
/// فيُعلَن «غير مضبوط» بصدق حتى لو اختاره المستخدم في الإعدادات.
async fn voice_persona(home: &std::path::Path, engine: &str, model: &str) -> String {
    let settings = runtime_open(home).settings().await;
    let label = match engine {
        "gemini-live" => "Google Gemini Live",
        _ => "NETRON Local (on-device)",
    };
    crate::duplex::persona::build(&crate::duplex::persona::PersonaContext::from_settings(&settings, label, model, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// القائمتان تتبعان ما تدعمه النواة: حساب جديد بلا سطر هنا كان يختفي من `doctor` و`keys`.
    #[test]
    fn every_supported_account_is_listed() {
        for id in CLOUD_PROVIDERS {
            assert!(KEY_ACCOUNTS.contains(id) && key_account(id) == Some(*id), "{id}");
        }
        for id in ["telegram", "elevenlabs", "deepgram"] {
            assert!(KEY_ACCOUNTS.contains(&id) && key_account(id).is_some(), "{id}");
        }
        for service in ["openai", "gemini"] {
            assert!(KEY_ACCOUNTS.contains(&crate::settings::voice_account(service).as_str()));
        }
    }
}
