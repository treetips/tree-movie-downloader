//! ダウンロードスケジューラーと GPUI のイベントアダプター。

use crate::application::i18n::t;
use crate::tf;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;

use gpui_kit::{AppContext as _, AsyncApp, Context, Entity};

use crate::application::download::engine::{
    ActiveDownload, CompletionReporter, DownloadEngine, DownloadEvent, ExistingFile, TerminalKind,
    ThumbnailLoader, is_terminal_event, terminal_feedback, terminal_kind,
};
use crate::application::download::scheduler::{
    DownloadScheduler, ToggleAllDecision, ToggleDecision,
};
use crate::application::settings::SettingsStore;
use crate::domain::download::{ItemStatus, Site};
use crate::presentation::download::queue_view_model::{QueueEvent, QueueModel};
use crate::presentation::download::thumbnail::Thumbnail;

/// 事前チェック後に行う開始処理。
#[derive(Clone, Copy)]
enum FollowUp {
    Site(Site),
    Pending,
    All,
}

/// スケジューリングを Application に委譲し、GPUI の状態更新とタスク起動を担当する。
pub struct DownloadManager {
    queue: Entity<QueueModel>,
    engine: Arc<dyn DownloadEngine>,
    reporter: Arc<dyn CompletionReporter>,
    settings: Arc<dyn SettingsStore>,
    thumbnails: Arc<dyn ThumbnailLoader>,
    scheduler: DownloadScheduler,
    expanded_logs: HashSet<Site>,
}

impl DownloadManager {
    pub fn new(
        queue: Entity<QueueModel>,
        engine: Arc<dyn DownloadEngine>,
        reporter: Arc<dyn CompletionReporter>,
        settings: Arc<dyn SettingsStore>,
        thumbnails: Arc<dyn ThumbnailLoader>,
    ) -> Self {
        Self {
            queue,
            engine,
            reporter,
            settings,
            thumbnails,
            scheduler: DownloadScheduler::default(),
            expanded_logs: HashSet::new(),
        }
    }

