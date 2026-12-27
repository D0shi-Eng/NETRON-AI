#[test]
fn reconnects_are_bounded_in_a_time_window_even_after_successful_setup() {
    let t0 = std::time::Instant::now();
    let mut budget = super::ReconnectBudget::default();
    for i in 0..super::MAX_RECONNECTS {
        assert!(budget.allow(t0 + Duration::from_secs(u64::from(i))), "reconnect {i}");
    }
    assert!(!budget.allow(t0 + Duration::from_secs(10)), "server that accepts setup then drops must not loop forever");
    // بعد مرور النافذة يُسمح من جديد (انقطاعات متباعدة في جلسة طويلة)
    assert!(budget.allow(t0 + super::RECONNECT_WINDOW + Duration::from_secs(10)));
}

#[test]
fn a_stalled_model_is_only_avoided_for_a_while() {
    let t0 = std::time::Instant::now();
    assert!(super::still_stalled(t0, t0 + Duration::from_secs(60)));
    assert!(!super::still_stalled(t0, t0 + super::STALL_MEMORY + Duration::from_secs(1)));
}
use super::*;
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};
use async_tungstenite::tungstenite::Message;

struct Worker;
#[async_trait]
impl super::super::bus::TaskWorker for Worker {
    async fn run(&self, goal: String, _p: mpsc::UnboundedSender<String>) -> Result<String, String> {
        Ok(format!("done: {goal}"))
    }
}

/// خادم Gemini وهمي يتبع سيناريو، ويعيد ما استقبله من العميل.
async fn fake_gemini(script: Vec<Value>, received: mpsc::UnboundedSender<Value>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let ws = async_tungstenite::tokio::accept_async(tcp).await.unwrap();
        let (mut tx, mut rx) = ws.split();
        // الإعداد أولاً
        if let Some(Ok(Message::Text(t))) = rx.next().await {
            let _ = received.send(serde_json::from_str(t.as_str()).unwrap());
        }
        for step in script {
            if step == json!("wait_client") {
                // سياق العقل الصامت (clientContent) يُرسل عند الاتصال؛ ليس «رد العميل» المنتظر
                while let Some(Ok(Message::Text(t))) = rx.next().await {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    if v.get("clientContent").is_some() { continue; }
                    let _ = received.send(v);
                    break;
                }
                continue;
            }
            tx.send(Message::Text(step.to_string().into())).await.unwrap();
        }
        // نستمر في استقبال ما يرسله العميل
        while let Some(Ok(Message::Text(t))) = rx.next().await {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v.get("clientContent").is_none() { let _ = received.send(v); }
        }
    });
    format!("ws://{addr}/?key=test")
}

/// انقطاع مفاجئ بعد الاتصال (مثل os error 10054) يُعاد وصله بمقبض الاستئناف ويستمر الحوار.
#[tokio::test]
async fn dropped_connection_reconnects_with_resume_handle() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (setups_tx, mut setups) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        // الاتصال الأول: إعداد + مقبض ثم قطع بلا إغلاق نظيف
        let (tcp, _) = listener.accept().await.unwrap();
        let ws = async_tungstenite::tokio::accept_async(tcp).await.unwrap();
        let (mut tx, mut rx) = ws.split();
        if let Some(Ok(Message::Text(t))) = rx.next().await { let _ = setups_tx.send(serde_json::from_str(t.as_str()).unwrap()); }
        tx.send(Message::Text(json!({"setupComplete": {}}).to_string().into())).await.unwrap();
        tx.send(Message::Text(json!({"sessionResumptionUpdate": {"newHandle": "h1", "resumable": true}}).to_string().into())).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        drop((tx, rx));
        // الاتصال الثاني: يجب أن يحمل المقبض
        let (tcp, _) = listener.accept().await.unwrap();
        let ws = async_tungstenite::tokio::accept_async(tcp).await.unwrap();
        let (mut tx, mut rx) = ws.split();
        if let Some(Ok(Message::Text(t))) = rx.next().await { let _ = setups_tx.send(serde_json::from_str(t.as_str()).unwrap()); }
        tx.send(Message::Text(json!({"setupComplete": {}}).to_string().into())).await.unwrap();
        while let Some(Ok(_)) = rx.next().await {}
    });
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Worker));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(format!("ws://{addr}/?key=test")), mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    assert_eq!(next(&mut out).await, GeminiOut::Ready);
    assert_eq!(next(&mut out).await, GeminiOut::Ready, "يعيد الاتصال تلقائياً");
    assert_eq!(setups.recv().await.unwrap()["setup"]["sessionResumption"], json!({}));
    assert_eq!(setups.recv().await.unwrap()["setup"]["sessionResumption"]["handle"], "h1");
}

