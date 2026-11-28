//! ダウンロードスケジューラーと GPUI のイベントアダプター。

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;

use gpui_kit::{AppContext as _, AsyncApp, Context, Entity};

use crate::application::download::engine::{
    ActiveDownload, CompletionReporter, DownloadEngine, DownloadEvent, TerminalKind,
    ThumbnailLoader, is_terminal_event, terminal_feedback, terminal_kind,
};
use crate::application::download::scheduler::{
    DownloadScheduler, ToggleAllDecision, ToggleDecision,
};
use crate::application::settings::SettingsStore;
use crate::domain::download::{ItemStatus, Site};
use crate::presentation::download::queue_view_model::{QueueEvent, QueueModel};
use crate::presentation::download::thumbnail::Thumbnail;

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
            ToggleDecision::Cancel => self.cancel_site(site),
            ToggleDecision::Pause => {
                self.queue.update(cx, |model, cx| {
                    model.pause_site(site);
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
            }
            ToggleDecision::Start => self.start_site(site, cx),
            ToggleDecision::None => {}
        }
    }

    /// 待機中・一時停止の項目があるサイトを開始する。ツールバーの `開始する` から使う。
    pub fn start_pending_sites(&mut self, cx: &mut Context<Self>) {
        let sites = {
            let queue = self.queue.read(cx);
            self.scheduler.pending_sites(queue)
        };
        for site in sites {
            self.start_site(site, cx);
        }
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
            ToggleAllDecision::Pause => {
                for site in self.scheduler.active_sites() {
                    self.cancel_site(site);
                }
                self.queue.update(cx, |model, cx| {
                    model.set_running(false);
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
            }
            ToggleAllDecision::Start => {
                for site in Site::ALL {
                    self.start_site(site, cx);
                }
            }
        }
    }

    /// 実行中のプロセスを停止する。キュー項目自体は削除しない。
    pub fn cancel_site(&mut self, site: Site) {
        if let Some(active) = self.scheduler.active(site) {
            let active = active.clone();
            self.engine.cancel(&active);
        }
    }

    /// 指定した項目を直接開始する。完了後に同サイトの後続項目は自動開始しない。
    pub fn start_item(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        self.start_item_with_force(id, false, cx)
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

    /// 現在実行中の指定項目だけをキャンセルする。
    pub fn cancel_item(&mut self, id: u64, cx: &mut Context<Self>) -> Result<(), String> {
        let active = {
            let queue = self.queue.read(cx);
            self.scheduler.cancel_item(id, queue)?
        };
        self.engine.cancel(&active);
        Ok(())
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
        let active = ActiveDownload {
            id: task.id,
            cancel: cancel.clone(),
            pid: pid.clone(),
            finished: finished.clone(),
        };
        if let Err(error) = self.scheduler.register(site, active) {
            self.queue.update(cx, |model, cx| {
                model.pause_item(task.id);
                cx.emit(QueueEvent::Changed);
                cx.notify();
            });
            eprintln!("ダウンロードを開始できませんでした: {error}");
            return false;
        }
        cx.notify();

        let worker_task = task.clone();
        let task_id = task.id;
        let task_url = crate::domain::download::compact_url(&task.url);
        let worker_tx = tx.clone();
        let engine = self.engine.clone();
        let cancel_for_events = cancel.clone();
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
                    } => {
                        queue.update(cx, |model, cx| {
                            model.set_item_progress(
                                id,
                                percent,
                                downloaded.into(),
                                total.into(),
                                eta.map(Into::into),
                            );
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    }
                    DownloadEvent::Completed { id, path, .. } => {
                        queue.update(cx, |model, cx| {
                            model.complete_item(id, path.as_deref());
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
                    } => {
                        let generation = queue.update(cx, |model, cx| {
                            model.set_item_metadata(id, title.as_deref(), thumbnail_url.as_deref());
                            model.skip_already_downloaded(id, &path);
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
                        queue.update(cx, |model, cx| {
                            model.pause_item(id);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                        break;
                    }
                }
            }

            if !terminal_received {
                if cancel_for_events.load(Ordering::SeqCst) {
                    queue.update(cx, |model, cx| {
                        model.pause_item(task_id);
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    });
                    last_terminal = Some(TerminalKind::Cancelled);
                } else {
                    let error = "ダウンロード処理が途中で終了しました。".to_string();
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
                        model.info_item(id, format!("サムネイルを表示できません: {error}"));
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    }
                });
            }
        }
    })
    .detach();
}
