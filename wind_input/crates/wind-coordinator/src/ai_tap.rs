//! ai_bridge slice-1(2026-12-13 蚂蚁「磨」): 文件 tap——commit 事件追加 JSONL,
//! AI 侧(小满脑子/审计)被动拉取消费; 被动拉非活流, 活管道层留 slice-2。
//! 隐私: 钩子在 push_commit_history_as 的 learning_suspended 门下游(继承);
//! 密码框抑制实勘后补; v1 fail-open 永不阻塞提交路径。
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// 卫生帽: 行数超帽截断重写保留后 KEEP_LINES 行(core 侧单写者轮转)。
const CAP_LINES: usize = 5000;
const KEEP_LINES: usize = 2500;

#[derive(Debug)]
pub struct CommitTap {
    path: PathBuf,
    lines: usize,
}

impl CommitTap {
    pub fn new(path: PathBuf) -> Self {
        Self { path, lines: 0 }
    }

    /// 追加一条 commit 事件; fail-open: IO 错误全吞, 永不阻塞提交路径。
    pub fn append(&mut self, text: &str, ts: u64) {
        let line = serde_json::json!({ "ts": ts, "text": text }).to_string();
        if self.lines >= CAP_LINES && self.rotate().is_err() {
            return;
        }
        let res = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|mut f| writeln!(f, "{}", line));
        if res.is_err() {
            return;
        }
        self.lines += 1;
    }

    /// 截断重写保留后 KEEP_LINES 行(仅超帽时调用, 低频)。
    fn rotate(&mut self) -> std::io::Result<()> {
        let content = std::fs::read_to_string(&self.path)?;
        let mut keep: Vec<&str> = content.lines().rev().take(KEEP_LINES).collect();
        keep.reverse();
        std::fs::write(&self.path, keep.join("\n") + "\n")?;
        self.lines = KEEP_LINES;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_appends_and_rotates() {
        let dir = std::env::temp_dir().join(format!("xm_tap_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tap = CommitTap::new(dir.join("tap.jsonl"));
        for i in 0..(CAP_LINES + 10) {
            tap.append(&format!("word{}", i), 1000 + i as u64);
        }
        let content = std::fs::read_to_string(tap.path()).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert!(
            lines.len() <= CAP_LINES,
            "轮转后行数应低于帽, got {}",
            lines.len()
        );
        assert!(
            lines
                .last()
                .unwrap()
                .contains(&format!("word{}", CAP_LINES + 9))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tap_escapes_quotes() {
        let dir = std::env::temp_dir().join(format!("xm_tap_esc_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tap = CommitTap::new(dir.join("tap.jsonl"));
        tap.append("he said \"hello\"", 1);
        let line = std::fs::read_to_string(tap.path()).unwrap();
        assert!(
            line.contains("\\\"hello\\\""),
            "quotes should be escaped, got {}",
            line
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

// 注记(2026-12-13): wind-store external_edit 测试 CI runner 偶发 flake(本地 24/24 过), 重验用。