#[tokio::test]
async fn stalled_audio_is_reported_as_stream_end() {
    let (got_tx, mut got) = mpsc::unbounded_channel();
    let url = fake_gemini(vec![json!({"setupComplete": {}})], got_tx).await;
    let (mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Worker));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    assert_eq!(next(&mut out).await, GeminiOut::Ready);
    let _setup = got.recv().await.unwrap();
    mic_tx.send(vec![0.1; 1600]).unwrap();
    assert_eq!(got.recv().await.unwrap()["realtimeInput"]["audio"]["mimeType"], "audio/pcm;rate=16000");
    let end = tokio::time::timeout(Duration::from_secs(3), got.recv()).await.unwrap().unwrap();
    assert_eq!(end["realtimeInput"]["audioStreamEnd"], true);
    drop(mic_tx);
}

/// الخادم يعلن بدء الكلام ثم يجمد: يُعاد الاتصال ويُرسل الكلام غير المُجاب على الاتصال الجديد.
#[tokio::test]
async fn stalled_server_reconnects_and_replays_unanswered_speech() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (seen_tx, mut seen) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let ws = async_tungstenite::tokio::accept_async(tcp).await.unwrap();
        let (mut tx, mut rx) = ws.split();
        let _setup = rx.next().await;
        tx.send(Message::Text(json!({"setupComplete": {}}).to_string().into())).await.unwrap();
        tx.send(Message::Text(json!({"sessionResumptionUpdate": {"newHandle": "h1", "resumable": true}}).to_string().into())).await.unwrap();
        tx.send(Message::Text(json!({"voiceActivity": {"type": "ACTIVITY_START"}}).to_string().into())).await.unwrap();
        // جمود: نستقبل ولا نرسل شيئاً
        let hold = tokio::spawn(async move { while let Some(Ok(_)) = rx.next().await {} });
        let (tcp, _) = listener.accept().await.unwrap();
        hold.abort();
        drop(tx);
        let ws = async_tungstenite::tokio::accept_async(tcp).await.unwrap();
        let (mut tx, mut rx) = ws.split();
        if let Some(Ok(Message::Text(t))) = rx.next().await { let _ = seen_tx.send(serde_json::from_str(t.as_str()).unwrap()); }
        tx.send(Message::Text(json!({"setupComplete": {}}).to_string().into())).await.unwrap();
        while let Some(Ok(Message::Text(t))) = rx.next().await { let _ = seen_tx.send(serde_json::from_str(t.as_str()).unwrap()); }
    });
    let (mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Worker));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    // اسم نموذج خاص بهذا الاختبار: سجل الجمود عام لكل التشغيل
    let mut config = cfg(format!("ws://{addr}/?key=test"));
    config.model = "stall-test-model".into();
    tokio::spawn(run(config, mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    assert_eq!(next(&mut out).await, GeminiOut::Ready);
    // كلام المستخدم (يُرسل ثم يجمد الخادم)
    tokio::time::sleep(Duration::from_millis(100)).await;
    for _ in 0..3 { mic_tx.send(vec![0.25; 1600]).unwrap(); }
    let note = tokio::time::timeout(Duration::from_secs(8), out.recv()).await.expect("no reconnect").unwrap();
    assert!(matches!(&note, GeminiOut::Error(m) if m.contains(LIVE_FALLBACK)), "يُبلَّغ المستخدم بالتحويل: {note:?}");
    assert_eq!(next(&mut out).await, GeminiOut::Ready);
    let setup = seen.recv().await.unwrap();
    assert_eq!(setup["setup"]["sessionResumption"], json!({}), "الجمود يبدأ جلسة نظيفة لا تستأنف الدور العالق");
    assert_eq!(setup["setup"]["model"], format!("models/{LIVE_FALLBACK}"), "ويتحول للنموذج البديل");
    let first = seen.recv().await.unwrap();
    assert_eq!(first["realtimeInput"]["audio"]["mimeType"], "audio/pcm;rate=16000", "الكلام غير المُجاب يُعاد إرساله");
    drop(mic_tx);
}

#[test]
fn stall_waits_for_the_user_to_stop_talking() {
    let s = Duration::from_secs;
    assert!(!stalled(false, s(30), s(30)), "لا جمود بلا كلام معلن");
    assert!(!stalled(true, s(5), Duration::from_millis(500)), "المستخدم ما زال يتكلم");
    assert!(stalled(true, s(5), s(3)));
    assert!(!stalled(true, s(3), s(3)));
    assert!(stalled(true, s(16), s(0)), "ضجيج متصل: الحد الأقصى المطلق");
}

fn cfg(url: String) -> GeminiConfig {
    GeminiConfig { url, model: "gemini-3.8-live".into(), voice: "Charon".into(), persona: "P".into(), opening: None, languages: vec!["ar".into(), "en".into()], screen: Default::default() }
}

async fn next(rx: &mut mpsc::UnboundedReceiver<GeminiOut>) -> GeminiOut {
    tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.expect("timeout").expect("closed")
}

#[tokio::test]
async fn full_conversation_flow() {
    let pcm = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [0u8, 64, 0, 192]);
    let (got_tx, mut got) = mpsc::unbounded_channel();
    let url = fake_gemini(
        vec![
            json!({"setupComplete": {}}),
            json!("wait_client"),
            json!({"serverContent": {"inputTranscription": {"text": "اكتب تقرير"}, "modelTurn": {"parts": [{"inlineData": {"data": pcm}}]}}}),
            json!({"toolCall": {"functionCalls": [{"id": "c1", "name": "delegate_task", "args": {"goal": "اكتب تقرير"}}]}}),
            json!("wait_client"),
            json!({"serverContent": {"interrupted": true}}),
        ],
        got_tx,
    )
    .await;
    let (mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Worker));
    let (vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx));

    assert_eq!(next(&mut out).await, GeminiOut::Ready);
    let setup = got.recv().await.unwrap();
    assert_eq!(setup["setup"]["model"], "models/gemini-3.8-live");
    mic_tx.send(vec![0.1; 1600]).unwrap();
    let audio = got.recv().await.unwrap();
    assert_eq!(audio["realtimeInput"]["audio"]["mimeType"], "audio/pcm;rate=16000");

    assert_eq!(next(&mut out).await, GeminiOut::Audio(vec![16384.0 / 32767.0, -16384.0 / 32767.0]));
    assert_eq!(next(&mut out).await, GeminiOut::Heard("اكتب تقرير".into()));
    assert!(matches!(next(&mut out).await, GeminiOut::Delegated { goal, .. } if goal == "اكتب تقرير"));
    let tool = got.recv().await.unwrap();
    assert_eq!(tool["toolResponse"]["functionResponses"][0]["id"], "c1");
    // النتيجة الحقيقية تصل للواجهة من NETRON (قد تسبق إشارة المقاطعة)
    let mut outcome = false;
    loop {
        match next(&mut out).await {
            GeminiOut::Hush => break,
            GeminiOut::Outcome { id: 1, ok: true, text } => { assert_eq!(text, "done: اكتب تقرير"); outcome = true; }
            other => panic!("unexpected {other:?}"),
        }
    }
    if !outcome {
        assert!(matches!(next(&mut out).await, GeminiOut::Outcome { id: 1, ok: true, .. }));
    }

    // نتيجة المهمة تُرسل لـ Gemini نصاً لينطقها
    let mut announced = None;
    for _ in 0..5 {
        let Ok(Some(msg)) = tokio::time::timeout(Duration::from_secs(2), got.recv()).await else { break };
        if let Some(t) = msg["realtimeInput"]["text"].as_str() {
            announced = Some(t.to_string());
            break;
        }
    }
    assert!(announced.expect("no announcement").contains("done: اكتب تقرير"));

    // صورة رفعها المستخدم: إطار رؤية (video) ثم تعليمتها النصية، بالترتيب
    let image = crate::providers::ImagePart { mime: "image/jpeg".into(), data: "/9j/AA==".into() };
    vision_tx.send(VisionInput { image: Some(image), note: Some("[System] shared".into()) }).unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(2), got.recv()).await.unwrap().unwrap();
    assert_eq!(frame["realtimeInput"]["video"]["data"], "/9j/AA==");
    let note = tokio::time::timeout(Duration::from_secs(2), got.recv()).await.unwrap().unwrap();
    assert_eq!(note["realtimeInput"]["text"], "[System] shared");
}

