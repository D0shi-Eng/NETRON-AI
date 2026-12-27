//! محوّل Google Gemini Live: من كلام إلى كلام عبر WebSocket.
//! البروتوكول (حسب وثائق AI Studio، 2026): الإدخال PCM16 16kHz بترميز base64 في
//! `realtimeInput.audio`، والخرج PCM16 24kHz في `serverContent.modelTurn.parts[].inlineData`.
//! كشف الكلام والمقاطعة يتمان في الخادم (`serverContent.interrupted`).

use base64::Engine as _;
use serde_json::{json, Value};

/// عنوان الإنتاج؛ يُستبدل في الاختبارات بخادم محلي.
pub const ENDPOINT: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
/// معدل الصوت الخارج من Gemini Live.
pub const OUTPUT_RATE: u32 = 24_000;

#[derive(Debug, Clone, PartialEq)]
pub enum GeminiEvent {
    SetupComplete,
    /// عينات الرد بمعدل `OUTPUT_RATE`.
    Audio(Vec<f32>),
    /// ما سمعه Gemini من المستخدم (تفريغ).
    Heard(String),
    /// نص ما نطقه Gemini (تفريغ).
    Said(String),
    /// المستخدم قاطع: أوقف التشغيل وأفرغ الطابور.
    Interrupted,
    TurnComplete,
    ToolCall { id: String, name: String, args: Value },
    /// الخادم سيغلق الاتصال قريباً (حد الجلسة).
    GoAway,
    /// كاشف الخادم: بدأ المستخدم الكلام / انتهى.
    SpeechStarted,
    SpeechEnded,
    /// مقبض استئناف الجلسة: يُستعمل لإعادة الاتصال دون فقد سياق الحوار.
    Resume(String),
    Error(String),
}

/// رسالة الإعداد الأولى.
pub fn setup_message(model: &str, voice: &str, persona: &str) -> Value {
    setup_message_resuming(model, voice, persona, None)
}

/// رسالة الإعداد مع مقبض استئناف اختياري (إعادة الاتصال بعد انقطاع).
/// كشف الكلام يبقى بإعدادات الخادم. بالقياس (`netron live-feed`): END_SENSITIVITY_LOW
/// مع 1200ms لم يمنع الرد على وقفة 1.78 ث (كالافتراضي)، ولم يختلف عنه في وقفة 1.0 ث، وأضاف ~0.3 ث
/// لكل رد؛ و600ms سابقاً قطعت المستخدم. لا يُغيَّر دون قياس يثبت فائدة.
pub fn setup_message_resuming(model: &str, voice: &str, persona: &str, handle: Option<&str>) -> Value {
    let resumption = match handle {
        Some(h) => json!({ "handle": h }),
        None => json!({}),
    };
    let model = if model.starts_with("models/") { model.to_string() } else { format!("models/{model}") };
    json!({
        "setup": {
            "model": model,
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": voice } } }
            },
            "systemInstruction": { "parts": [{ "text": persona }] },
            "tools": [{ "functionDeclarations": [{
                "name": "delegate_task",
                "description": "Hand a real task (files, web, code, email, research, multi-step work) to the task model. Returns immediately; results arrive later.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": { "goal": { "type": "STRING", "description": "Clear, self-contained goal in the user's language." } },
                    "required": ["goal"]
                }
            }, {
                "name": CANCEL_TASK,
                "description": "Really stop a delegated task. Call it whenever the user says stop/cancel/enough/forget it about a running task. Never claim a task stopped without calling this and getting status ok.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": { "taskId": { "type": "INTEGER", "description": "Task to stop; omit to stop every running task." } }
                }
            }, {
                "name": TASK_STATUS,
                "description": "Running delegated tasks with elapsed time and the step each is on. Call it when the user asks how a task is going.",
                "parameters": { "type": "OBJECT", "properties": {} }
            }, {
                "name": LOOK_AT_SCREEN,
                "description": "See the user's screen right now (all monitors). Works only while the user has screen sharing turned on; otherwise it returns status off and you must ask them to turn it on. Call it whenever the user asks what is on the screen, says look/see/this/here, or needs help with something visible. The screenshot arrives as an image frame right before this function's response; answer from what you actually see.",
                "parameters": { "type": "OBJECT", "properties": { "reason": { "type": "STRING", "description": "What to look for." } } }
            }]}],
            "inputAudioTranscription": {},
            "outputAudioTranscription": {},
            "sessionResumption": resumption,
            "contextWindowCompression": { "slidingWindow": {} }
        }
    })
}

