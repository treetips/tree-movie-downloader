//! サイト単位のダウンロードスケジューリング。

use crate::application::i18n::t;
use crate::tf;
use std::collections::HashMap;

use crate::application::download::engine::{ActiveDownload, DownloadTask, TerminalKind};
use crate::application::download::queue::{Queue, QueueItem};
use crate::domain::download::{ItemStatus, Site};
use crate::domain::settings::{AppSettings, DEFAULT_FILENAME_TEMPLATE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleDecision {
    Start,
    /// 実行中のプロセスを停止し、項目は一時停止として残す。
    Stop,
    /// プロセスは無いが、表示上の取得中を一時停止へ戻す。
    MarkPaused,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleAllDecision {
    Start,
    Pause,
}

#[derive(Default)]
pub struct DownloadScheduler {
    active: HashMap<Site, ActiveDownload>,
}

impl DownloadScheduler {
    pub fn is_active(&self, site: Site) -> bool {
        self.active.contains_key(&site)
    }

    pub fn active(&self, site: Site) -> Option<&ActiveDownload> {
        self.active.get(&site)
    }

    pub fn active_sites(&self) -> Vec<Site> {
        self.active.keys().copied().collect()
    }

    pub fn has_running_processes(&self) -> bool {
        self.active
            .values()
            .any(|active| !active.cancel.load(std::sync::atomic::Ordering::SeqCst))
    }

    pub fn toggle_site(&self, site: Site, queue: &Queue) -> ToggleDecision {
        if self.is_active(site) {
            ToggleDecision::Stop
        } else if queue.site_is_running(site) {
            ToggleDecision::MarkPaused
        } else if has_startable_for_site(queue, site) {
            ToggleDecision::Start
        } else {
            ToggleDecision::None
        }
    }

    pub fn pending_sites(&self, queue: &Queue) -> Vec<Site> {
        Site::ALL
            .into_iter()
            .filter(|site| !self.is_active(*site) && has_startable_for_site(queue, *site))
            .collect()
    }

    pub fn toggle_all(&self, queue: &Queue) -> ToggleAllDecision {
        if self.has_running_processes() || queue.active_item().is_some() {
            ToggleAllDecision::Pause
        } else {
            ToggleAllDecision::Start
        }
    }

    /// 実行中の項目に対応するプロセスを返す。一時停止とキャンセルの共通の検証に使う。
    pub fn running_item(&self, id: u64, queue: &Queue) -> Result<ActiveDownload, String> {
        let item = queue
            .item(id)
            .ok_or_else(|| t("対象の項目が見つかりません。").to_string())?;
        if item.status() != ItemStatus::Downloading {
            return Err(t("実行中の項目だけを操作できます。").into());
        }
        let active = self
            .active(item.site())
            .ok_or_else(|| t("実行中のプロセスが見つかりません。").to_string())?;
        if active.id != id {
            return Err(t("指定した項目は現在実行中ではありません。").into());
        }
        Ok(active.clone())
    }

    pub fn plan_start(
        &self,
        site: Site,
        id: Option<u64>,
        force: bool,
        queue: &Queue,
        settings: &AppSettings,
        cookies_from_browser: Option<String>,
    ) -> Option<DownloadTask> {
        if self.is_active(site) || queue.site_is_running(site) {
            return None;
        }
        let item = select_item(queue, site, id)?;
        let filename_template = if settings.filename_template.trim().is_empty() {
            DEFAULT_FILENAME_TEMPLATE.to_string()
        } else {
            settings.filename_template.clone()
        };
        let cookies_from_browser = cookies_from_browser.or_else(|| {
            settings
                .cookies_from_browser
                .yt_dlp_value()
                .map(str::to_string)
        });
        Some(DownloadTask {
            id: item.id(),
            url: item.url().to_string(),
            quality: item.quality(),
            audio: item.audio(),
            container: item.container(),
            video_codec: item.video_codec(),
            video_codec_priority: *item.video_codec_priority(),
            audio_container: item.audio_container(),
            audio_codec: item.audio_codec(),
            audio_codec_priority: *item.audio_codec_priority(),
            destination: item.destination().to_string(),
            filename_template,
            cookies_from_browser,
            retries: queue.settings().retries().max(1),
            single_item: item.is_single_item(),
            force: force || item.timed_out(),
        })
    }

    pub fn register(&mut self, site: Site, active: ActiveDownload) -> Result<(), String> {
        if self.active.contains_key(&site) {
            return Err(tf!("{} は既に実行中です。", t(site.label())));
        }
        self.active.insert(site, active);
        Ok(())
    }

    pub fn finish(
        &mut self,
        site: Site,
        terminal: Option<TerminalKind>,
        continue_site: bool,
    ) -> bool {
        self.active.remove(&site);
        continue_site && terminal != Some(TerminalKind::Cancelled)
    }
}

/// 開始可能な項目があるか。失敗も含むが、開始前に呼び出し側が待機中へ戻す前提
/// (DownloadManager::reset_failed_items と開始時のリセットで担保する)。
fn has_startable_for_site(queue: &Queue, site: Site) -> bool {
    queue
        .items()
        .iter()
        .any(|item| item.site() == site && item.status().is_startable())
}

fn select_item(queue: &Queue, site: Site, id: Option<u64>) -> Option<QueueItem> {
    if let Some(id) = id {
        return queue
            .item(id)
            .filter(|item| {
                item.site() == site
                    && matches!(item.status(), ItemStatus::Paused | ItemStatus::Queued)
            })
            .cloned();
    }
    // 失敗も最終候補として選ぶ。開始直前に呼び出し側で待機中へ戻される
    // (DownloadManager::start_task 参照)ため、無言で開始できない状態にしない。
    queue
        .items()
        .iter()
        .find(|item| item.site() == site && item.status() == ItemStatus::Paused)
        .or_else(|| {
            queue
                .items()
                .iter()
                .find(|item| item.site() == site && item.status() == ItemStatus::Queued)
        })
        .or_else(|| {
            queue
                .items()
                .iter()
                .find(|item| item.site() == site && item.status() == ItemStatus::Failed)
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::download::engine::DownloadEvent;
    use crate::domain::download::{DEFAULT_AUDIO, DEFAULT_CONTAINER, DEFAULT_QUALITY, Site};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32};

    fn queue() -> Queue {
        Queue::new("/tmp".to_string())
    }

    fn active(id: u64) -> ActiveDownload {
        ActiveDownload {
            id,
            cancel: Arc::new(AtomicBool::new(false)),
            pid: Arc::new(AtomicU32::new(0)),
            finished: Arc::new(AtomicBool::new(false)),
            discard: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn permits_one_active_download_per_site() {
        let mut scheduler = DownloadScheduler::default();
        scheduler
            .register(Site::YouTube, active(1))
            .expect("register YouTube");
        scheduler.register(Site::X, active(2)).expect("register X");
        assert!(scheduler.register(Site::YouTube, active(3)).is_err());
        assert_eq!(scheduler.active_sites().len(), 2);
    }

    #[test]
    fn site_completion_starts_next_but_cancellation_does_not() {
        let mut scheduler = DownloadScheduler::default();
        scheduler
            .register(Site::YouTube, active(1))
            .expect("register");

        assert!(scheduler.finish(Site::YouTube, Some(TerminalKind::Completed), true,));
        scheduler
            .register(Site::YouTube, active(2))
            .expect("register again");
        assert!(!scheduler.finish(Site::YouTube, Some(TerminalKind::Cancelled), true,));
    }

    #[test]
    fn direct_completion_does_not_start_next() {
        let mut scheduler = DownloadScheduler::default();
        scheduler
            .register(Site::YouTube, active(1))
            .expect("register");
        assert!(!scheduler.finish(Site::YouTube, Some(TerminalKind::Completed), false,));
    }

    #[test]
    fn abnormal_channel_close_starts_next_for_site_mode() {
        let mut scheduler = DownloadScheduler::default();
        scheduler
            .register(Site::YouTube, active(1))
            .expect("register");
        assert!(scheduler.finish(Site::YouTube, None, true));
    }

    #[test]
    fn plans_paused_items_before_queued_items() {
        let mut queue = queue();
        let first = queue
            .add_single_url(
                "https://example.com/first",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add first");
        queue
            .add_single_url(
                "https://example.com/second",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add second");
        queue
            .take_item_for_site(Site::Other, first)
            .expect("start first");
        queue.pause_item(first);
        let scheduler = DownloadScheduler::default();
        let settings = AppSettings::default();

        let task = scheduler
            .plan_start(Site::Other, None, false, &queue, &settings, None)
            .expect("paused item");
        assert_eq!(task.id, first);
    }

    #[test]
    fn failed_only_site_is_pending() {
        let mut queue = queue();
        let first = queue
            .add_single_url(
                "https://example.com/first",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add first");
        queue.fail_item(first, "failed");
        let scheduler = DownloadScheduler::default();
        assert_eq!(scheduler.pending_sites(&queue), vec![Site::Other]);
        assert_eq!(
            scheduler.toggle_site(Site::Other, &queue),
            ToggleDecision::Start
        );
    }

    #[test]
    fn plans_failed_item_as_last_resort() {
        let mut queue = queue();
        let first = queue
            .add_single_url(
                "https://example.com/first",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add first");
        queue.fail_item(first, "failed");
        let scheduler = DownloadScheduler::default();
        let settings = AppSettings::default();

        let task = scheduler
            .plan_start(Site::Other, None, false, &queue, &settings, None)
            .expect("failed item");
        assert_eq!(task.id, first);
    }

    #[test]
    fn timed_out_failed_item_plans_a_forced_restart() {
        let mut timed_out_queue = queue();
        let first = timed_out_queue
            .add_single_url(
                "https://example.com/first",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add first");
        timed_out_queue.fail_item(
            first,
            format!(
                "yt-dlpが180秒間{}しました。",
                crate::domain::download::IDLE_TIMEOUT_MESSAGE
            ),
        );
        let scheduler = DownloadScheduler::default();
        let settings = AppSettings::default();

        let task = scheduler
            .plan_start(Site::Other, None, false, &timed_out_queue, &settings, None)
            .expect("timed out item");
        assert!(task.force, "timeout failure resumes instead of skipping");

        let mut other_queue = queue();
        let first = other_queue
            .add_single_url(
                "https://example.com/first",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add first");
        other_queue.fail_item(first, "failed");
        let task = scheduler
            .plan_start(Site::Other, None, false, &other_queue, &settings, None)
            .expect("failed item");
        assert!(!task.force);
    }

    #[test]
    fn rejects_stopping_a_non_running_item() {
        let queue = queue();
        let scheduler = DownloadScheduler::default();
        assert!(scheduler.running_item(1, &queue).is_err());
    }

    #[test]
    fn terminal_kind_matches_engine_events() {
        assert_eq!(
            crate::application::download::engine::terminal_kind(&DownloadEvent::Cancelled {
                id: 1
            }),
            Some(TerminalKind::Cancelled)
        );
    }
}
