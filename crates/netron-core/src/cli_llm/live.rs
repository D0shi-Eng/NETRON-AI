use super::*;
use crate::providers::ChatMessage;

/// اختبار حي اختياري: `cargo test -p netron-core live_cli -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn live_cli_round_trip() {
    for provider in std::env::var("NETRON_LIVE_CLI").map(|v| v.split(',').map(String::from).collect::<Vec<_>>()).unwrap_or_else(|_| vec!["cli-claude".into(), "cli-codex".into(), "cli-gemini".into(), "cli-hermes".into()]) {
        let provider = provider.as_str();
        let Some(llm) = CliLlm::new(provider) else { println!("{provider}: not installed"); continue };
        let request = ChatRequest {
            model: "default".into(),
            messages: vec![ChatMessage { images: Vec::new(), role: "user".into(), content: "Reply with exactly the word OK and nothing else.".into(), tool_calls: Vec::new(), tool_call_id: None }],
            tools: Vec::new(),
            temperature: 0.0,
        };
        let started = std::time::Instant::now();
        match llm.complete(request).await {
            Ok(r) => println!("{provider}: OK in {:.1}s -> {:?}", started.elapsed().as_secs_f32(), r.text.chars().take(80).collect::<String>()),
            Err(e) => println!("{provider}: ERROR {}", e.chars().take(200).collect::<String>()),
        }
    }
}
