use super::*;

#[test]
fn incoming_images_are_validated() {
    let ok = checked_images(vec![ImagePart { mime: "".into(), data: "data:image/PNG;base64,iVBORw0KGgo=".into() }]).unwrap();
    assert_eq!((ok[0].mime.as_str(), ok[0].data.as_str()), ("image/png", "iVBORw0KGgo="));
    assert!(checked_images(vec![ImagePart { mime: "text/html".into(), data: "PGI+".into() }]).is_err());
    assert!(checked_images(vec![ImagePart { mime: "image/png".into(), data: String::new() }]).is_err());
    assert!(checked_images(vec![ImagePart { mime: "image/png".into(), data: "AAAA".into() }; MAX_IMAGES + 1]).is_err());
}

#[test]
fn images_use_openai_vision_parts() {
    let mut message = ChatMessage::text("user", "what is this?");
    message.images.push(ImagePart { mime: "image/jpeg".into(), data: "QUJD".into() });
    let request = ChatRequest { model: "m".into(), messages: vec![message, ChatMessage::text("assistant", "plain")], tools: Vec::new(), temperature: 0.0 };
    let body = openai_body(&request);
    let parts = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(parts[0]["text"], "what is this?");
    assert_eq!(parts[1]["image_url"]["url"], "data:image/jpeg;base64,QUJD");
    assert_eq!(body["messages"][1]["content"], "plain", "text-only messages stay plain strings");
}

#[test]
fn parses_tool_calls_and_honest_balances() {
    let payload = json!({
        "choices": [{ "message": { "content": "Hi", "tool_calls": [{
            "id": "a", "function": { "name": "web_search", "arguments": "{\"query\":\"riyadh\"}" }
        }]}}]
    });
    let parsed = parse_openai(&payload);
    assert_eq!(parsed.text, "Hi");
    assert_eq!(parsed.tool_calls[0].arguments["query"], "riyadh");
    let anthropic = parse_anthropic(&json!({ "content": [{ "type": "tool_use", "id": "t", "name": "shell", "input": { "command": "ls" } }] }));
    assert_eq!(anthropic.tool_calls[0].arguments["command"], "ls");
    let balance = parse_deepseek_balance(&json!({ "balance_infos": [{ "currency": "USD", "total_balance": "4.50" }] })).unwrap();
    assert_eq!(balance[0].value, "4.50");
    let key = parse_openrouter_key(&json!({ "data": { "usage": 1, "limit": 10, "limit_remaining": 9 } })).unwrap();
    assert_eq!(key.len(), 3);
}

#[test]
fn arabic_weather_uses_the_situation_line() {
    let system = "Reply language: Arabic (Saudi) (ar-SA)\nTime: الثلاثاء\nWeather: 14°C and clear in Riyadh";
    assert!(reflex_answer("كم درجة الطقس؟", system).contains("14°C"));
}

/// نموذج نصي (qwen3:4b) يرفض لقطة الشاشة بـ 400 فتنتهي المهمة؛ يُعاد الطلب بلا صور.
#[test]
fn a_text_only_model_rejection_is_recognised_and_images_are_dropped() {
    let payload = json!({"error":{"code":null,"message":"Multimodal data provided, but model does not support multimodal requests.","type":"invalid_request_error"}});
    assert!(rejects_images(400, &payload));
    assert!(!rejects_images(400, &json!({"error":{"message":"bad tool schema"}})));
    assert!(!rejects_images(500, &payload));
    let mut message = ChatMessage::text("user", "look");
    message.images.push(ImagePart { mime: "image/png".into(), data: "AAAA".into() });
    let request = ChatRequest { model: "m".into(), messages: vec![message], tools: Vec::new(), temperature: 0.0 };
    let stripped = without_images(&request);
    assert!(stripped.messages[0].images.is_empty());
    assert!(stripped.messages[0].content.contains("image was not sent"));
}

/// يخدم ردوداً جاهزة بالترتيب (الأخير يتكرر) ويسجل أجسام الطلبات.
async fn scripted(replies: Vec<(u16, String)>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        let mut n = 0;
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut data = Vec::new();
            let mut buf = [0u8; 8192];
            let body = loop {
                let read = socket.read(&mut buf).await.unwrap_or(0);
                if read == 0 { break Value::Null; }
                data.extend_from_slice(&buf[..read]);
                let text = String::from_utf8_lossy(&data).to_string();
                if let Some((_, body)) = text.split_once("\r\n\r\n") {
                    if let Ok(value) = serde_json::from_str(body) { break value; }
                }
            };
            log.lock().unwrap().push(body);
            let (status, reply) = replies[n.min(replies.len() - 1)].clone();
            n += 1;
            let _ = socket.write_all(format!("HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).as_bytes()).await;
        }
    });
    (base, seen)
}

async fn ask(base: String, model: &str) -> Result<ChatResult, String> {
    let request = ChatRequest { model: model.into(), messages: vec![ChatMessage::text("user", "hi")], tools: Vec::new(), temperature: 0.4 };
    OpenAiCompatible { base, api_key: None, extra_headers: Vec::new() }.complete(request).await
}

