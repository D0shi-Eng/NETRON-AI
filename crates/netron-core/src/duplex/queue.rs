//! طابور التشغيل: جمل مُركّبة صوتياً بمعدل جهاز الخرج، تُسحب من استدعاء السماعة.
//! يحسب كم محرفاً نُطق فعلاً (لقص الرد عند المقاطعة).

use std::collections::VecDeque;

struct Item {
    chars: usize,
    samples: Vec<f32>,
    pos: usize,
}

#[derive(Default)]
pub struct PlaybackQueue {
    items: VecDeque<Item>,
    /// محارف الجمل التي اكتمل نطقها.
    finished_chars: usize,
}

impl PlaybackQueue {
    /// يضيف جملة (نصها لحساب التقدم + عيناتها بمعدل الجهاز).
    pub fn push(&mut self, text: &str, samples: Vec<f32>) {
        if samples.is_empty() {
            return;
        }
        self.items.push_back(Item { chars: text.chars().count(), samples, pos: 0 });
    }

    /// يملأ `out` بالعينات التالية (صمت إن فرغ الطابور). يعيد عدد العينات الحقيقية.
    pub fn pull(&mut self, out: &mut [f32]) -> usize {
        let mut written = 0;
        while written < out.len() {
            let Some(item) = self.items.front_mut() else { break };
            let n = (item.samples.len() - item.pos).min(out.len() - written);
            out[written..written + n].copy_from_slice(&item.samples[item.pos..item.pos + n]);
            item.pos += n;
            written += n;
            if item.pos == item.samples.len() {
                // +1 = الفاصل بين الجمل في نص الرد الأصلي
                self.finished_chars += item.chars + 1;
                self.items.pop_front();
            }
        }
        out[written..].fill(0.0);
        written
    }

    /// المحارف المنطوقة: الجمل المكتملة + نسبة الجملة الجارية.
    pub fn spoken_chars(&self) -> usize {
        let partial = self.items.front().map_or(0, |i| i.chars * i.pos / i.samples.len());
        self.finished_chars + partial
    }

    pub fn is_idle(&self) -> bool {
        self.items.is_empty()
    }

    /// مقاطعة: يُفرغ كل شيء ويصفّر العداد لرد جديد.
    pub fn clear(&mut self) {
        self.items.clear();
        self.finished_chars = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulls_in_order_then_silence() {
        let mut q = PlaybackQueue::default();
        q.push("ab", vec![1.0, 2.0]);
        q.push("c", vec![3.0]);
        let mut out = [9.0; 5];
        assert_eq!(q.pull(&mut out), 3);
        assert_eq!(out, [1.0, 2.0, 3.0, 0.0, 0.0]);
        assert!(q.is_idle());
    }

    #[test]
    fn spoken_chars_tracks_progress() {
        let mut q = PlaybackQueue::default();
        q.push("Hello sir.", vec![0.5; 100]);
        q.push("Ready.", vec![0.5; 100]);
        assert_eq!(q.spoken_chars(), 0);
        let mut out = [0.0; 50];
        q.pull(&mut out);
        assert_eq!(q.spoken_chars(), 5);
        let mut out = [0.0; 100];
        q.pull(&mut out);
        // "Hello sir." كاملة (10) + مسافة الفصل (1) + نصف "Ready." (3)
        assert_eq!(q.spoken_chars(), 14);
    }

    #[test]
    fn clear_drops_everything_and_resets() {
        let mut q = PlaybackQueue::default();
        q.push("abc", vec![1.0; 10]);
        let mut out = [0.0; 4];
        q.pull(&mut out);
        q.clear();
        assert!(q.is_idle());
        assert_eq!(q.spoken_chars(), 0);
        assert_eq!(q.pull(&mut out), 0);
    }

    #[test]
    fn empty_queue_is_idle() {
        assert!(PlaybackQueue::default().is_idle());
    }
}
