use super::*;

#[test]
fn rate_limit_delay_follows_the_server_hint() {
    let payload = json!([{"error": {"code": 429, "details": [{"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "17s"}]}}]);
    assert_eq!(retry_delay(&payload, 1).as_secs(), 17);
    assert_eq!(retry_delay(&Value::Null, 2).as_secs(), 10);
    assert_eq!(retry_delay(&json!({"retryDelay": "900s"}), 1).as_secs(), 60);
}

#[test]
fn gemini_thought_signature_round_trips_with_tool_calls() {
    let reply = json!({"choices": [{"message": {"content": null, "tool_calls": [{
        "id": "c1", "type": "function", "function": {"name": "computer", "arguments": "{}"},
        "extra_content": {"google": {"thought_signature": "sig123"}}
    }]}}]});
    let parsed = parse_openai(&reply);
    assert_eq!(parsed.tool_calls[0].extra.as_ref().unwrap()["google"]["thought_signature"], "sig123");
    let msg = ChatMessage { role: "assistant".into(), content: String::new(), tool_calls: parsed.tool_calls, tool_call_id: None, images: Vec::new() };
    let body = openai_body(&ChatRequest { model: "m".into(), messages: vec![msg], tools: Vec::new(), temperature: 0.0 });
    assert_eq!(body["messages"][0]["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "sig123");
}

#[test]
fn gemini_list_keeps_only_chat_models() {
    let payload = serde_json::json!({"models": [
        {"name": "models/antigravity-preview-05-2026", "supportedGenerationMethods": ["generateContent"]},
        {"name": "models/gemini-3.5-flash-lite", "displayName": "Gemini 3.5 Flash-Lite", "supportedGenerationMethods": ["generateContent", "countTokens"]},
        {"name": "models/lyria-3.5", "supportedGenerationMethods": ["generateContent"]},
        {"name": "models/text-x", "supportedGenerationMethods": ["predict"]}
    ]});
    let ids: Vec<String> = parse_gemini_models(&payload).into_iter().map(|m| m.id).collect();
    assert_eq!(ids, vec!["gemini-3.5-flash-lite"]);
}

#[test]
fn tidy_keeps_chat_models_sorted_and_unique() {
    let raw = ["gpt-5", "text-embedding-3-large", "tts-1", "gpt-4o", "whisper-1", "dall-e-3", "gpt-4o", "o4-mini"]
        .iter()
        .map(|id| ModelInfo { id: (*id).into(), label: (*id).into() })
        .collect();
    let ids: Vec<String> = tidy_models(raw).into_iter().map(|m| m.id).collect();
    assert_eq!(ids, vec!["gpt-4o", "gpt-5", "o4-mini"]);
}

#[test]
fn cloud_lists_get_a_longer_timeout() {
    assert!(models_timeout("https://openrouter.ai/api/v1") > models_timeout("http://127.0.0.1:11434"));
}

#[test]
fn ollama_window_prefers_the_loaded_size() {
    let ps = json!({"models": [{"name": "qwen3:4b", "model": "qwen3:4b", "context_length": 4096}]});
    assert_eq!(parse_ollama_ps_context(&ps, "qwen3:4b"), Some(4096));
    assert_eq!(parse_ollama_ps_context(&ps, "llama3"), None);
    let show = json!({"model_info": {"general.architecture": "qwen3", "qwen3.context_length": 40960}});
    assert_eq!(parse_ollama_show_context(&show), Some(40960));
    assert_eq!(choose_ollama_window(Some(16384), Some(40960)), 16384);
    assert_eq!(choose_ollama_window(None, Some(40960)), 4096, "training max is not what /v1 runs with");
    assert_eq!(choose_ollama_window(None, Some(2048)), 2048);
    assert_eq!(choose_ollama_window(None, None), OLLAMA_DEFAULT_WINDOW);
    assert_eq!(default_window("lmstudio"), LOCAL_DEFAULT_WINDOW);
    assert_eq!(default_window("anthropic"), CLOUD_DEFAULT_WINDOW);
}

#[test]
fn anthropic_reply_limit_follows_the_model() {
    assert_eq!(anthropic_default_max_tokens("claude-3-haiku-20240307"), 4_096);
    assert_eq!(anthropic_default_max_tokens("claude-3-5-sonnet-latest"), 8_192);
    assert_eq!(anthropic_default_max_tokens("claude-3-7-sonnet-latest"), 16_000);
    assert_eq!(anthropic_default_max_tokens("claude-sonnet-4-5"), 16_000);
}

#[tokio::test]
async fn connect_failures_are_retried_a_bounded_number_of_times() {
    // منفذ مغلق: فشل اتصال؛ محاولة أولى + مرتان
    let port = { let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
    let tries = std::sync::atomic::AtomicUsize::new(0);
    let delays = [std::time::Duration::from_millis(1); 2];
    let out = send_retrying(|| { tries.fetch_add(1, std::sync::atomic::Ordering::SeqCst); http().get(format!("http://127.0.0.1:{port}/")) }, &delays).await;
    assert!(out.is_err());
    assert_eq!(tries.load(std::sync::atomic::Ordering::SeqCst), 3);
}

#[tokio::test]
async fn client_errors_are_not_retried() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = accepted.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let _ = socket.write_all(b"HTTP/1.1 400 Bad Request\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
        }
    });
    let delays = [std::time::Duration::from_millis(1); 2];
    let response = send_retrying(|| http().get(format!("http://127.0.0.1:{port}/")), &delays).await.unwrap();
    assert_eq!(response.status().as_u16(), 400);
    assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 1);
}