/// خطأ داخل رد 200، أو جسم غير مفهوم، أو رد بلا خيارات: كانت كلها تصبح إجابة فارغة ناجحة.
#[tokio::test]
async fn failures_inside_a_successful_response_are_errors() {
    let err = json!({"error": {"message": "Upstream exploded", "code": 400}}).to_string();
    assert!(ask(scripted(vec![(200, err)]).await.0, "m1").await.unwrap_err().contains("Upstream exploded"));
    assert!(ask(scripted(vec![(200, "<html>".into())]).await.0, "m1").await.unwrap_err().contains("unreadable"));
    assert!(ask(scripted(vec![(200, "{}".into())]).await.0, "m1").await.unwrap_err().contains("no answer"));
    let refused = json!({"choices": [{"message": {"content": null, "refusal": "I can't help with that."}, "finish_reason": "stop"}]}).to_string();
    assert!(ask(scripted(vec![(200, refused)]).await.0, "m1").await.unwrap_err().contains("declined"));
    let cut = json!({"choices": [{"message": {"content": "half"}, "finish_reason": "length"}]}).to_string();
    assert!(ask(scripted(vec![(200, cut)]).await.0, "m1").await.unwrap().truncated);
}

/// نموذج يرفض temperature: يُعاد الطلب بدونه مرة ويُتذكر.
#[tokio::test]
async fn a_rejected_temperature_is_dropped_and_remembered() {
    let ok = json!({"choices": [{"message": {"content": "hello"}, "finish_reason": "stop"}]}).to_string();
    let bad = json!({"error": {"message": "`temperature` is not supported for this model."}}).to_string();
    let (base, seen) = scripted(vec![(400, bad), (200, ok)]).await;
    assert_eq!(ask(base.clone(), "picky").await.unwrap().text, "hello");
    assert_eq!(ask(base, "picky").await.unwrap().text, "hello");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.iter().map(|b| b.get("temperature").is_some()).collect::<Vec<_>>(), [true, false, false]);
}

#[test]
fn recent_claude_models_get_no_temperature() {
    for model in suggested_models("anthropic").iter().map(|m| m.id.as_str()).chain(["claude-opus-4-7", "claude-opus-4-8", "claude-sonnet-6", "anthropic/claude-opus-5-5", "o4-mini"]) {
        assert!(!takes_temperature("t", model), "{model}");
    }
    for model in ["claude-3-5-sonnet-latest", "claude-sonnet-4-5", "claude-opus-4-20250514", "claude-haiku-4-5", "gpt-4o", "qwen3:4b"] {
        assert!(takes_temperature("t", model), "{model}");
    }
}

#[test]
fn anthropic_messages_have_no_empty_blocks_and_group_tool_results() {
    let mut image = ChatMessage::text("user", "");
    image.images.push(ImagePart { mime: "image/png".into(), data: "AAAA".into() });
    let call = |id: &str| ToolCall { id: id.into(), name: "list_dir".into(), arguments: json!({}), extra: None };
    let assistant = ChatMessage { tool_calls: vec![call("a"), call("b")], ..ChatMessage::text("assistant", "") };
    let result = |id: &str| ChatMessage { tool_call_id: Some(id.into()), ..ChatMessage::text("tool", "ok") };
    let out = anthropic_messages(&[ChatMessage::text("system", "s"), image, assistant, result("a"), result("b"), ChatMessage::text("user", "next")]);
    assert_eq!(out.len(), 3);
    assert_eq!(out[0]["content"].as_array().unwrap().len(), 1, "no empty text block beside the image");
    assert_eq!(out[1]["content"].as_array().unwrap().len(), 2);
    let last = out[2]["content"].as_array().unwrap();
    assert_eq!(last.iter().map(|b| b["type"].as_str().unwrap()).collect::<Vec<_>>(), ["tool_result", "tool_result", "text"]);
}

#[test]
fn anthropic_stop_reasons_are_understood() {
    assert_eq!(anthropic_stop(&json!({"content": [], "stop_reason": "max_tokens"})), Stop::Length);
    assert!(matches!(anthropic_stop(&json!({"content": [], "stop_reason": "refusal"})), Stop::Refused(_)));
    assert_eq!(anthropic_stop(&json!({"content": [], "stop_reason": "tool_use"})), Stop::Normal);
    assert_eq!(anthropic_stop(&json!({})), Stop::Missing);
}

#[test]
fn tool_arguments_may_be_an_object_and_bad_json_is_flagged() {
    let payload = json!({"choices": [{"message": {"tool_calls": [
        {"function": {"name": "read_file", "arguments": {"path": "a"}}},
        {"function": {"name": "read_file", "arguments": "{\"path\": \"a"}},
    ]}}]});
    let calls = parse_openai(&payload).tool_calls;
    assert_eq!(calls[0].arguments["path"], "a");
    assert!(calls[1].arguments.get(BAD_ARGUMENTS).is_some());
    assert_ne!(calls[0].id, calls[1].id);
}

#[tokio::test]
async fn keys_only_travel_over_https_or_to_this_computer() {
    let client = OpenAiCompatible { base: "http://192.0.2.1/v1".into(), api_key: Some("secret".into()), extra_headers: Vec::new() };
    let err = client.complete(ChatRequest { model: "m".into(), messages: Vec::new(), tools: Vec::new(), temperature: 0.0 }).await.unwrap_err();
    assert!(err.contains("not sent") && !err.contains("secret"), "{err}");
}