    /// サイトの開始・一時停止を切り替える。
    pub fn toggle_site(&mut self, site: Site, cx: &mut Context<Self>) {
        let decision = {
            let queue = self.queue.read(cx);
            self.scheduler.toggle_site(site, queue)
        };
        match decision {
            ToggleDecision::Stop => self.stop_site(site),
            ToggleDecision::MarkPaused => {
                self.queue.update(cx, |model, cx| {
                    model.pause_site(site);
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
            }
            ToggleDecision::Start => {
                self.reset_failed_items(Some(site), cx);
                self.precheck_existing_downloads(Some(site), cx, FollowUp::Site(site));
            }
            ToggleDecision::None => {}
        }
    }

    /// 失敗した項目を待機状態へ戻す。完了・スキップは対象にしない。
    fn reset_failed_items(&mut self, only_site: Option<Site>, cx: &mut Context<Self>) {
        self.queue.update(cx, |model, cx| {
            let retried = match only_site {
                Some(site) => model.retry_failed_for_site(site),
                None => model.retry_failed(),
            };
            if retried > 0 {
                cx.emit(QueueEvent::Changed);
                cx.notify();
            }
        });
    }

    /// 完了・スキップ以外の項目があるサイトを開始する。ツールバーの `開始する` から使う。
    pub fn start_pending_sites(&mut self, cx: &mut Context<Self>) {
        self.reset_failed_items(None, cx);
        self.precheck_existing_downloads(None, cx, FollowUp::Pending);
    }

    pub fn log_expanded(&self, site: Site) -> bool {
        self.expanded_logs.contains(&site)
    }

    pub fn toggle_log(&mut self, site: Site, cx: &mut Context<Self>) {
        if !self.expanded_logs.insert(site) {
            self.expanded_logs.remove(&site);
        }
        cx.notify();
    }

    /// 全サイトを開始・一時停止する。キーボードショートカット用。
    pub fn toggle_all(&mut self, cx: &mut Context<Self>) {
        let decision = {
            let queue = self.queue.read(cx);
            self.scheduler.toggle_all(queue)
        };
        match decision {
            ToggleAllDecision::Pause => self.pause_all(cx),
            ToggleAllDecision::Start => {
                self.reset_failed_items(None, cx);
                self.precheck_existing_downloads(None, cx, FollowUp::All);
            }
        }
    }

    /// 実行中の項目をすべて一時停止する。項目はキューに残す。
    pub fn pause_all(&mut self, cx: &mut Context<Self>) {
        let active_sites = self.scheduler.active_sites();
        for site in &active_sites {
            self.stop_site(*site);
        }
        self.queue.update(cx, |model, cx| {
            model.pause_without_active_sites(&active_sites);
            cx.emit(QueueEvent::Changed);
            cx.notify();
        });
    }

    /// 一時停止中の項目をすべてキャンセルする。取得中・待機中の項目は対象にしない。
    pub fn cancel_paused_all(&mut self, cx: &mut Context<Self>) -> usize {
        let ids: Vec<u64> = self
            .queue
            .read(cx)
            .items()
            .iter()
            .filter(|item| item.status() == ItemStatus::Paused)
            .map(|item| item.id())
            .collect();
        let mut cancelled = 0;
        for id in ids {
            if self.delete_item(id, cx).is_ok() {
                cancelled += 1;
            }
        }
        cancelled
    }

    /// 実行中のプロセスを停止する。キュー項目自体は削除しない。
    pub fn stop_site(&mut self, site: Site) {
        if let Some(active) = self.scheduler.active(site) {
            let active = active.clone();
            self.engine.cancel(&active);
        }
    }

    /// 指定した項目を直接開始する。完了後に同サイトの後続項目は自動開始しない。
    pub fn start_item(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        self.start_item_with_force(id, false, cx)
    }

    /// 開始対象の項目群について、保存先に既存ファイルがあるものを
    /// スキップ済みにする事前チェック。
    ///
    /// URLからIDが直接取れる項目だけを対象とし、保存先フォルダの走査を
    /// 並列化して一括で行う（並列数はCPUコア数の半分程度に抑える）。
    /// 対象は開始しようとしているサイトの開始できる（待機中・一時停止・失敗）項目に限る。
    /// IDが取れない項目や見つからなかった項目は従来の処理に委ねる。
    fn precheck_existing_downloads(
        &mut self,
        only_site: Option<Site>,
        cx: &mut Context<Self>,
        follow_up: FollowUp,
    ) {
        let parallelism = std::thread::available_parallelism()
            .map(|count| (count.get() / 2).max(1))
            .unwrap_or(1);
        let targets = {
            let queue = self.queue.read(cx);
            queue
                .items()
                .iter()
                .filter(|item| {
                    item.status().is_startable()
                        && !item.timed_out()
                        && only_site.is_none_or(|site| item.site() == site)
                })
                .map(|item| {
                    (
                        item.id(),
                        item.url().to_string(),
                        item.destination().to_string(),
                    )
                })
                .collect::<Vec<_>>()
        };
        if targets.is_empty() {
            self.run_follow_up(follow_up, cx);
            return;
        }
        let engine = self.engine.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { engine.find_existing_files(&targets, parallelism) })
                .await;
            let _ = this.update(cx, |manager, cx| {
                manager.apply_existing_files(found, cx);
                manager.run_follow_up(follow_up, cx);
            });
        })
        .detach();
    }

    fn run_follow_up(&mut self, follow_up: FollowUp, cx: &mut Context<Self>) {
        match follow_up {
            FollowUp::Site(site) => self.start_site(site, cx),
            FollowUp::Pending => {
                let sites = {
                    let queue = self.queue.read(cx);
                    self.scheduler.pending_sites(queue)
                };
                for site in sites {
                    self.start_site(site, cx);
                }
            }
            FollowUp::All => {
                for site in Site::ALL {
                    self.start_site(site, cx);
                }
            }
        }
    }

    fn apply_existing_files(&mut self, found: Vec<ExistingFile>, cx: &mut Context<Self>) {
        if found.is_empty() {
            return;
        }
        self.queue.update(cx, |model, cx| {
            for existing in &found {
                model.skip_already_downloaded(
                    existing.id,
                    &existing.path,
                    existing.size.as_deref(),
                    existing.height,
                );
            }
            cx.emit(QueueEvent::Changed);
            cx.notify();
        });
    }

    /// 一時停止した項目を再開し、完了後は同サイトの後続項目を続ける。
    pub fn resume_item(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let site = {
            let queue = self.queue.read(cx);
            let Some(item) = queue.item(id) else {
                return false;
            };
            if !matches!(item.status(), ItemStatus::Paused | ItemStatus::Queued) {
                return false;
            }
            item.site()
        };
        self.start_task(site, Some(id), true, false, cx)
    }

    /// 待機中・一時停止中の項目を、既存ファイルの上書きを許可して開始する。
    ///
    /// 完了・スキップ済み項目は、呼び出し側で先に再ダウンロード用の項目へ
    /// 置き換えてから、その新しい識別子を渡す必要がある。
    pub fn start_forced_item(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        self.start_item_with_force(id, true, cx)
    }

    fn start_item_with_force(&mut self, id: u64, force: bool, cx: &mut Context<Self>) -> bool {
        let site = {
            let queue = self.queue.read(cx);
            let Some(item) = queue.item(id) else {
                return false;
            };
            if !matches!(item.status(), ItemStatus::Paused | ItemStatus::Queued) {
                return false;
            }
            item.site()
        };
        self.start_task(site, Some(id), false, force, cx)
    }

    /// 実行中の指定項目を一時停止する。キュー項目と部分ファイルは残す。
    pub fn pause_item(&mut self, id: u64, cx: &mut Context<Self>) -> Result<(), String> {
        let active = {
            let queue = self.queue.read(cx);
            self.scheduler.running_item(id, queue)?
        };
        self.engine.cancel(&active);
        Ok(())
    }

    /// 指定した項目のダウンロードを中止する。キュー項目と部分ファイルは残すため、
    /// 次回の開始で同じ項目から再開できる。キューからの削除は行わない。
    pub fn cancel_item(&mut self, id: u64, cx: &mut Context<Self>) -> Result<(), String> {
        let status = {
            let queue = self.queue.read(cx);
            queue
                .item(id)
                .map(|item| item.status())
                .ok_or_else(|| t("キャンセル対象の項目が見つかりません。").to_string())?
        };
        match status {
            ItemStatus::Downloading => {
                let active = {
                    let queue = self.queue.read(cx);
                    self.scheduler.running_item(id, queue)?
                };
                self.engine.cancel(&active);
                Ok(())
            }
            ItemStatus::Paused => Ok(()),
            ItemStatus::Queued => {
                self.queue.update(cx, |model, cx| {
                    model.pause_item(id);
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
                Ok(())
            }
            _ => Err(t("実行中・一時停止中・待機中の項目だけをキャンセルできます。").into()),
        }
    }

    /// キュー項目と部分ファイルを削除する。一時停止中の一括キャンセル専用。
    fn delete_item(&mut self, id: u64, cx: &mut Context<Self>) -> Result<(), String> {
        let status = {
            let queue = self.queue.read(cx);
            queue
                .item(id)
                .map(|item| item.status())
                .ok_or_else(|| t("キャンセル対象の項目が見つかりません。").to_string())?
        };
        match status {
            ItemStatus::Downloading => {
                let active = {
                    let queue = self.queue.read(cx);
                    self.scheduler.running_item(id, queue)?
                };
                active.discard.store(true, Ordering::SeqCst);
                self.engine.cancel(&active);
                Ok(())
            }
            ItemStatus::Paused | ItemStatus::Queued => {
                let partial_path = self.queue.update(cx, |model, cx| {
                    let partial_path = model.cancel(id);
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                    partial_path
                });
                if let Some(path) = partial_path {
                    self.engine.discard_partial(&path);
                }
                Ok(())
            }
            _ => Err(t("実行中または一時停止中の項目だけをキャンセルできます。").into()),
        }
    }

    fn start_site(&mut self, site: Site, cx: &mut Context<Self>) {
        let _ = self.start_task(site, None, true, false, cx);
    }

    fn start_task(
        &mut self,
        site: Site,
        id: Option<u64>,
        continue_site: bool,
        force: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let settings = self
            .settings
            .cached()
            .unwrap_or_else(|| self.settings.load());
        let cookies_from_browser = self.engine.cookies_from_browser();
        let task = {
            let queue = self.queue.read(cx);
            self.scheduler
                .plan_start(site, id, force, queue, &settings, cookies_from_browser)
        };
        let Some(task) = task else {
            return false;
        };

        let taken = self.queue.update(cx, |model, cx| {
            // 失敗項目が選ばれた場合は開始直前に待機中へ戻す（通常は開始前にまとめて戻し済み）。
            model.retry(task.id);
            let item = model.take_item_for_site(site, task.id)?;
            cx.emit(QueueEvent::Changed);
            cx.notify();
            Some(item)
        });
        let Some(item) = taken else {
            return false;
        };
        debug_assert_eq!(item.id(), task.id);

        let (tx, rx) = smol::channel::unbounded::<DownloadEvent>();
        let cancel = Arc::new(AtomicBool::new(false));
        let pid = Arc::new(AtomicU32::new(0));
        let finished = Arc::new(AtomicBool::new(false));
        let discard = Arc::new(AtomicBool::new(false));
        let active = ActiveDownload {
            id: task.id,
            cancel: cancel.clone(),
            pid: pid.clone(),
            finished: finished.clone(),
            discard: discard.clone(),
        };
        if let Err(error) = self.scheduler.register(site, active) {
            self.queue.update(cx, |model, cx| {
                model.pause_item(task.id);
                cx.emit(QueueEvent::Changed);
                cx.notify();
            });
            eprintln!("{}", tf!("ダウンロードを開始できませんでした: {}", error));
            return false;
        }
        cx.notify();

        let worker_task = task.clone();
        let task_id = task.id;
        let task_url = crate::domain::download::compact_url(&task.url);
        let worker_tx = tx.clone();
        let engine = self.engine.clone();
        let engine_for_events = self.engine.clone();
        let cancel_for_events = cancel.clone();
        let discard_for_events = discard.clone();
        thread::spawn(move || {
            engine.run(worker_task, cancel, pid, worker_tx, finished);
        });

        let queue = self.queue.clone();
        let manager = cx.entity().downgrade();
        let reporter = self.reporter.clone();
        let thumbnails = self.thumbnails.clone();
        cx.spawn(async move |_, cx| {
            let mut terminal_received = false;
            let mut last_terminal = None;
            while let Ok(mut event) = rx.recv().await {
                if cancel_for_events.load(Ordering::SeqCst)
                    && is_terminal_event(&event)
                    && !matches!(event, DownloadEvent::Cancelled { .. })
                {
                    event = DownloadEvent::Cancelled { id: task_id };
                }
                if let Some(terminal) = terminal_kind(&event) {
                    terminal_received = true;
                    last_terminal = Some(terminal);
                }
                let feedback = terminal_feedback(&event);
                match event {
                    DownloadEvent::Progress {
                        id,
                        percent,
                        downloaded,
                        total,
                        eta,
                        partial_path,
                    } => {
                        queue.update(cx, |model, cx| {
                            model.set_item_progress(
                                id,
                                percent,
                                downloaded.into(),
                                total.into(),
                                eta.map(Into::into),
                                partial_path.map(Into::into),
                            );
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    }
                    DownloadEvent::Completed {
                        id,
                        path,
                        size,
                        height,
                        ..
                    } => {
                        queue.update(cx, |model, cx| {
                            model.complete_item_with_size(
                                id,
                                path.as_deref(),
                                size.as_deref(),
                                height,
                            );
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                        reporter.report(feedback);
                        break;
                    }
                    DownloadEvent::Failed { id, error, .. } => {
                        queue.update(cx, |model, cx| {
                            model.fail_item(id, error);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                        reporter.report(feedback);
                        break;
                    }
                    DownloadEvent::Skipped {
                        id,
                        path,
                        title,
                        thumbnail_url,
                        size,
                        height,
                    } => {
                        let generation = queue.update(cx, |model, cx| {
                            model.set_item_metadata(id, title.as_deref(), thumbnail_url.as_deref());
                            model.skip_already_downloaded_with_size(
                                id,
                                &path,
                                size.as_deref(),
                                height,
                            );
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                            model.thumbnail_generation(id)
                        });
                        if let Some(url) = thumbnail_url.filter(|url| !url.trim().is_empty()) {
                            spawn_thumbnail_load(
                                queue.clone(),
                                thumbnails.clone(),
                                id,
                                url,
                                generation,
                                cx,
                            );
                        }
                        reporter.report(feedback);
                        break;
                    }
                    DownloadEvent::Metadata {
                        id,
                        title,
                        thumbnail_url,
                    } => {
                        let generation = queue.update(cx, |model, cx| {
                            model.set_item_metadata(id, title.as_deref(), thumbnail_url.as_deref());
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                            model.thumbnail_generation(id)
                        });
                        if let Some(url) = thumbnail_url.filter(|url| !url.trim().is_empty()) {
                            spawn_thumbnail_load(
                                queue.clone(),
                                thumbnails.clone(),
                                id,
                                url,
                                generation,
                                cx,
                            );
                        }
                    }
                    DownloadEvent::Warning { id, message } => {
                        queue.update(cx, |model, cx| {
                            model.warn_item(id, message);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    }
                    DownloadEvent::Cancelled { id } => {
                        let discard = discard_for_events.load(Ordering::SeqCst);
                        let partial_path = queue.update(cx, |model, cx| {
                            let partial_path = if discard {
                                model.cancel(id)
                            } else {
                                model.pause_item(id);
                                None
                            };
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                            partial_path
                        });
                        if let Some(path) = partial_path {
                            engine_for_events.discard_partial(&path);
                        }
                        break;
                    }
                }
            }

            if !terminal_received {
                if cancel_for_events.load(Ordering::SeqCst) {
                    let discard = discard_for_events.load(Ordering::SeqCst);
                    let partial_path = queue.update(cx, |model, cx| {
                        let partial_path = if discard {
                            model.cancel(task_id)
                        } else {
                            model.pause_item(task_id);
                            None
                        };
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                        partial_path
                    });
                    if let Some(path) = partial_path {
                        engine_for_events.discard_partial(&path);
                    }
                    last_terminal = Some(TerminalKind::Cancelled);
                } else {
                    let error = t("ダウンロード処理が途中で終了しました。").to_string();
                    queue.update(cx, |model, cx| {
                        model.fail_item(task_id, error.clone());
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    });
                    reporter.report(terminal_feedback(&DownloadEvent::Failed {
                        id: task_id,
                        url: task_url,
                        error,
                    }));
                    last_terminal = Some(TerminalKind::Failed);
                }
            }

            let _ = manager.update(cx, |manager, cx| {
                if manager.scheduler.finish(site, last_terminal, continue_site) {
                    manager.start_site(site, cx);
                }
                cx.notify();
            });
        })
        .detach();
        true
    }
}

fn spawn_thumbnail_load(
    queue: Entity<QueueModel>,
    thumbnails: Arc<dyn ThumbnailLoader>,
    id: u64,
    url: String,
    generation: u64,
    cx: &mut AsyncApp,
) {
    let thumbnail_queue = queue.clone();
    cx.spawn(async move |cx| {
        let thumbnail_url = url.clone();
        let image = cx
            .background_spawn(async move { thumbnails.load(&thumbnail_url) })
            .await;
        match image {
            Ok(data) => {
                let thumbnail = Thumbnail::from_data(&data);
                thumbnail_queue.update(cx, |model, cx| {
                    if model.set_item_thumbnail_if_generation(id, &url, generation, thumbnail) {
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    }
                });
            }
            Err(error) => {
                thumbnail_queue.update(cx, |model, cx| {
                    if model.thumbnail_matches_generation(id, &url, generation) {
                        model.info_item(id, tf!("サムネイルを表示できません: {}", error));
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    }
                });
            }
        }
    })
    .detach();
}
