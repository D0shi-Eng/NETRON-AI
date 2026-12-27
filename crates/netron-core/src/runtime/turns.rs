//! سجل ما يجري الآن ويمكن إيقافه: طلبات الواجهة، دورات الوكيل، المهام، والروتينات.
//! الإيقاف يُسقط مستقبل العمل نفسه، فتموت معه عملياته الفرعية وعمّال سربه وبطاقات موافقته.
use std::future::Future;
use std::sync::Mutex;
use tokio::sync::oneshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// طلب من الواجهة أو تيليجرام بمعرّف يختاره صاحبه (يغلّف دورة).
    Request,
    /// دورة وكيل، بمعرّف محادثتها.
    Turn,
    Task,
    Routine,
}

struct Running {
    key: u64,
    kind: Kind,
    id: String,
    stop: oneshot::Sender<()>,
}

#[derive(Default)]
struct State {
    next: u64,
    running: Vec<Running>,
}

#[derive(Default)]
pub(super) struct Turns(Mutex<State>);

/// يزيل العمل من السجل عند انتهائه أو إسقاطه أو انهياره.
struct Slot<'a> {
    turns: &'a Turns,
    key: u64,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.turns.lock().running.retain(|r| r.key != self.key);
    }
}

impl Turns {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// يشغّل العمل حتى ينتهي أو يُوقف (None).
    pub async fn track<F: Future>(&self, kind: Kind, id: &str, work: F) -> Option<F::Output> {
        let (stop, stopped) = oneshot::channel();
        let _slot = {
            let mut state = self.lock();
            state.next += 1;
            let key = state.next;
            state.running.push(Running { key, kind, id: id.to_string(), stop });
            Slot { turns: self, key }
        };
        tokio::select! {
            biased;
            Ok(()) = stopped => None,
            out = work => Some(out),
        }
    }

    /// يوقف كل عمل بهذا النوع والمعرّف ويعيد عدده.
    pub fn cancel(&self, kind: Kind, id: &str) -> usize {
        self.stop_where(|r| r.kind == kind && r.id == id).len()
    }

    /// يوقف كل شيء. يُعدّ كل عمل مرة: المهمة والطلب يغلّفان دورة واحدة.
    pub fn cancel_all(&self) -> usize {
        let kinds = self.stop_where(|_| true);
        let count = |wanted: &[Kind]| kinds.iter().filter(|k| wanted.contains(k)).count();
        count(&[Kind::Turn]).max(count(&[Kind::Request, Kind::Task, Kind::Routine]))
    }

    fn stop_where(&self, matches: impl Fn(&Running) -> bool) -> Vec<Kind> {
        let stop: Vec<Running> = {
            let mut state = self.lock();
            let (stop, keep) = std::mem::take(&mut state.running).into_iter().partition(|r| matches(r));
            state.running = keep;
            stop
        };
        stop.into_iter().filter_map(|r| r.stop.send(()).is_ok().then_some(r.kind)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn work_is_stopped_by_id_and_everything_is_counted_once() {
        let turns = Arc::new(Turns::default());
        assert_eq!(turns.track(Kind::Request, "a", async { 7 }).await, Some(7));
        assert_eq!(turns.cancel(Kind::Request, "a"), 0, "finished work leaves the registry");
        let start = |kind, id: &'static str| {
            let turns = turns.clone();
            tokio::spawn(async move { turns.track(kind, id, turns.track(Kind::Turn, "ses", std::future::pending::<()>())).await })
        };
        let (a, b) = (start(Kind::Request, "a"), start(Kind::Task, "b"));
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert_eq!(turns.cancel(Kind::Task, "a"), 0, "ids belong to their kind");
        assert_eq!(turns.cancel(Kind::Request, "a"), 1);
        assert_eq!(a.await.unwrap(), None);
        assert_eq!(turns.cancel_all(), 1);
        assert_eq!(b.await.unwrap(), None);
        assert!(turns.lock().running.is_empty());
    }
}