struct Slow;
#[async_trait]
impl super::super::bus::TaskWorker for Slow {
    async fn run(&self, _goal: String, p: mpsc::UnboundedSender<String>) -> Result<String, String> {
        let _ = p.send("using browse".into());
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok("should never be announced".into())
    }
}

/// يعيد نتيجة استدعاء الأداة `id` من رسائل العميل.
async fn tool_result(got: &mut mpsc::UnboundedReceiver<serde_json::Value>, id: &str) -> serde_json::Value {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(3), got.recv()).await.expect("timeout").expect("closed");
        let r = &msg["toolResponse"]["functionResponses"][0];
        if r["id"] == id {
            return r["response"]["result"].clone();
        }
    }
}

/// «توقف» بالصوت يوقف المهمة فعلاً (كان Gemini يقول «توقفت» بلا أداة إلغاء)، والحالة تُظهر الخطوة.
#[tokio::test]
async fn voice_can_check_and_really_cancel_a_running_task() {
    let (got_tx, mut got) = mpsc::unbounded_channel();
    let url = fake_gemini(
        vec![
            json!({"setupComplete": {}}),
            json!({"toolCall": {"functionCalls": [{"id": "d", "name": "delegate_task", "args": {"goal": "ابحث"}}]}}),
            json!("wait_client"),
            json!({"toolCall": {"functionCalls": [{"id": "s", "name": "task_status", "args": {}}]}}),
            json!("wait_client"),
            json!({"toolCall": {"functionCalls": [{"id": "c", "name": "cancel_task", "args": {}}]}}),
            json!("wait_client"),
            json!({"toolCall": {"functionCalls": [{"id": "c2", "name": "cancel_task", "args": {}}]}}),
            json!("wait_client"),
        ],
        got_tx,
    )
    .await;
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, _out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Slow));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    assert_eq!(tool_result(&mut got, "d").await["status"], "started");
    let status = tool_result(&mut got, "s").await;
    assert_eq!(status["running"][0]["goal"], "ابحث", "{status}");
    let cancel = tool_result(&mut got, "c").await;
    assert_eq!(cancel["status"], "ok", "{cancel}");
    assert_eq!(cancel["cancelled"][0], 1);
    // لا شيء يجري الآن: الإلغاء الثاني لا يدّعي نجاحاً
    assert_eq!(tool_result(&mut got, "c2").await["status"], "error");
}

