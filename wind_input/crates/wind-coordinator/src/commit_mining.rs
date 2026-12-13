//! M1b IME 内离线配对/三元挖掘（slice 1，2026-12-13 蚂蚁「磨」）。
//!
//! 语义对齐 8.30 `brain.py mine_sequences` 约束集 v2：上屏流拼接后滑 ngram 窗（bigram/trigram），
//! 窗口跨度内相邻上屏 ts gap <=2s，同一 ngram 命中 >=3 次晋升候选词。
//! **晋升审阅门留在 8.30 侧（mined_review），本模块只挖只计数，不碰词库**——M1a 首日噪声
//! 证伪了自动晋升，不在 IME 里重犯。
//! 钩子点 = `Coordinator::push_commit_history_as`（单漏斗，learning_suspended 已在上游过滤，
//! 暂停学习时本模块同受保护）。
use std::collections::HashMap;

pub const GAP_SECS: u64 = 2;
pub const MIN_COUNT: u32 = 3;
pub const BUF_CAP: usize = 512;

/// 滚动上屏流：每字符带其 commit ts（gap 约束需逐位置时间）。
#[derive(Debug, Default)]
struct Stream {
    chars: Vec<(char, u64)>,
}

impl Stream {
    fn push_text(&mut self, text: &str, ts: u64) {
        self.chars.extend(text.chars().map(|c| (c, ts)));
        let over = self.chars.len().saturating_sub(BUF_CAP);
        if over > 0 {
            self.chars.drain(..over);
        }
    }
}

#[derive(Debug, Default)]
pub struct CommitMiner {
    stream: Stream,
    counters: HashMap<String, u32>,
    promoted: Vec<String>,
    last_ts: Option<u64>,
}

impl CommitMiner {
    pub fn new() -> Self {
        Self::default()
    }

    /// 喂一次上屏；返回本次新晋升词（counters 恰达 MIN_COUNT 的那一次）。
    pub fn on_commit(&mut self, text: &str, ts: u64) -> Vec<String> {
        let mut fresh: Vec<String> = Vec::new();
        if text.is_empty() {
            return fresh;
        }
        let base = self.stream.chars.len();
        self.stream.push_text(text, ts);
        self.last_ts = Some(ts);
        // 新增区域滑窗（含跨 commit 边界窗口）：窗口跨度 ts 差 <=GAP_SECS 才计数
        let n = self.stream.chars.len();
        for size in [2usize, 3usize] {
            let mut i = base.saturating_sub(size - 1);
            while i + size <= n {
                let span = &self.stream.chars[i..i + size];
                if span.iter().any(|c| !c.0.is_alphanumeric()) {
                    i += 1;
                    continue;
                }
                let dt = span
                    .last()
                    .map(|l| l.1)
                    .unwrap_or(0)
                    .saturating_sub(span[0].1);
                if dt <= GAP_SECS {
                    let w: String = span.iter().map(|c| c.0).collect();
                    let e = self.counters.entry(w.clone()).or_insert(0);
                    *e += 1;
                    if *e == MIN_COUNT {
                        fresh.push(w);
                    }
                }
                i += 1;
            }
        }
        self.promoted.extend(fresh.iter().cloned());
        fresh
    }

    /// 计数快照（审计/pending 落盘用）。
    #[allow(dead_code)]
    pub fn counters_snapshot(&self) -> &HashMap<String, u32> {
        &self.counters
    }

    /// 累计晋升清单（去重由调用方负责）。
    #[allow(dead_code)]
    pub fn promoted(&self) -> &[String] {
        &self.promoted
    }

    /// 调用方持久化晋升清单后取走清空。
    #[allow(dead_code)]
    pub fn take_promoted(&mut self) -> Vec<String> {
        std::mem::take(&mut self.promoted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 正例钉死：弘/信 交替上屏 ×3（gap 1s）→ bigram 弘信 恰第 3 次晋升（对齐 test_mining.py 弘信正例）
    #[test]
    fn mined_pair_positive() {
        let mut m = CommitMiner::new();
        let mut last = Vec::new();
        for (i, w) in ["弘", "信"].iter().enumerate().cycle().take(6) {
            last = m.on_commit(w, 100 + i as u64);
        }
        assert!(
            last.contains(&"弘信".to_string()),
            "第6次喂应晋升 弘信, got {:?}",
            last
        );
        assert_eq!(m.counters_snapshot().get("弘信"), Some(&3));
    }

    /// gap 断：两次上屏间隔 5s > GAP_SECS → 跨边界 bigram 不计数
    #[test]
    fn gap_breaks_stream() {
        let mut m = CommitMiner::new();
        m.on_commit("弘", 100);
        let f = m.on_commit("信", 105);
        assert!(f.is_empty());
        assert!(m.counters_snapshot().is_empty());
    }

    /// 阈值：只命中 2 次不晋升
    #[test]
    fn threshold_blocks() {
        let mut m = CommitMiner::new();
        m.on_commit("弘", 100);
        m.on_commit("信", 101);
        m.on_commit("弘", 102);
        let f = m.on_commit("信", 103);
        assert!(f.is_empty());
        assert_eq!(m.counters_snapshot().get("弘信"), Some(&2));
    }

    /// 标点守卫：含非 alphanumeric 的窗口不计数（对齐 mined_review 噪声纪律）
    #[test]
    fn punct_skipped() {
        let mut m = CommitMiner::new();
        for i in 0..6 {
            m.on_commit("弘", 100 + i as u64);
            m.on_commit("？", 101 + i as u64);
        }
        assert!(!m.counters_snapshot().keys().any(|k| k.contains('？')));
    }
}

// CI 复核注记(2026-12-13): 上游 macOS runner 的 clip twin_devices 测试为环境 flake
// (AddrNotAvailable 绑地址失败), 与本挖掘模块无关; 空提交不触发上游 CI, 故以注记提交复核。
