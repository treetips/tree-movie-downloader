//! かんたんダウンロードの操作決定と表示用の純粋な規則。

use crate::application::download::queue::QueueItem;
use crate::domain::download::ItemStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickAction {
    Start,
    Redownload,
    Cancel,
    Retry,
    Resume,
}

impl QuickAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "ダウンロード",
            Self::Redownload => "再ダウンロード",
            Self::Cancel => "キャンセル",
            Self::Retry => "再試行",
            Self::Resume => "開始",
        }
    }
}

pub fn action(job: Option<&QueueItem>, url: &str, has_completed_url: bool) -> QuickAction {
    let Some(job) = job else {
        return QuickAction::Start;
    };
    if job.status() == ItemStatus::Downloading {
        return QuickAction::Cancel;
    }
    if job.url().as_ref() == url.trim() {
        match job.status() {
            ItemStatus::Queued => QuickAction::Resume,
            ItemStatus::Failed | ItemStatus::Paused => QuickAction::Retry,
            ItemStatus::Completed | ItemStatus::Skipped => QuickAction::Redownload,
            _ => QuickAction::Start,
        }
    } else if has_completed_url {
        QuickAction::Redownload
    } else {
        QuickAction::Start
    }
}

pub fn redownload_id(items: &[QueueItem], url: &str) -> Option<u64> {
    items
        .iter()
        .find(|item| {
            item.url().as_ref() == url.trim()
                && matches!(item.status(), ItemStatus::Completed | ItemStatus::Skipped)
        })
        .map(|item| item.id())
}

pub fn status_label(job: &QueueItem) -> &'static str {
    match job.status() {
        ItemStatus::Queued => "開始待ち",
        ItemStatus::Downloading if job.progress() <= 0.0 && job.is_downloaded_unknown() => "取得中",
        ItemStatus::Downloading if job.progress() >= 100.0 => "変換中",
        ItemStatus::Downloading => "ダウンロード中",
        ItemStatus::Paused => "一時停止",
        ItemStatus::Completed => "完了",
        ItemStatus::Failed => "失敗",
        ItemStatus::Skipped => "保存済み",
    }
}

pub fn requires_authentication(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("認証")
        || error.contains("sign in")
        || error.contains("not a bot")
        || error.contains("cookies")
}
