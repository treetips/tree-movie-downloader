//! かんたんダウンロードの操作決定と表示用の純粋な規則。

use crate::application::download::queue::QueueItem;
use crate::application::i18n::t;
use crate::domain::download::ItemStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickAction {
    Start,
    Redownload,
    Pause,
    Resume,
    StartQueued,
    Retry,
}

impl QuickAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => t("ダウンロード"),
            Self::Redownload => t("再ダウンロード"),
            Self::Pause => t("一時停止する"),
            Self::Resume => t("再開"),
            Self::StartQueued => t("開始"),
            Self::Retry => t("再試行"),
        }
    }
}

pub fn action(job: Option<&QueueItem>, url: &str, has_completed_url: bool) -> QuickAction {
    let Some(job) = job else {
        return QuickAction::Start;
    };
    if job.status() == ItemStatus::Downloading {
        return QuickAction::Pause;
    }
    if job.url().as_ref() == url.trim() {
        match job.status() {
            ItemStatus::Queued => QuickAction::StartQueued,
            ItemStatus::Paused => QuickAction::Resume,
            ItemStatus::Failed => QuickAction::Retry,
            ItemStatus::Completed | ItemStatus::Skipped => QuickAction::Redownload,
            _ => QuickAction::Start,
        }
    } else if has_completed_url {
        QuickAction::Redownload
    } else {
        QuickAction::Start
    }
}

/// 主操作とは別にキャンセルを表示するかどうか。
pub fn cancel_visible(job: Option<&QueueItem>) -> bool {
    job.is_some_and(|job| {
        matches!(
            job.status(),
            ItemStatus::Downloading | ItemStatus::Paused | ItemStatus::Queued
        )
    })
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
        ItemStatus::Queued => t("開始待ち"),
        ItemStatus::Downloading if job.progress() <= 0.0 && job.is_downloaded_unknown() => {
            t("取得中")
        }
        ItemStatus::Downloading if job.progress() >= 100.0 => t("変換中"),
        ItemStatus::Downloading => t("ダウンロード中"),
        ItemStatus::Paused => t("一時停止"),
        ItemStatus::Completed => t("完了"),
        ItemStatus::Failed => t("失敗"),
        ItemStatus::Skipped => t("保存済み"),
    }
}

pub fn requires_authentication(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("認証")
        || error.contains("authentication")
        || error.contains("sign in")
        || error.contains("not a bot")
        || error.contains("cookies")
}