/// اسم أداة رؤية الشاشة في جلسة Gemini Live.
pub const LOOK_AT_SCREEN: &str = "look_at_screen";
/// إيقاف مهمة مفوَّضة فعلاً (كان Gemini يقول «توقفت» والمهمة مستمرة: لا أداة إلغاء).
pub const CANCEL_TASK: &str = "cancel_task";
/// حالة المهام الجارية وخطوتها الحالية.
pub const TASK_STATUS: &str = "task_status";

/// إطار صورة (JPEG) يُرسل لـ Gemini Live كمدخل رؤية لحظي.
pub fn image_message(image: &crate::providers::ImagePart) -> Value {
    json!({ "realtimeInput": { "video": { "data": image.data, "mimeType": image.mime } } })
}

/// دفعة صوت من الميكروفون (16kHz) إلى Gemini.
pub fn audio_message(samples_16k: &[f32]) -> Value {
    let bytes: Vec<u8> = samples_16k
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes())
        .collect();
    json!({ "realtimeInput": { "audio": {
        "data": base64::engine::general_purpose::STANDARD.encode(bytes),
        "mimeType": "audio/pcm;rate=16000"
    }}})
}

/// رد على استدعاء أداة.
pub fn tool_response(id: &str, name: &str, result: Value) -> Value {
    json!({ "toolResponse": { "functionResponses": [{ "id": id, "name": name, "response": { "result": result } }] } })
}