/// نص أول رسالة نصية من العميل تحتوي `needle`.
async fn client_text(got: &mut mpsc::UnboundedReceiver<serde_json::Value>, needle: &str) -> String {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(3), got.recv()).await.expect("timeout").expect("closed");
        if let Some(t) = msg["realtimeInput"]["text"].as_str().filter(|t| t.contains(needle)) {
            return t.to_string();
        }
    }
}

/// المشاركة مطفأة: النموذج السحابي يطلب رؤية الشاشة فلا يُلتقط شيء ولا يُرسل إطار.
#[tokio::test]
async fn the_screen_is_not_captured_while_sharing_is_off() {
    let (got_tx, mut got) = mpsc::unbounded_channel();
    let url = fake_gemini(vec![json!({"setupComplete": {}}), json!({"toolCall": {"functionCalls": [{"id": "look", "name": "look_at_screen", "args": {}}]}})], got_tx).await;
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, _out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Slow));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(3), got.recv()).await.unwrap().unwrap();
        assert!(msg["realtimeInput"].get("video").is_none(), "no frame may leave the PC");
        let r = &msg["toolResponse"]["functionResponses"][0];
        if r["id"] == "look" {
            assert_eq!(r["response"]["result"]["status"], "off");
            assert!(r["response"]["result"]["message"].as_str().unwrap().contains("turn on screen sharing"));
            break;
        }
    }
}

struct NoBrainWorker;
#[async_trait]
impl super::super::bus::TaskWorker for NoBrainWorker {
    async fn run(&self, _g: String, _p: mpsc::UnboundedSender<String>) -> Result<String, String> {
        Err("never runs".into())
    }
    async fn brain(&self) -> Result<String, String> {
        Err("No task brain is configured.".into())
    }
}

/// Gemini قد ينطق «[System] Task #4 resulted in success» لمهمة لم تُشغَّل.
/// الآن يُكشف الاختلاق عند نهاية الدور ويُرسل له تصحيح بالحالة الحقيقية (لا مهام).
#[tokio::test]
async fn a_fabricated_system_note_is_corrected_with_the_real_state() {
    let (got_tx, mut got) = mpsc::unbounded_channel();
    let url = fake_gemini(
        vec![
            json!({"setupComplete": {}}),
            json!({"serverContent": {"outputTranscription": {"text": "[System] Task #4 resulted in success. The draft was created."}}}),
            json!({"serverContent": {"turnComplete": true}}),
            json!("wait_client"),
        ],
        got_tx,
    )
    .await;
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Slow));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    let fix = client_text(&mut got, "[NETRON] Correction").await;
    assert!(fix.contains("\"running\":[]") && fix.contains("\"finished\":[]"), "{fix}");
    let mut flagged = false;
    while let Ok(Some(o)) = tokio::time::timeout(Duration::from_millis(500), out.recv()).await {
        if o == GeminiOut::Fabricated { flagged = true; break; }
    }
    assert!(flagged, "the UI is told the statement was fabricated");
}

