/**
 * أداة swarm: تنسيق العمّال من الوكيل الجذر، والتواصل من العامل.
 * الأفعال: spawn، await_members، status/list، summary، message، broadcast، share/share_append/read_shared، stop.
 * الاستدعاء القديم `{"task": ...}` بلا فعل يبقى كما كان: عامل واحد وانتظار تقريره.
 */
use super::{allow, ToolHost};
use crate::permissions::Risk;
use crate::swarm::report::{check_tldr, clip, derive_label, MAX_LABEL_CHARS};
use crate::swarm::{format_reports, format_views, Seat, SpawnOrder};
use serde_json::Value;
use std::time::Duration;

const DEFAULT_WAIT_SECS: u64 = 300;
const MAX_WAIT_SECS: u64 = 1_800;
const MAX_LANE_ITEMS: usize = 20;

/// أسماء بديلة شائعة تكتبها النماذج للفعل نفسه.
fn normalize(action: &str) -> &str {
    match action {
        "await" | "wait" | "join" | "collect" => "await_members",
        "list" | "members" | "roster" | "agents" => "status",
        "dm" | "send" | "msg" | "direct_message" => "message",
        "announce" => "broadcast",
        "read" | "read_context" | "get_shared" => "read_shared",
        "append" => "share_append",
        "kill" | "terminate" | "cancel" => "stop",
        "start" | "create" => "spawn",
        other => other,
    }
}

pub(super) async fn swarm(host: &ToolHost, args: &Value) -> Result<String, String> {
    let seat = host.swarm.as_ref().ok_or("Swarm is turned off in Settings → Agents.")?;
    let action = match args["action"].as_str().map(str::trim).filter(|a| !a.is_empty()) {
        Some(action) => normalize(action),
        // الشكل القديم: مهمة واحدة وانتظار نتيجتها
        None if args["task"].as_str().is_some_and(|t| !t.trim().is_empty()) => "run",
        None => return Err(usage()),
    };
    let board = &seat.board;
    match action {
        "spawn" => {
            let id = spawn(host, seat, args).await?;
            Ok(format!("Spawned {id}. It runs in parallel; spawn more workers or keep working, then call swarm action \"await_members\" to collect reports."))
        }
        "run" => {
            let id = spawn(host, seat, args).await?;
            let views = board.await_members(std::slice::from_ref(&id), Duration::from_secs(MAX_WAIT_SECS)).await?;
            Ok(format_reports(&views))
        }
        "await_members" => {
            only_root(seat, "await workers")?;
            let ids = ids_of(&args["ids"]);
            let secs = args["timeout_secs"].as_u64().unwrap_or(DEFAULT_WAIT_SECS).clamp(1, MAX_WAIT_SECS);
            let views = board.await_members(&ids, Duration::from_secs(secs)).await?;
            Ok(format_reports(&views))
        }
        "status" => Ok(format_views(&board.views())),
        "summary" => board.summary(required(args, "id")?),
        "message" => {
            let text = required(args, "text")?;
            let to = match args["to"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
                Some(to) => to,
                None if !seat.is_root() => crate::swarm::ROOT,
                None => return Err("to is required (a worker id such as w1).".into()),
            };
            if to == seat.me {
                return Err("You cannot message yourself.".into());
            }
            let body = with_tldr(text, args)?;
            board.send(&seat.me, to, &body)?;
            Ok(format!("Delivered to {to}; it will see the message at its next step."))
        }
        "broadcast" => {
            only_root(seat, "broadcast")?;
            let body = with_tldr(required(args, "text")?, args)?;
            Ok(format!("Broadcast to {} running workers.", board.broadcast(&seat.me, &body)))
        }
        "share" | "share_append" => {
            let key = required(args, "key")?;
            let value = required(args, "value")?;
            board.share(&clip(key, 80), value, action == "share_append");
            Ok(format!("Shared under \"{key}\"."))
        }
        "read_shared" => Ok(board.read_shared(args["key"].as_str().map(str::trim).filter(|k| !k.is_empty()))),
        "stop" => {
            only_root(seat, "stop workers")?;
            let ids = ids_of(&args["ids"]);
            let ids = if ids.is_empty() { vec![required(args, "id")?.to_string()] } else { ids };
            let results: Vec<String> = ids.iter().map(|id| board.stop(id).unwrap_or_else(|e| e)).collect();
            Ok(results.join("\n"))
        }
        _ => Err(usage()),
    }
}

/// يحجز عاملاً ويشغّله في الخلفية. يعيد معرّفه.
async fn spawn(host: &ToolHost, seat: &Seat, args: &Value) -> Result<String, String> {
    if !seat.is_root() || !host.allow_swarm {
        return Err("Nested swarm is disabled: only the root agent spawns workers. Report back to the root instead (swarm action \"message\").".into());
    }
    let spawner = host.spawner.as_ref().ok_or("Swarm is disabled.")?;
    let lane: Vec<String> = args["todos"]
        .as_array()
        .map(|items| items.iter().filter_map(|i| i.as_str().or_else(|| i["title"].as_str())).map(|t| clip(t, 200)).filter(|t| !t.is_empty()).take(MAX_LANE_ITEMS).collect())
        .unwrap_or_default();
    let mut task = args["task"].as_str().or_else(|| args["prompt"].as_str()).unwrap_or("").trim().to_string();
    if task.is_empty() && lane.is_empty() {
        return Err("task (or todos) is required.".into());
    }
    if task.is_empty() {
        task = lane.join("; ");
    }
    let label = args["label"].as_str().map(str::trim).filter(|l| !l.is_empty()).map(|l| clip(l, MAX_LABEL_CHARS)).unwrap_or_else(|| derive_label(&task));
    allow(host, "swarm", Risk::Dangerous, &format!("{label}: {task}")).await?;
    let board = seat.board.clone();
    let id = board.admit(&label, &task, lane.clone())?;
    let work = spawner(SpawnOrder { id: id.clone(), label, task, lane, board: board.clone() });
    let finisher = board.clone();
    let worker = id.clone();
    let handle = tokio::spawn(async move {
        // انهيار العامل (panic) يُسجَّل فشلاً؛ كان يبقى «يعمل» إلى الأبد فينتظره الجذر حتى المهلة
        use futures_util::FutureExt;
        match std::panic::AssertUnwindSafe(work).catch_unwind().await {
            Ok(outcome) => finisher.finish(&worker, &outcome.report, outcome.failed),
            Err(panic) => {
                let reason = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_else(|| "unknown panic".into());
                finisher.finish(&worker, &format!("Worker crashed: {reason}"), true);
            }
        }
    });
    board.attach(&id, handle.abort_handle());
    Ok(id)
}

fn only_root(seat: &Seat, what: &str) -> Result<(), String> {
    if seat.is_root() { Ok(()) } else { Err(format!("Only the root agent can {what}.")) }
}

fn required<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key].as_str().map(str::trim).filter(|v| !v.is_empty()).ok_or_else(|| format!("{key} is required."))
}

fn ids_of(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().filter_map(|i| i.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        Value::String(s) => s.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect(),
        _ => Vec::new(),
    }
}

fn with_tldr(text: &str, args: &Value) -> Result<String, String> {
    Ok(match check_tldr(text, args["tldr"].as_str())? {
        Some(tldr) => format!("[tldr: {tldr}]\n{text}"),
        None => text.to_string(),
    })
}

fn usage() -> String {
    "Use action: spawn (task, label?, todos?), await_members (ids?, timeout_secs?), status, summary (id), message (to, text, tldr?), broadcast (text), share/share_append (key, value), read_shared (key?), stop (id or ids).".into()
}