/// يحلل رسالة من الخادم إلى أحداث (قد تحمل رسالة واحدة عدة أحداث).
pub fn parse_server(text: &str) -> Vec<GeminiEvent> {
    let Ok(msg) = serde_json::from_str::<Value>(text) else {
        return vec![GeminiEvent::Error(format!("Unreadable Gemini message: {}", text.chars().take(120).collect::<String>()))];
    };
    let mut events = Vec::new();
    if msg.get("setupComplete").is_some() {
        events.push(GeminiEvent::SetupComplete);
    }
    if let Some(err) = msg.get("error") {
        events.push(GeminiEvent::Error(err["message"].as_str().unwrap_or("Gemini error").to_string()));
    }
    if let Some(content) = msg.get("serverContent") {
        if content["interrupted"].as_bool() == Some(true) {
            events.push(GeminiEvent::Interrupted);
        }
        for part in content["modelTurn"]["parts"].as_array().into_iter().flatten() {
            if let Some(data) = part["inlineData"]["data"].as_str() {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) {
                    events.push(GeminiEvent::Audio(bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32767.0).collect()));
                }
            }
        }
        if let Some(t) = content["inputTranscription"]["text"].as_str().filter(|t| !t.trim().is_empty()) {
            events.push(GeminiEvent::Heard(t.to_string()));
        }
        if let Some(t) = content["outputTranscription"]["text"].as_str().filter(|t| !t.trim().is_empty()) {
            events.push(GeminiEvent::Said(t.to_string()));
        }
        if content["turnComplete"].as_bool() == Some(true) {
            events.push(GeminiEvent::TurnComplete);
        }
    }
    for call in msg["toolCall"]["functionCalls"].as_array().into_iter().flatten() {
        events.push(GeminiEvent::ToolCall {
            id: call["id"].as_str().unwrap_or_default().to_string(),
            name: call["name"].as_str().unwrap_or_default().to_string(),
            args: call["args"].clone(),
        });
    }
    match msg["voiceActivity"]["type"].as_str() {
        Some("ACTIVITY_START") => events.push(GeminiEvent::SpeechStarted),
        Some("ACTIVITY_END") => events.push(GeminiEvent::SpeechEnded),
        _ => {}
    }
    let resume = &msg["sessionResumptionUpdate"];
    if resume["resumable"].as_bool() == Some(true) {
        if let Some(h) = resume["newHandle"].as_str().filter(|h| !h.is_empty()) {
            events.push(GeminiEvent::Resume(h.to_string()));
        }
    }
    if msg.get("goAway").is_some() {
        events.push(GeminiEvent::GoAway);
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64_pcm(samples: &[i16]) -> String {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn setup_has_model_audio_voice_persona_tool_and_transcripts() {
        let m = setup_message("gemini-3.8-live", "Charon", "PERSONA");
        let s = &m["setup"];
        assert_eq!(s["model"], "models/gemini-3.8-live");
        assert!(s.get("realtimeInputConfig").is_none(), "الافتراضي: البديل المقيس لم يُثبت فائدة وأضاف تأخيراً");
        assert_eq!(s["sessionResumption"], json!({}));
        let r = setup_message_resuming("m", "v", "p", Some("h9"));
        assert_eq!(r["setup"]["sessionResumption"]["handle"], "h9");
        // مؤكَّد من الخادم الحقيقي: الحقلان داخل generationConfig لا مباشرة تحت setup
        assert_eq!(s["generationConfig"]["responseModalities"][0], "AUDIO");
        assert_eq!(s["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"], "Charon");
        assert!(s.get("responseModalities").is_none());
        assert_eq!(s["systemInstruction"]["parts"][0]["text"], "PERSONA");
        assert_eq!(s["tools"][0]["functionDeclarations"][0]["name"], "delegate_task");
        assert!(s["inputAudioTranscription"].is_object() && s["outputAudioTranscription"].is_object());
    }

    #[test]
    fn setup_declares_screen_tool_and_image_frames_are_video_input() {
        let s = setup_message("m", "Charon", "p");
        let names: Vec<&str> = s["setup"]["tools"][0]["functionDeclarations"].as_array().unwrap().iter().filter_map(|d| d["name"].as_str()).collect();
        assert_eq!(names, ["delegate_task", CANCEL_TASK, TASK_STATUS, LOOK_AT_SCREEN]);
        let m = image_message(&crate::providers::ImagePart { mime: "image/jpeg".into(), data: "AAA".into() });
        assert_eq!((m["realtimeInput"]["video"]["mimeType"].as_str(), m["realtimeInput"]["video"]["data"].as_str()), (Some("image/jpeg"), Some("AAA")));
    }

    #[test]
    fn model_prefix_is_not_doubled() {
        assert_eq!(setup_message("models/x", "v", "p")["setup"]["model"], "models/x");
    }

    #[test]
    fn audio_is_pcm16_base64_at_16k() {
        let m = audio_message(&[0.0, 0.5, -1.0]);
        assert_eq!(m["realtimeInput"]["audio"]["mimeType"], "audio/pcm;rate=16000");
        assert_eq!(m["realtimeInput"]["audio"]["data"], b64_pcm(&[0, 16384, -32767]));
    }

    #[test]
    fn tool_response_shape() {
        let m = tool_response("c1", "delegate_task", json!({"status": "started"}));
        let r = &m["toolResponse"]["functionResponses"][0];
        assert_eq!((r["id"].as_str(), r["name"].as_str()), (Some("c1"), Some("delegate_task")));
        assert_eq!(r["response"]["result"]["status"], "started");
    }

    #[test]
    fn parses_setup_audio_transcripts_and_turn() {
        assert_eq!(parse_server(r#"{"setupComplete":{}}"#), vec![GeminiEvent::SetupComplete]);
        let msg = json!({"serverContent": {
            "modelTurn": {"parts": [{"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": b64_pcm(&[16384, -16384])}}]},
            "inputTranscription": {"text": "افتح المتصفح"},
            "outputTranscription": {"text": "تمام"},
            "turnComplete": true
        }});
        let events = parse_server(&msg.to_string());
        assert_eq!(events[0], GeminiEvent::Audio(vec![16384.0 / 32767.0, -16384.0 / 32767.0]));
        assert!(events.contains(&GeminiEvent::Heard("افتح المتصفح".into())));
        assert!(events.contains(&GeminiEvent::Said("تمام".into())));
        assert_eq!(events.last(), Some(&GeminiEvent::TurnComplete));
    }

    #[test]
    fn parses_interrupt_tool_call_goaway_and_error() {
        assert_eq!(parse_server(r#"{"serverContent":{"interrupted":true}}"#), vec![GeminiEvent::Interrupted]);
        let call = parse_server(r#"{"toolCall":{"functionCalls":[{"id":"c9","name":"delegate_task","args":{"goal":"اكتب تقرير"}}]}}"#);
        assert_eq!(call, vec![GeminiEvent::ToolCall { id: "c9".into(), name: "delegate_task".into(), args: json!({"goal": "اكتب تقرير"}) }]);
        assert_eq!(parse_server(r#"{"goAway":{"timeLeft":"10s"}}"#), vec![GeminiEvent::GoAway]);
        assert_eq!(parse_server(r#"{"sessionResumptionUpdate":{"newHandle":"h1","resumable":true}}"#), vec![GeminiEvent::Resume("h1".into())]);
        assert!(parse_server(r#"{"sessionResumptionUpdate":{"resumable":false}}"#).is_empty());
        assert_eq!(parse_server(r#"{"voiceActivity":{"type":"ACTIVITY_START"}}"#), vec![GeminiEvent::SpeechStarted]);
        assert_eq!(parse_server(r#"{"voiceActivity":{"type":"ACTIVITY_END"}}"#), vec![GeminiEvent::SpeechEnded]);
        assert!(matches!(parse_server(r#"{"error":{"message":"API key not valid"}}"#)[0], GeminiEvent::Error(_)));
        assert!(matches!(parse_server("not json")[0], GeminiEvent::Error(_)));
    }
}