/// كلام المستخدم الحرفي يرافق الهدف، والطلب المكرر لا يكدّس مهمة ثانية، والعقل الفعلي يُعاد.
#[tokio::test]
async fn delegation_carries_user_words_and_does_not_duplicate() {
    let (got_tx, mut got) = mpsc::unbounded_channel();
    let url = fake_gemini(
        vec![
            json!({"setupComplete": {}}),
            json!({"serverContent": {"inputTranscription": {"text": "افتح الإيميل وأرسل له السلام عليكم"}}}),
            json!({"toolCall": {"functionCalls": [{"id": "d1", "name": "delegate_task", "args": {"goal": "Draft an email and ask me to approve"}}]}}),
            json!("wait_client"),
            json!({"toolCall": {"functionCalls": [{"id": "d2", "name": "delegate_task", "args": {"goal": "Draft an email and ask me to approve

The user's latest words for THIS request (speech-to-text, may contain misheard fragments in other languages; ignore those): «افتح الإيميل وأرسل له السلام عليكم»
These words are the user's current request. Earlier requests are separate tasks: do not continue or mix them in. If the goal above contradicts or weakens these words (for example the user said send and the goal says draft or ask approval, or the goal names a different task), follow these words."}}]}}),
            json!("wait_client"),
        ],
        got_tx,
    )
    .await;
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Slow));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    let first = tool_result(&mut got, "d1").await;
    assert_eq!(first["status"], "started", "{first}");
    assert_eq!(first["taskBrain"], "task worker");
    let goal = loop {
        if let GeminiOut::Delegated { goal, .. } = tokio::time::timeout(Duration::from_secs(3), out.recv()).await.unwrap().unwrap() {
            break goal;
        }
    };
    assert!(goal.contains("وأرسل له السلام عليكم"), "{goal}");
    assert_eq!(tool_result(&mut got, "d2").await["status"], "already_running");
}

/// بلا عقل جاهز لا تبدأ مهمة ولا يُعلن «بدأت»: السبب يُعاد حرفياً.
#[tokio::test]
async fn no_brain_means_nothing_starts() {
    let (got_tx, mut got) = mpsc::unbounded_channel();
    let url = fake_gemini(
        vec![
            json!({"setupComplete": {}}),
            json!({"toolCall": {"functionCalls": [{"id": "d", "name": "delegate_task", "args": {"goal": "افتح يوتيوب"}}]}}),
            json!("wait_client"),
            json!({"toolCall": {"functionCalls": [{"id": "s", "name": "task_status", "args": {}}]}}),
            json!("wait_client"),
        ],
        got_tx,
    )
    .await;
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, _out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(NoBrainWorker));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx));
    let r = tool_result(&mut got, "d").await;
    assert_eq!(r["status"], "error");
    assert!(r["message"].as_str().unwrap().contains("No task brain"));
    let status = tool_result(&mut got, "s").await;
    assert_eq!(status["taskBrainNow"]["ready"], false);
    assert_eq!(status["running"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn setup_error_is_returned() {
    let (got_tx, _got) = mpsc::unbounded_channel();
    let url = fake_gemini(vec![json!({"error": {"message": "API key not valid"}})], got_tx).await;
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, _out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Worker));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    let result = run(cfg(url), mic_rx, Arc::new(bus), events, out_tx, vision_rx).await;
    assert!(result.unwrap_err().contains("API key not valid"));
}

#[tokio::test]
async fn unreachable_server_is_an_error() {
    let (_mic_tx, mic_rx) = mpsc::unbounded_channel();
    let (out_tx, _out) = mpsc::unbounded_channel();
    let (bus, events) = TaskBus::new(Arc::new(Worker));
    let (_vision_tx, vision_rx) = mpsc::unbounded_channel();
    assert!(run(cfg("ws://127.0.0.1:1/?key=x".into()), mic_rx, Arc::new(bus), events, out_tx, vision_rx).await.is_err());
}
