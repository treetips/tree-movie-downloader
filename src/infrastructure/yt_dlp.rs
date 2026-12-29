//! yt-dlp のプロセス実行、出力解析、リトライ、キャンセル。

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::application::download::engine::{
    ActiveDownload, CompletionReporter, DownloadEngine, DownloadEvent, DownloadTask, ExistingFile,
    TerminalFeedback,
};
use crate::application::settings::{AppResources, SettingsStore};
use crate::domain::app::APP_NAME;
use crate::domain::download::{
    AudioCodec, AudioQuality, Container, IDLE_TIMEOUT_MESSAGE, Quality, Site, VideoCodec,
    compact_url, is_bilibili_url, yt_dlp_url,
};
use crate::infrastructure::file_actions::expand_path;
use crate::infrastructure::tools::{ToolPaths, is_executable_file};

/// 出力がこの時間途切れたら、yt-dlpが固まったとみなして停止する。
const IDLE_TIMEOUT: Duration = Duration::from_secs(180);
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
/// 実ファイルの高さ確認（ffprobe）の上限時間。
const FILE_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct YtDlpEngine;

impl YtDlpEngine {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl DownloadEngine for YtDlpEngine {
    fn cookies_from_browser(&self) -> Option<String> {
        env_cookies_from_browser()
    }

    fn cancel(&self, active: &ActiveDownload) {
        cancel_active(active);
    }

    fn discard_partial(&self, path: &str) {
        discard_partial(path);
    }

    fn find_existing_files(
        &self,
        targets: &[(u64, String, String)],
        parallelism: usize,
    ) -> Vec<ExistingFile> {
        find_existing_files(targets, parallelism)
    }

    fn run(
        &self,
        task: DownloadTask,
        cancel: Arc<AtomicBool>,
        pid: Arc<AtomicU32>,
        events: smol::channel::Sender<DownloadEvent>,
        finished: Arc<AtomicBool>,
    ) {
        run_worker(task, cancel, pid, events, finished.clone());
        finished.store(true, Ordering::SeqCst);
    }
}

enum RunOutcome {
    Success {
        path: Option<String>,
        size: Option<String>,
        height: Option<u32>,
    },
    Failed(String),
    Cancelled,
}

#[derive(Debug, Deserialize)]
struct PrintedMetadata {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default)]
    filepath: Option<String>,
    #[serde(default)]
    height: Option<serde_json::Value>,
}

struct ExistingDownload {
    path: String,
    title: Option<String>,
    thumbnail_url: Option<String>,
    height: Option<u32>,
}
fn is_video_with_playlist(url: &str) -> bool {
    if !url.contains("list=") {
        return false;
    }
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let (host, path_and_query) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.trim_start_matches("www.").to_lowercase();
    let path = path_and_query.split(['?', '#']).next().unwrap_or_default();

    if host == "youtu.be" {
        return !path.is_empty();
    }
    if host == "youtube.com" || host.ends_with(".youtube.com") {
        return path == "watch"
            || path.starts_with("shorts/")
            || path.starts_with("live/")
            || path.starts_with("embed/");
    }
    false
}

fn cancel_active(active: &ActiveDownload) {
    active.cancel.store(true, Ordering::SeqCst);
    if active.finished.load(Ordering::SeqCst) {
        return;
    }
    let pid = active.pid.load(Ordering::SeqCst);
    let finished = active.finished.clone();
    thread::spawn(move || {
        terminate_process_group(pid, finished);
    });
}

#[cfg(unix)]
fn configure_process_group(command: &mut Command) {
    command.process_group(0);
}

#[cfg(not(unix))]
fn configure_process_group(_command: &mut Command) {}

fn terminate_process_group(pid: u32, finished: Arc<AtomicBool>) {
    if pid == 0 || finished.load(Ordering::SeqCst) {
        return;
    }
    signal_process_group(pid, "-TERM");
    signal_process_group(pid, "-KILL");
}

fn signal_process_group(pid: u32, signal: &str) {
    let _ = Command::new("/bin/kill")
        .arg(signal)
        .arg(process_group_target(pid))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(unix)]
fn process_group_target(pid: u32) -> String {
    format!("-{pid}")
}

#[cfg(not(unix))]
fn process_group_target(pid: u32) -> String {
    pid.to_string()
}

fn wait_for_child_exit(
    mut child: Child,
    pid: &Arc<AtomicU32>,
    finished: &Arc<AtomicBool>,
    timeout: Duration,
) -> Option<std::process::ExitStatus> {
    let target = pid.load(Ordering::SeqCst);
    let started = Instant::now();
    let hard_deadline = started + timeout + Duration::from_secs(2);
    let mut signalled = false;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        if !signalled && started.elapsed() >= timeout {
            signalled = true;
            terminate_process_group(target, finished.clone());
            let _ = child.kill();
        }
        if Instant::now() >= hard_deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn spawn_pipe_drain<R: Read + Send + 'static>(pipe: Option<R>) -> Option<mpsc::Receiver<()>> {
    let mut pipe = pipe?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = std::io::copy(&mut pipe, &mut std::io::sink());
        let _ = sender.send(());
    });
    Some(receiver)
}

fn spawn_output_reader<R: Read + Send + 'static>(
    pipe: Option<R>,
) -> Option<mpsc::Receiver<Vec<u8>>> {
    let mut pipe = pipe?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut output = Vec::new();
        let _ = pipe.read_to_end(&mut output);
        let _ = sender.send(output);
    });
    Some(receiver)
}

fn reap_cancelled_child(mut child: Child, pid: &Arc<AtomicU32>, finished: &Arc<AtomicBool>) {
    let target = child.id();
    terminate_process_group(target, finished.clone());
    let stdout = spawn_pipe_drain(child.stdout.take());
    let stderr = spawn_pipe_drain(child.stderr.take());
    let _ = wait_for_child_exit(child, pid, finished, Duration::ZERO);
    if let Some(receiver) = stdout {
        let _ = receive_output_with_timeout(receiver, target, finished);
    }
    if let Some(receiver) = stderr {
        let _ = receive_output_with_timeout(receiver, target, finished);
    }
    pid.store(0, Ordering::SeqCst);
}

fn receive_output_with_timeout<T: Send + 'static>(
    receiver: mpsc::Receiver<T>,
    pid: u32,
    finished: &Arc<AtomicBool>,
) -> Option<T> {
    match receiver.recv_timeout(Duration::from_secs(2)) {
        Ok(value) => Some(value),
        _ => {
            terminate_process_group(pid, finished.clone());
            receiver.recv_timeout(Duration::from_secs(2)).ok()
        }
    }
}

fn wait_for_child_output(
    mut child: Child,
    pid: &Arc<AtomicU32>,
    finished: &Arc<AtomicBool>,
    timeout: Duration,
) -> Option<Output> {
    let target = child.id();
    let stdout = spawn_output_reader(child.stdout.take());
    let status = wait_for_child_exit(child, pid, finished, timeout);
    let output = status.and_then(|status| {
        let stdout = match stdout {
            Some(receiver) => receive_output_with_timeout(receiver, target, finished)?,
            None => Vec::new(),
        };
        Some(Output {
            status,
            stdout,
            stderr: Vec::new(),
        })
    });
    pid.store(0, Ordering::SeqCst);
    output
}

fn single_video_only(task: &DownloadTask) -> bool {
    task.single_item || is_video_with_playlist(&task.url)
}

fn playlist_items_arg(task: &DownloadTask) -> &'static str {
    if task.single_item { "1" } else { "1-2" }
}

fn apply_overwrite_args(command: &mut Command, task: &DownloadTask) {
    if task.force {
        command.arg("--force-overwrites");
    } else {
        command.arg("--no-overwrites");
    }
}

fn apply_single_item_args(command: &mut Command, task: &DownloadTask) {
    if single_video_only(task) {
        command.arg("--no-playlist");
    }
    if task.single_item {
        command
            .arg("--playlist-items")
            .arg(playlist_items_arg(task));
    }
}

/// bilibiliはログインCookieがないとRangeヘッダなしのリクエストを
/// HTTP 403/567で拒否するため、チャンクダウンロードで常に
/// 範囲指定リクエストを送るようにする。
fn apply_bilibili_chunk_args(command: &mut Command, url: &str) {
    if is_bilibili_url(url) {
        command.arg("--http-chunk-size").arg("10M");
    }
}

/// 環境変数が設定されていれば、設定画面の値より優先する。
fn env_cookies_from_browser() -> Option<String> {
    std::env::var("YT_DLP_COOKIES_FROM_BROWSER")
        .ok()
        .map(|browser| browser.trim().to_string())
        .filter(|browser| !browser.is_empty())
}

fn run_worker(
    mut task: DownloadTask,
    cancel: Arc<AtomicBool>,
    pid: Arc<AtomicU32>,
    tx: smol::channel::Sender<DownloadEvent>,
    finished: Arc<AtomicBool>,
) {
    if cancel.load(Ordering::SeqCst) {
        let _ = tx.send_blocking(DownloadEvent::Cancelled { id: task.id });
        return;
    }

    if !task.force
        && let Some(existing) = already_downloaded_path(&task, &pid, &tx, &cancel, &finished)
    {
        if cancel.load(Ordering::SeqCst) {
            let _ = tx.send_blocking(DownloadEvent::Cancelled { id: task.id });
            return;
        }
        let size = output_size(std::slice::from_ref(&existing.path));
        let _ = tx.send_blocking(DownloadEvent::Skipped {
            id: task.id,
            path: existing.path,
            title: existing.title,
            thumbnail_url: existing.thumbnail_url,
            size,
            height: existing.height,
        });
        return;
    }

    let max_attempts = task.retries.max(1).saturating_add(1);
    let mut attempt = 0;

    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = tx.send_blocking(DownloadEvent::Cancelled { id: task.id });
            return;
        }

        attempt += 1;
        match run_once(&task, &cancel, &pid, &tx, &finished) {
            RunOutcome::Success { path, size, height } => {
                let _ = tx.send_blocking(DownloadEvent::Completed {
                    id: task.id,
                    url: compact_url(&task.url),
                    path,
                    size,
                    height,
                });
                return;
            }
            RunOutcome::Cancelled => {
                let _ = tx.send_blocking(DownloadEvent::Cancelled { id: task.id });
                return;
            }
            RunOutcome::Failed(error) => {
                if cancel.load(Ordering::SeqCst) {
                    let _ = tx.send_blocking(DownloadEvent::Cancelled { id: task.id });
                    return;
                }
                if task.cookies_from_browser.is_some() && is_cookies_extraction_error(&error) {
                    task.cookies_from_browser = None;
                    let _ = tx.send_blocking(DownloadEvent::Warning {
                        id: task.id,
                        message: "ブラウザのCookieを読み取れなかったため、Cookieなしで再試行します。ログインが必要な動画は失敗する場合があります。"
                            .to_string(),
                    });
                    continue;
                }
                if attempt >= max_attempts || is_fatal_error(&error) {
                    let _ = tx.send_blocking(DownloadEvent::Failed {
                        id: task.id,
                        url: compact_url(&task.url),
                        error: friendly_error(&error),
                    });
                    return;
                }
                if !wait_for_retry(retry_delay(&error), &cancel) {
                    let _ = tx.send_blocking(DownloadEvent::Cancelled { id: task.id });
                    return;
                }
            }
        }
    }
}

fn wait_for_retry(delay: Duration, cancel: &AtomicBool) -> bool {
    let deadline = Instant::now() + delay;
    while Instant::now() < deadline {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(Duration::from_millis(50).min(remaining));
    }
    !cancel.load(Ordering::SeqCst)
}

fn run_once(
    task: &DownloadTask,
    cancel: &AtomicBool,
    pid: &Arc<AtomicU32>,
    tx: &smol::channel::Sender<DownloadEvent>,
    finished: &Arc<AtomicBool>,
) -> RunOutcome {
    if cancel.load(Ordering::SeqCst) {
        return RunOutcome::Cancelled;
    }

    let destination = expand_path(&task.destination);
    if let Err(error) = std::fs::create_dir_all(&destination) {
        return RunOutcome::Failed(format!(
            "保存先を作成できません: {} ({error})",
            destination.display()
        ));
    }

    let Some(yt_dlp) = find_yt_dlp() else {
        return RunOutcome::Failed(
            "yt-dlpが見つかりません。アプリを再起動してツールの準備をやり直してください。"
                .to_string(),
        );
    };

    let converted = convert_template(&task.filename_template);
    let output = destination.join(converted).display().to_string();
    let format = format_spec(task);
    let download_url = yt_dlp_url(&task.url);

    let mut command = Command::new(yt_dlp);
    // 同梱の ffmpeg を使い、PATH 上の別バージョンへ依存しないようにする。
    if let Some(location) = ffmpeg_location() {
        command.arg("--ffmpeg-location").arg(location);
    }
    if let Some(deno) = deno_location() {
        apply_js_runtime_args(&mut command, &deno);
    }
    if let Some(browser) = &task.cookies_from_browser {
        command.arg("--cookies-from-browser").arg(browser);
    }
    apply_single_item_args(&mut command, task);
    apply_bilibili_chunk_args(&mut command, &task.url);
    apply_overwrite_args(&mut command, task);
    command
        .arg("--ignore-config")
        .arg("--newline")
        .arg("--no-color")
        .arg("--socket-timeout")
        .arg("20")
        .arg("--output-na-placeholder")
        .arg("")
        .arg("--progress-delta")
        .arg("0.5")
        .arg("--progress-template")
        .arg("download:TMD_PROGRESS|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.eta)s|%(progress.tmpfilename)s")
        .arg("--print")
        .arg("after_move:TMD_METADATA:%(.{title,thumbnail,filepath,height})j")
        .arg("--no-quiet");

    apply_container_args(
        &mut command,
        task.quality,
        task.audio,
        task.container,
        task.video_codec,
        &task.video_codec_priority,
        task.audio_container,
        task.audio_codec,
        &task.audio_codec_priority,
    );

    command
        .arg("-f")
        .arg(format)
        .arg("-o")
        .arg(output)
        .arg(download_url.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    configure_process_group(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return RunOutcome::Failed(format!("yt-dlpを起動できません: {error}"));
        }
    };
    pid.store(child.id(), Ordering::SeqCst);
    if cancel.load(Ordering::SeqCst) {
        reap_cancelled_child(child, pid, finished);
        return RunOutcome::Cancelled;
    }
    let started = Instant::now();
    let last_activity = Arc::new(AtomicU64::new(0));
    let timed_out = Arc::new(AtomicBool::new(false));
    let watchdog_pid = pid.clone();
    let watchdog_target = child.id();
    let watchdog_activity = last_activity.clone();
    let watchdog_timed_out = timed_out.clone();
    let watchdog_finished = finished.clone();
    let watchdog_done = Arc::new(AtomicBool::new(false));
    let reader_watchdog_done = watchdog_done.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(500));
            if reader_watchdog_done.load(Ordering::SeqCst)
                || watchdog_pid.load(Ordering::SeqCst) != watchdog_target
            {
                return;
            }
            let idle = started
                .elapsed()
                .as_millis()
                .saturating_sub(u128::from(watchdog_activity.load(Ordering::Relaxed)));
            if idle >= IDLE_TIMEOUT.as_millis() {
                watchdog_timed_out.store(true, Ordering::SeqCst);
                terminate_process_group(watchdog_target, watchdog_finished);
                return;
            }
        }
    });

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let stderr_errors = errors.clone();
    let stderr_activity = last_activity.clone();
    let stderr_tx = tx.clone();
    let (stderr_done_tx, stderr_done_rx) = mpsc::channel();
    let stderr_receiver = stderr.map(|stderr| {
        let task_id = task.id;
        let done_tx = stderr_done_tx.clone();
        thread::spawn(move || {
            let mut warned = HashSet::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                stderr_activity.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                if line.contains("ERROR:")
                    && let Ok(mut errors) = stderr_errors.lock()
                {
                    stderr_activity.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                    errors.push(line.trim().to_string());
                }
                let trimmed = line.trim();
                if trimmed.contains("WARNING:") && warned.insert(trimmed.to_string()) {
                    stderr_activity.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                    let _ = stderr_tx.send_blocking(DownloadEvent::Warning {
                        id: task_id,
                        message: trimmed.to_string(),
                    });
                }
            }
            let _ = done_tx.send(());
        });
        stderr_done_rx
    });

    let (stdout_done_tx, stdout_done_rx) = mpsc::channel();
    let stdout_receiver = stdout.map(|stdout| {
        let stdout_tx = tx.clone();
        let stdout_activity = last_activity.clone();
        let task_id = task.id;
        let done_tx = stdout_done_tx.clone();
        thread::spawn(move || {
            let mut paths = Vec::new();
            let mut actual_height: Option<u32> = None;
            let mut metadata_sent = false;
            let mut last_percent = -1.0_f32;
            let mut last_update = Instant::now();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                stdout_activity.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                let line = line.trim();
                if let Some(mut metadata) = parse_metadata_line(line) {
                    stdout_activity.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                    if let Some(path) = output_path_value(metadata.filepath.take()) {
                        paths.push(path);
                    }
                    if let Some(height) = actual_height_value(metadata.height.as_ref()) {
                        actual_height = Some(height);
                    }
                    let title = metadata_value(metadata.title.as_deref());
                    let thumbnail_url = metadata_value(metadata.thumbnail.as_deref());
                    if !metadata_sent && (title.is_some() || thumbnail_url.is_some()) {
                        metadata_sent = true;
                        let _ = stdout_tx.send_blocking(DownloadEvent::Metadata {
                            id: task_id,
                            title,
                            thumbnail_url,
                        });
                    }
                    continue;
                }
                let Some(progress) = parse_progress(line) else {
                    continue;
                };
                let percent = progress.percent();
                if percent < 100.0
                    && (percent - last_percent).abs() < 0.5
                    && last_update.elapsed() < Duration::from_millis(500)
                {
                    continue;
                }
                last_percent = percent;
                last_update = Instant::now();
                let _ = stdout_tx.send_blocking(DownloadEvent::Progress {
                    id: task_id,
                    percent,
                    downloaded: format_bytes(progress.downloaded),
                    total: if progress.total > 0.0 {
                        format_bytes(progress.total)
                    } else {
                        "—".to_string()
                    },
                    eta: progress.eta.map(format_eta),
                    partial_path: progress.partial_path,
                });
            }
            let _ = done_tx.send((paths, actual_height));
        });
        stdout_done_rx
    });

    let status = loop {
        if cancel.load(Ordering::SeqCst) || timed_out.load(Ordering::SeqCst) {
            let target = pid.load(Ordering::SeqCst);
            terminate_process_group(target, finished.clone());
            match wait_for_child_exit(child, pid, finished, Duration::ZERO) {
                Some(status) => break status,
                None => {
                    watchdog_done.store(true, Ordering::SeqCst);
                    pid.store(0, Ordering::SeqCst);
                    return if cancel.load(Ordering::SeqCst) {
                        RunOutcome::Cancelled
                    } else {
                        RunOutcome::Failed(format!(
                            "yt-dlpが{}秒間{}しました。ネットワークまたは認証設定を確認してください。",
                            IDLE_TIMEOUT.as_secs(),
                            IDLE_TIMEOUT_MESSAGE
                        ))
                    };
                }
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                watchdog_done.store(true, Ordering::SeqCst);
                pid.store(0, Ordering::SeqCst);
                return RunOutcome::Failed(format!("yt-dlp の終了待ちに失敗しました: {error}"));
            }
        }
        thread::sleep(Duration::from_millis(100));
    };
    let stderr_finished = match stderr_receiver {
        Some(receiver) => {
            receive_output_with_timeout(receiver, pid.load(Ordering::SeqCst), finished).is_some()
        }
        None => true,
    };
    let (paths, actual_height) = match stdout_receiver {
        Some(receiver) => {
            match receive_output_with_timeout(receiver, pid.load(Ordering::SeqCst), finished) {
                Some(result) => result,
                None => {
                    watchdog_done.store(true, Ordering::SeqCst);
                    pid.store(0, Ordering::SeqCst);
                    return RunOutcome::Failed("yt-dlp の出力処理を完了できませんでした。".into());
                }
            }
        }
        None => (Vec::new(), None),
    };
    watchdog_done.store(true, Ordering::SeqCst);
    pid.store(0, Ordering::SeqCst);
    if !stderr_finished {
        return RunOutcome::Failed("yt-dlp の出力処理を完了できませんでした。".into());
    }

    if cancel.load(Ordering::SeqCst) {
        return RunOutcome::Cancelled;
    }
    if timed_out.load(Ordering::SeqCst) {
        return RunOutcome::Failed(format!(
            "yt-dlpが{}秒間{}しました。ネットワークまたは認証設定を確認してください。",
            IDLE_TIMEOUT.as_secs(),
            IDLE_TIMEOUT_MESSAGE
        ));
    }

    let error_text = errors
        .lock()
        .ok()
        .and_then(|errors| errors.last().cloned())
        .unwrap_or_default();

    match status {
        status if status.success() => {
            let output_path = match paths.as_slice() {
                [path] => Some(path.clone()),
                _ => None,
            };
            let size = output_size(&paths);
            RunOutcome::Success {
                path: output_path,
                size,
                height: actual_height,
            }
        }
        status => {
            if error_text.is_empty() {
                RunOutcome::Failed(format!(
                    "yt-dlpが終了コード {} で終了しました",
                    status.code().unwrap_or(-1)
                ))
            } else {
                RunOutcome::Failed(error_text)
            }
        }
    }
}

/// 保存先に同じ動画IDのファイルがある場合、そのパスと表示用メタデータを返す。
///
/// IDはyt-dlpのメタデータ取得で確認する。プレイリストやチャンネルのように
/// 複数件へ展開されるURLは対象外とし、通常どおりダウンロードする。
fn already_downloaded_path(
    task: &DownloadTask,
    pid: &Arc<AtomicU32>,
    tx: &smol::channel::Sender<DownloadEvent>,
    cancel: &AtomicBool,
    finished: &Arc<AtomicBool>,
) -> Option<ExistingDownload> {
    let destination = expand_path(&task.destination);
    if !destination.is_dir() {
        return None;
    }

    let yt_dlp = find_yt_dlp()?;
    let entries = fetch_video_metadata(task, &yt_dlp, pid, tx, cancel, finished)?;
    let [entry] = entries.as_slice() else {
        return None;
    };
    let id = metadata_value(entry.id.as_deref())?;
    let path = find_file_with_id(&destination, &id)?;

    Some(ExistingDownload {
        height: probe_actual_height(&path),
        path: path.display().to_string(),
        title: metadata_value(entry.title.as_deref()),
        thumbnail_url: metadata_value(entry.thumbnail.as_deref()),
    })
}

/// ダウンロード対象のメタデータを、プレイリスト展開を抑えて最大2件取得する。
///
/// 2件以上返った場合は複数件のURLとみなし、ダウンロード済み判定には使わない。
fn fetch_video_metadata(
    task: &DownloadTask,
    yt_dlp: &Path,
    pid: &Arc<AtomicU32>,
    tx: &smol::channel::Sender<DownloadEvent>,
    cancel: &AtomicBool,
    finished: &Arc<AtomicBool>,
) -> Option<Vec<PrintedMetadata>> {
    let mut command = Command::new(yt_dlp);
    if let Some(deno) = deno_location() {
        apply_js_runtime_args(&mut command, &deno);
    }
    if let Some(browser) = &task.cookies_from_browser {
        command.arg("--cookies-from-browser").arg(browser);
    }
    if single_video_only(task) {
        command.arg("--no-playlist");
    }
    let probe_url = yt_dlp_url(&task.url);

    configure_process_group(&mut command);
    let child = command
        .arg("--ignore-config")
        .arg("--no-warnings")
        .arg("--no-color")
        .arg("--no-progress")
        .arg("--skip-download")
        .arg("--flat-playlist")
        .arg("--playlist-items")
        .arg(playlist_items_arg(task))
        .arg("--socket-timeout")
        .arg("20")
        .arg("--output-na-placeholder")
        .arg("")
        .arg("--print")
        .arg("video:%(.{id,title,thumbnail})j")
        .arg(probe_url.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    pid.store(child.id(), Ordering::SeqCst);
    if cancel.load(Ordering::SeqCst) {
        terminate_process_group(child.id(), finished.clone());
        let _ = wait_for_child_output(child, pid, finished, Duration::ZERO);
        return None;
    }
    let watchdog_pid = pid.clone();
    let watchdog_target = child.id();
    let watchdog_finished = finished.clone();
    let watchdog_done = Arc::new(AtomicBool::new(false));
    let probe_watchdog_done = watchdog_done.clone();
    thread::spawn(move || {
        let deadline = Instant::now() + PROBE_TIMEOUT;
        while Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
            if probe_watchdog_done.load(Ordering::SeqCst)
                || watchdog_pid.load(Ordering::SeqCst) != watchdog_target
                || watchdog_finished.load(Ordering::SeqCst)
            {
                return;
            }
        }
        terminate_process_group(watchdog_target, watchdog_finished);
    });
    let output =
        wait_for_child_output(child, pid, finished, PROBE_TIMEOUT + Duration::from_secs(5));
    watchdog_done.store(true, Ordering::SeqCst);

    let output = output?;
    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let (entries, invalid_lines) = parse_probe_metadata(&stdout);
    if invalid_lines > 0 {
        let _ = tx.send_blocking(DownloadEvent::Warning {
            id: task.id,
            message: format!(
                "yt-dlpのメタデータ{invalid_lines}行を解析できませんでした。有効な行だけを確認します。"
            ),
        });
    }
    Some(entries)
}

fn parse_probe_metadata(stdout: &str) -> (Vec<PrintedMetadata>, usize) {
    let mut entries = Vec::new();
    let mut invalid_lines = 0;
    for line in stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        match serde_json::from_str(line) {
            Ok(entry) => entries.push(entry),
            Err(_) => invalid_lines += 1,
        }
    }
    (entries, invalid_lines)
}

fn parse_metadata_line(line: &str) -> Option<PrintedMetadata> {
    serde_json::from_str(line.strip_prefix("TMD_METADATA:")?).ok()
}

fn metadata_value(value: Option<&str>) -> Option<String> {
    crate::domain::download::nonempty_metadata(value).map(str::to_string)
}

/// yt-dlp が出力する実際の高さを取り出す。数値以外や不正な値は None。
fn actual_height_value(value: Option<&serde_json::Value>) -> Option<u32> {
    let value = value?;
    let height = value
        .as_u64()
        .and_then(|height| u32::try_from(height).ok())
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()));
    height.filter(|height| *height > 0)
}

/// 実ファイルの映像ストリームの高さを ffprobe で確認する。
///
/// ファイル名の表記はズレている場合があるため、スキップ行の実際の画質にはこちらを使う。
/// ffprobe が無い場合や失敗した場合は None を返し、ファイル名からの推定にフォールバックする。
fn probe_actual_height(path: &Path) -> Option<u32> {
    let ffprobe = ToolPaths::from_env().ffprobe();
    if !ffprobe.is_file() {
        return None;
    }
    let mut child = Command::new(ffprobe)
        .arg("-v")
        .arg("error")
        .arg("-select_streams")
        .arg("v:0")
        .arg("-show_entries")
        .arg("stream=height")
        .arg("-of")
        .arg("json")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + FILE_PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
    let mut stdout = String::new();
    child.stdout.take()?.read_to_string(&mut stdout).ok()?;
    height_from_ffprobe_output(&stdout)
}

fn height_from_ffprobe_output(stdout: &str) -> Option<u32> {
    let value: serde_json::Value = serde_json::from_str(stdout).ok()?;
    let height = value.get("streams")?.as_array()?.first()?.get("height")?;
    actual_height_value(Some(height))
}
fn output_path_value(value: Option<String>) -> Option<String> {
    value.filter(|path| !path.is_empty() && path != "NA")
}

fn find_file_with_id(directory: &Path, id: &str) -> Option<PathBuf> {
    list_media_files(directory)
        .into_iter()
        .find(|(_, name, _)| file_name_has_id(name, id))
        .map(|(path, _, _)| path)
}

/// フォルダ直下のメディアファイル一覧を取得する。
///
/// 対象外ファイルと中身の無いファイルを除き、パス・ファイル名・文字列表現のサイズを返す。
/// スキップ判定ではIDの数だけフォルダを走査せず、この一覧を共有して使う。
fn list_media_files(directory: &Path) -> Vec<(PathBuf, String, String)> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let metadata = path.metadata().ok()?;
            if !metadata.is_file() || metadata.len() == 0 {
                return None;
            }
            let name = path.file_name()?.to_str()?.to_string();
            if is_download_artifact(&name) {
                return None;
            }
            Some((path, name, format_bytes(metadata.len() as f64)))
        })
        .collect()
}

type MediaListing = Vec<(PathBuf, String, String)>;
type ListingCache = HashMap<PathBuf, Arc<MediaListing>>;

/// URLから抽出したIDで、保存先フォルダ内の既存ファイルを並列に探す。
///
/// 大量に繰り返されるフォルダ走査を、保存先ごとの一覧取得にまとめる。
/// 並列数はCPUコア数に対して控えめな値を受け取る。
fn find_existing_files(targets: &[(u64, String, String)], parallelism: usize) -> Vec<ExistingFile> {
    let prepared: Vec<(u64, String, PathBuf)> = targets
        .iter()
        .filter_map(|(id, url, destination)| {
            let video_id = Site::video_id_from_url(url)?;
            Some((*id, video_id, expand_path(destination)))
        })
        .collect();
    if prepared.is_empty() {
        return Vec::new();
    }
    if prepared.len() == 1 || parallelism <= 1 {
        return collect_existing(&prepared);
    }

    let workers = parallelism.min(prepared.len());
    let index = Arc::new(AtomicU64::new(0));
    let prepared = Arc::new(prepared);
    let cache: Arc<Mutex<ListingCache>> = Arc::new(Mutex::new(HashMap::new()));
    let (result_tx, result_rx) = mpsc::channel::<Vec<ExistingFile>>();
    let mut handles = Vec::new();
    for _ in 0..workers {
        let prepared = prepared.clone();
        let index = index.clone();
        let cache = cache.clone();
        let result_tx = result_tx.clone();
        handles.push(thread::spawn(move || {
            let mut found = Vec::new();
            let mut local: ListingCache = HashMap::new();
            loop {
                let position = index.fetch_add(1, Ordering::SeqCst) as usize;
                if position >= prepared.len() {
                    break;
                }
                let (id, video_id, destination) = &prepared[position];
                let listing = listing_for(destination, &cache, &mut local);
                if let Some((path, name, size)) = listing
                    .iter()
                    .find(|(_, name, _)| file_name_has_id(name, video_id))
                {
                    found.push(existing_file(*id, path, name, size));
                }
            }
            let _ = result_tx.send(found);
        }));
    }
    drop(result_tx);
    let mut results = Vec::new();
    for handle in handles {
        if let Err(error) = handle.join() {
            eprintln!("保存先フォルダの走査でエラーが発生しました: {error:?}");
        }
    }
    while let Ok(mut found) = result_rx.try_recv() {
        results.append(&mut found);
    }
    results
}

fn collect_existing(prepared: &[(u64, String, PathBuf)]) -> Vec<ExistingFile> {
    let mut listings: ListingCache = HashMap::new();
    let mut results = Vec::new();
    for (id, video_id, destination) in prepared {
        let listing = listings
            .entry(destination.clone())
            .or_insert_with(|| Arc::new(list_media_files(destination)));
        if let Some((path, name, size)) = listing
            .iter()
            .find(|(_, name, _)| file_name_has_id(name, video_id))
        {
            results.push(existing_file(*id, path, name, size));
        }
    }
    results
}

fn listing_for(
    destination: &Path,
    cache: &Arc<Mutex<ListingCache>>,
    local: &mut ListingCache,
) -> Arc<MediaListing> {
    if let Some(listing) = local.get(destination) {
        return listing.clone();
    }
    if let Ok(guard) = cache.lock()
        && let Some(listing) = guard.get(destination)
    {
        let listing = listing.clone();
        local.insert(destination.to_path_buf(), listing.clone());
        return listing;
    }
    let listing = Arc::new(list_media_files(destination));
    if let Ok(mut guard) = cache.lock() {
        guard.insert(destination.to_path_buf(), listing.clone());
    }
    local.insert(destination.to_path_buf(), listing.clone());
    listing
}

fn existing_file(id: u64, path: &Path, name: &str, size: &str) -> ExistingFile {
    ExistingFile {
        id,
        path: path.display().to_string(),
        title: Path::new(name)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned()),
        size: Some(size.to_string()),
        height: probe_actual_height(path),
    }
}

/// ダウンロード途中の一時ファイルと、動画に付随するファイルは対象外とする。
fn is_download_artifact(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains(".part")
        || name.ends_with(".ytdl")
        || name.contains(".temp")
        || [
            ".description",
            ".json",
            ".jpg",
            ".jpeg",
            ".png",
            ".webp",
            ".vtt",
            ".srt",
            ".ass",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

/// ファイル名にIDが独立した語として含まれるか。
///
/// タイトルや日付の一部に同じ文字列が含まれるだけのファイルを拾わないよう、
/// IDの前後が英数字以外であることを確認する。
fn file_name_has_id(name: &str, id: &str) -> bool {
    if id.is_empty() {
        return false;
    }

    let mut search_from = 0;
    while let Some(offset) = name[search_from..].find(id) {
        let start = search_from + offset;
        let end = start + id.len();
        let before = name[..start].chars().next_back();
        let after = name[end..].chars().next();
        let bounded_before = before.is_none_or(|ch| !ch.is_alphanumeric());
        let bounded_after = after.is_none_or(|ch| !ch.is_alphanumeric());
        if bounded_before && bounded_after {
            return true;
        }
        search_from = end;
    }

    false
}

struct Progress {
    downloaded: f64,
    total: f64,
    eta: Option<f64>,
    /// yt-dlp が書き込み中の部分ファイル。不明な場合は None。
    partial_path: Option<String>,
}

impl Progress {
    fn percent(&self) -> f32 {
        if self.total > 0.0 {
            ((self.downloaded / self.total) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        }
    }
}

fn parse_progress(line: &str) -> Option<Progress> {
    let rest = line.trim().strip_prefix("TMD_PROGRESS|")?;
    // ファイル名に縦棒が含まれても壊れないよう、末尾の項目までを1つのフィールドとして扱う。
    let mut parts = rest.splitn(5, '|');
    let downloaded = parts.next().and_then(parse_number).unwrap_or(0.0);
    let total = parts.next().and_then(parse_number).unwrap_or(0.0);
    let estimate = parts.next().and_then(parse_number).unwrap_or(0.0);
    let eta = parts.next().and_then(parse_number).filter(|eta| *eta > 0.0);
    let partial_path = parts.next().and_then(parse_partial_path);
    let total = if total > 0.0 { total } else { estimate };
    Some(Progress {
        downloaded,
        total,
        eta,
        partial_path,
    })
}

fn parse_partial_path(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value == "NA" {
        None
    } else {
        Some(value.to_string())
    }
}

/// キャンセルしたダウンロードの部分ファイルを削除する。
fn discard_partial(path: &str) {
    let path = expand_path(path);
    remove_partial_file(&path);
    if let Some(text) = path.to_str()
        && let Some(base) = text.strip_suffix(".part")
    {
        remove_partial_file(Path::new(&format!("{base}.ytdl")));
        remove_partial_file(Path::new(&format!("{base}.temp")));
    }
}

/// 部分ファイルを削除する。存在しない場合は何もしない。
fn remove_partial_file(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            eprintln!(
                "部分ファイルを削除できませんでした ({}): {error}",
                path.display()
            );
        }
    }
}

/// yt-dlpは不明な数値を `NA` で出力するため、数値以外は0として扱う。
fn parse_number(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok()
}

fn format_bytes(value: f64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = value.max(0.0);
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn output_size(paths: &[String]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let mut total = 0u64;
    for path in paths {
        let metadata = std::fs::metadata(expand_path(path)).ok()?;
        total = total.checked_add(metadata.len())?;
    }
    Some(format_bytes(total as f64))
}

fn format_eta(seconds: f64) -> String {
    let total = seconds.round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("残り {hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("残り {minutes:02}:{seconds:02}")
    }
}

fn format_spec(task: &DownloadTask) -> String {
    if task.quality == Quality::AudioOnly {
        return match task.audio {
            AudioQuality::Kbps192 => "ba[abr<=192]/ba/b".to_string(),
            AudioQuality::Kbps128 => "ba[abr<=128]/ba/b".to_string(),
            _ => "ba/b".to_string(),
        };
    }

    let video = match task.quality {
        Quality::Best => "bv*".to_string(),
        Quality::P1080 => "bv*[height<=1080]".to_string(),
        Quality::P720 => "bv*[height<=720]".to_string(),
        Quality::P480 => "bv*[height<=480]".to_string(),
        Quality::AudioOnly => "ba".to_string(),
    };
    let audio = match task.audio {
        AudioQuality::Best => "+ba".to_string(),
        AudioQuality::Kbps192 => "+ba[abr<=192]".to_string(),
        AudioQuality::Kbps128 => "+ba[abr<=128]".to_string(),
        AudioQuality::Mute => String::new(),
    };

    if audio.is_empty() {
        format!("{video}/b")
    } else {
        format!("{video}{audio}/b")
    }
}

#[allow(clippy::too_many_arguments)]
fn format_sort(
    video_codec: VideoCodec,
    video_codec_priority: &[VideoCodec; 7],
    audio_codec: AudioCodec,
    audio_codec_priority: &[AudioCodec; 7],
) -> String {
    let mut parts = Vec::new();
    parts.push(format!("vcodec:{}", video_codec.label()));
    for codec in video_codec_priority {
        if *codec != video_codec {
            parts.push(format!("vcodec:{}", codec.label()));
        }
    }
    parts.push(format!("acodec:{}", audio_codec.label()));
    for codec in audio_codec_priority {
        if *codec != audio_codec {
            parts.push(format!("acodec:{}", codec.label()));
        }
    }
    parts.join(",")
}

/// 画質に応じて、出力コンテナの指定方法を切り替える。
///
/// `映像なし` は音声ファイルとして取り出すため、yt-dlpの音声変換を使う。
/// 音声用コンテナが非可逆形式のときは、選択した音質を変換後のビットレートへ引き継ぐ。
#[allow(clippy::too_many_arguments)]
fn apply_container_args(
    command: &mut Command,
    quality: Quality,
    audio: AudioQuality,
    container: Container,
    video_codec: VideoCodec,
    video_codec_priority: &[VideoCodec; 7],
    audio_container: Container,
    audio_codec: AudioCodec,
    audio_codec_priority: &[AudioCodec; 7],
) {
    let container_label = container.label().to_lowercase();
    if quality == Quality::AudioOnly {
        command
            .arg("-x")
            .arg("--audio-format")
            .arg(audio_container.label().to_lowercase());

        let audio_quality = match audio {
            AudioQuality::Best => Some("0"),
            AudioQuality::Kbps192 => Some("192K"),
            AudioQuality::Kbps128 => Some("128K"),
            AudioQuality::Mute => None,
        };
        let is_lossy = matches!(
            audio_container,
            Container::M4a | Container::Mp3 | Container::Opus
        );
        if let Some(audio_quality) = audio_quality.filter(|_| is_lossy) {
            command.arg("--audio-quality").arg(audio_quality);
        }
    } else {
        command
            .arg("--merge-output-format")
            .arg(&container_label)
            .arg("--remux-video")
            .arg(&container_label)
            .arg("--format-sort")
            .arg(format_sort(
                video_codec,
                video_codec_priority,
                audio_codec,
                audio_codec_priority,
            ));
    }
}

/// GUIアプリの PATH に依存せず、YouTubeのJS challenge解消に使うDenoを渡す。
fn apply_js_runtime_args(command: &mut Command, deno: &Path) {
    command
        .arg("--js-runtimes")
        .arg(format!("deno:{}", deno.display()));
}

fn convert_template(template: &str) -> String {
    let mut converted = template.to_string();
    for (custom, yt_dlp) in [
        ("uploadDate", "upload_date"),
        ("title", "title"),
        ("duration", "duration>%Hh%Mm%Ss"),
        ("width", "width"),
        ("height", "height"),
        ("vcodec", "vcodec"),
        ("fps", "fps"),
        ("acodec", "acodec"),
        ("abr", "abr"),
        ("id", "id"),
        ("ext", "ext"),
    ] {
        converted = converted.replace(&format!("${{{custom}}}"), &format!("%({yt_dlp})s"));
    }
    if !converted.contains("%(ext)s") {
        converted.push_str(".%(ext)s");
    }
    converted
}

/// アプリが管理する yt-dlp を最優先で使う。
///
/// `YT_DLP_PATH` は開発時の差し替え用として残す。管理下のバイナリが無い場合だけ
/// 従来の探索へフォールバックし、起動時の準備が完了していない状態でも動作を確認できる。
fn find_yt_dlp() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("YT_DLP_PATH") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }

    let managed = ToolPaths::from_env().yt_dlp();
    if managed.is_file() {
        return Some(managed);
    }

    let local = Path::new("bin").join("yt-dlp");
    if local.is_file() {
        return Some(local);
    }

    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join("yt-dlp");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    for candidate in ["/opt/homebrew/bin/yt-dlp", "/usr/local/bin/yt-dlp"] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// 再生リストに含まれる動画IDを yt-dlp で取得し、動画URLへ変換する。
///
/// ブラウザCookieを渡すと、ログインが必要な再生リストも取得できる。
pub(crate) fn load_playlist_video_urls(
    url: &str,
    cookies_from_browser: Option<&str>,
) -> Result<Vec<String>, String> {
    let yt_dlp = find_yt_dlp().ok_or_else(|| {
        "yt-dlpが見つかりません。アプリを再起動してツールの準備をやり直してください。".to_string()
    })?;
    let mut command = Command::new(yt_dlp);
    if let Some(deno) = deno_location() {
        apply_js_runtime_args(&mut command, &deno);
    }
    let browser = env_cookies_from_browser().or_else(|| {
        cookies_from_browser
            .map(str::trim)
            .filter(|b| !b.is_empty())
            .map(str::to_string)
    });
    if let Some(browser) = browser {
        command.arg("--cookies-from-browser").arg(browser);
    }
    configure_process_group(&mut command);
    let child = command
        .arg("--ignore-config")
        .arg("--no-warnings")
        .arg("--no-color")
        .arg("--no-progress")
        .arg("--skip-download")
        .arg("--flat-playlist")
        .arg("--socket-timeout")
        .arg("20")
        .arg("--output-na-placeholder")
        .arg("")
        .arg("--print")
        .arg("%(id)s")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("yt-dlpを起動できませんでした: {error}"))?;

    let pid = Arc::new(AtomicU32::new(child.id()));
    let finished = Arc::new(AtomicBool::new(false));
    let output = wait_for_child_output(child, &pid, &finished, PROBE_TIMEOUT)
        .ok_or_else(|| "yt-dlpで再生リストを取得する処理がタイムアウトしました。".to_string())?;
    if !output.status.success() {
        return Err(
            "yt-dlpで再生リストを取得できませんでした。非公開・メンバー限定の場合は、設定画面の「ブラウザのCookie」でログイン済みブラウザを選んでください。"
                .to_string(),
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut seen = HashSet::new();
    let mut urls = Vec::new();
    for id in stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if id.len() == 11
            && id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
            && seen.insert(id.to_string())
        {
            urls.push(format!("https://www.youtube.com/watch?v={id}"));
        }
    }
    if urls.is_empty() {
        return Err(
            "yt-dlpで再生リストから動画を取得できませんでした。非公開・メンバー限定の可能性があります。"
                .to_string(),
        );
    }
    Ok(urls)
}

/// yt-dlp へ `--ffmpeg-location` で渡す、管理下の ffmpeg ディレクトリ。
fn ffmpeg_location() -> Option<PathBuf> {
    let paths = ToolPaths::from_env();
    (paths.ffmpeg().is_file() && paths.ffprobe().is_file()).then(|| paths.ffmpeg_dir())
}

/// 管理下の Deno を最優先で探す。開発時は PATH や既存のインストール先も利用する。
fn deno_location() -> Option<PathBuf> {
    let managed = ToolPaths::from_env().deno();
    if is_executable_file(&managed) {
        return Some(managed);
    }

    let executable = if cfg!(windows) { "deno.exe" } else { "deno" };
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(executable);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }

    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let candidate = PathBuf::from(home).join(".deno/bin").join(executable);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }

    ["/opt/homebrew/bin", "/usr/local/bin"]
        .into_iter()
        .map(|directory| PathBuf::from(directory).join(executable))
        .find(|candidate| is_executable_file(candidate))
}

/// ブラウザCookieの読み取りに失敗したエラーか。
fn is_cookies_extraction_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("cookie database")
        || error.contains("cookies database")
        || error.contains("cookies.binarycookies")
        || (error.contains("cookies") && error.contains("operation not permitted"))
}

/// 再試行しても改善しないエラー。
fn is_fatal_error(error: &str) -> bool {
    [
        "Sign in to confirm",
        "Video unavailable",
        "This video is not available",
        "Private video",
        "members-only",
        "Requested format is not available",
        "Unsupported URL",
    ]
    .iter()
    .any(|needle| error.contains(needle))
}

/// レート制限は待機時間を長めにして、設定された回数まで再試行する。
fn retry_delay(error: &str) -> Duration {
    if error.contains("429") || error.contains("Too Many Requests") {
        Duration::from_secs(15)
    } else {
        Duration::from_secs(2)
    }
}

fn friendly_error(error: &str) -> String {
    if error.contains("Sign in to confirm") || error.contains("not a bot") {
        format!(
            "{error}\nYouTubeの認証が必要です。設定画面の「ブラウザのCookie」でログイン済みのブラウザを選ぶか、環境変数 YT_DLP_COOKIES_FROM_BROWSER（例: chrome / safari）を設定してください。"
        )
    } else if is_cookies_extraction_error(error) {
        format!(
            "{error}\nブラウザのCookieを読み取れませんでした。アプリにFull Disk Accessを許可するか、設定画面の「ブラウザのCookie」を見直してください。"
        )
    } else if error.contains("429") || error.contains("Too Many Requests") {
        format!("{error}\nYouTubeのレート制限です。時間をおいて再試行してください。")
    } else {
        error.to_string()
    }
}

pub(crate) struct OsCompletionReporter {
    settings: Arc<dyn SettingsStore>,
    resources: Arc<dyn AppResources>,
}

impl OsCompletionReporter {
    pub(crate) fn new(settings: Arc<dyn SettingsStore>, resources: Arc<dyn AppResources>) -> Self {
        Self {
            settings,
            resources,
        }
    }
}

impl CompletionReporter for OsCompletionReporter {
    fn report(&self, feedback: Option<TerminalFeedback>) {
        let Some(feedback) = feedback else {
            return;
        };
        let settings = self.settings.clone();
        let resources = self.resources.clone();
        thread::spawn(move || {
            report_terminal_feedback(feedback, &*settings, &*resources);
        });
    }
}

fn report_terminal_feedback(
    feedback: TerminalFeedback,
    settings_store: &dyn SettingsStore,
    resources: &dyn AppResources,
) {
    let settings = settings_store.load();

    if settings.notify_on_complete
        && let Some(message) = feedback.notification
    {
        let script = format!(
            "display notification \"{}\" with title \"{APP_NAME}\"",
            escape_applescript(&message)
        );
        let _ = Command::new("osascript").arg("-e").arg(script).spawn();
    }

    if settings.play_sound {
        let kind = if feedback.success { "success" } else { "error" };
        let (selected, random, folder) = if feedback.success {
            (
                settings.success_sound.as_deref(),
                settings.success_random,
                settings.success_sound_folder.as_deref(),
            )
        } else {
            (
                settings.error_sound.as_deref(),
                settings.error_random,
                settings.error_sound_folder.as_deref(),
            )
        };
        let options = resources.scan_sounds(kind, folder);
        // 同梱サンプルをフォールバックとする。選択中のファイルが見つからない場合や
        // ランダム対象のユーザーサウンドが無い場合は、先頭のサンプルを再生する。
        let sample = options
            .iter()
            .find(|option| option.id.starts_with("bundled:"))
            .or_else(|| options.first());
        let sound = if random {
            let user_options: Vec<_> = options
                .iter()
                .filter(|option| !option.id.starts_with("bundled:"))
                .collect();
            if user_options.is_empty() {
                sample.map(|option| option.path.clone())
            } else {
                let index = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.subsec_nanos() as usize % user_options.len())
                    .unwrap_or(0);
                Some(user_options[index].path.clone())
            }
        } else {
            selected
                .and_then(|id| options.iter().find(|option| option.id == id))
                .or(sample)
                .map(|option| option.path.clone())
        };
        if let Some(path) = sound {
            let _ = resources.play_sound(&path);
        }
    }
}

fn escape_applescript(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::download::{
        DEFAULT_AUDIO_CODEC_PRIORITY, DEFAULT_VIDEO_CODEC, DEFAULT_VIDEO_CODEC_PRIORITY,
    };

    use crate::application::download::engine::terminal_feedback;

    fn task() -> DownloadTask {
        DownloadTask {
            id: 1,
            url: "https://example.com/video".into(),
            quality: Quality::P1080,
            audio: AudioQuality::Best,
            container: Container::Mkv,
            video_codec: DEFAULT_VIDEO_CODEC,
            video_codec_priority: DEFAULT_VIDEO_CODEC_PRIORITY,
            audio_container: Container::M4a,
            audio_codec: AudioCodec::Aac,
            audio_codec_priority: DEFAULT_AUDIO_CODEC_PRIORITY,
            destination: "/tmp".into(),
            filename_template: "${uploadDate}_${title}.${ext}".into(),
            cookies_from_browser: None,
            retries: 1,
            single_item: false,
            force: false,
        }
    }

    #[test]
    fn skipped_items_use_success_completion_feedback() {
        let feedback = terminal_feedback(&DownloadEvent::Skipped {
            id: 1,
            path: "/tmp/video.mp4".into(),
            title: None,
            thumbnail_url: None,
            size: None,
            height: None,
        })
        .expect("skipped items are terminal");

        assert!(feedback.success);
        assert_eq!(feedback.notification, None);
    }

    #[test]
    fn completed_and_failed_items_keep_their_completion_feedback() {
        let completed = terminal_feedback(&DownloadEvent::Completed {
            id: 1,
            url: "https://example.com/video".into(),
            path: Some("/tmp/video.mp4".into()),
            size: None,
            height: Some(1080),
        })
        .expect("completed items are terminal");
        assert!(completed.success);
        assert_eq!(
            completed.notification.as_deref(),
            Some("ダウンロード完了: https://example.com/video")
        );

        let failed = terminal_feedback(&DownloadEvent::Failed {
            id: 2,
            url: "https://example.com/other".into(),
            error: "failed".into(),
        })
        .expect("failed items are terminal");
        assert!(!failed.success);
        assert_eq!(
            failed.notification.as_deref(),
            Some("ダウンロード失敗: https://example.com/other")
        );
    }

    #[test]
    fn non_terminal_events_do_not_report_completion_feedback() {
        let events = [
            DownloadEvent::Progress {
                id: 1,
                percent: 50.0,
                downloaded: "1 MB".into(),
                total: "2 MB".into(),
                eta: Some("10".into()),
                partial_path: None,
            },
            DownloadEvent::Warning {
                id: 1,
                message: "warning".into(),
            },
            DownloadEvent::Metadata {
                id: 1,
                title: Some("title".into()),
                thumbnail_url: None,
            },
            DownloadEvent::Cancelled { id: 1 },
        ];

        assert!(
            events
                .iter()
                .all(|event| terminal_feedback(event).is_none())
        );
    }

    #[test]
    fn converts_custom_template_to_yt_dlp_fields() {
        assert_eq!(
            convert_template("${uploadDate}_${title} [${duration}].${ext}"),
            "%(upload_date)s_%(title)s [%(duration>%Hh%Mm%Ss)s].%(ext)s"
        );
        assert_eq!(convert_template("${title}"), "%(title)s.%(ext)s");
    }

    #[cfg(unix)]
    #[test]
    fn formats_negative_process_group_target() {
        assert_eq!(process_group_target(123), "-123");
    }

    #[cfg(unix)]
    #[test]
    fn terminates_the_whole_process_group() {
        use std::process::Stdio;
        use std::sync::mpsc;

        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "sleep 30 & wait"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        configure_process_group(&mut command);
        let mut child = command.spawn().expect("spawn process group");
        let pid = child.id();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(child.wait());
        });

        terminate_process_group(pid, Arc::new(AtomicBool::new(false)));
        let status = receiver.recv_timeout(Duration::from_secs(3));
        if status.is_err() {
            signal_process_group(pid, "-KILL");
        }
        assert!(status.expect("process group terminated").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn metadata_output_wait_is_bounded_when_a_descendant_keeps_the_pipe_open() {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "sleep 30 &"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        configure_process_group(&mut command);
        let child = command.spawn().expect("spawn metadata probe");
        let target = child.id();
        let pid = Arc::new(AtomicU32::new(target));
        let finished = Arc::new(AtomicBool::new(false));
        let started = Instant::now();

        let output = wait_for_child_output(child, &pid, &finished, Duration::from_millis(100));

        signal_process_group(target, "-KILL");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(output.is_some());
        assert_eq!(pid.load(Ordering::SeqCst), 0);
    }

    #[cfg(unix)]
    #[test]
    fn cancelled_child_reaping_is_bounded_when_a_descendant_keeps_pipes_open() {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "sleep 30 &"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_process_group(&mut command);
        let child = command.spawn().expect("spawn cancelled download");
        let target = child.id();
        let pid = Arc::new(AtomicU32::new(target));
        let finished = Arc::new(AtomicBool::new(false));
        let started = Instant::now();

        reap_cancelled_child(child, &pid, &finished);

        signal_process_group(target, "-KILL");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(pid.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn retry_wait_stops_when_cancelled() {
        let cancel = AtomicBool::new(true);
        assert!(!wait_for_retry(Duration::from_secs(1), &cancel));

        let cancel = AtomicBool::new(false);
        assert!(wait_for_retry(Duration::ZERO, &cancel));
    }

    #[test]
    fn builds_format_selector() {
        let mut task = task();
        assert_eq!(format_spec(&task), "bv*[height<=1080]+ba/b");

        task.quality = Quality::AudioOnly;
        assert_eq!(format_spec(&task), "ba/b");

        task.quality = Quality::P720;
        task.audio = AudioQuality::Mute;
        assert_eq!(format_spec(&task), "bv*[height<=720]/b");
    }

    #[test]
    fn forced_redownloads_overwrite_existing_files() {
        fn args(command: &Command) -> Vec<String> {
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        }

        let mut task = task();
        let mut command = Command::new("yt-dlp");
        apply_overwrite_args(&mut command, &task);
        assert_eq!(args(&command), vec!["--no-overwrites"]);

        task.force = true;
        let mut command = Command::new("yt-dlp");
        apply_overwrite_args(&mut command, &task);
        assert_eq!(args(&command), vec!["--force-overwrites"]);
    }

    #[test]
    fn builds_container_options_for_audio_and_video() {
        fn args(command: &Command) -> Vec<String> {
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        }

        let mut command = Command::new("yt-dlp");
        apply_container_args(
            &mut command,
            Quality::AudioOnly,
            AudioQuality::Best,
            Container::M4a,
            DEFAULT_VIDEO_CODEC,
            &DEFAULT_VIDEO_CODEC_PRIORITY,
            Container::M4a,
            AudioCodec::Aac,
            &DEFAULT_AUDIO_CODEC_PRIORITY,
        );
        assert_eq!(
            args(&command),
            vec!["-x", "--audio-format", "m4a", "--audio-quality", "0"]
        );

        let mut command = Command::new("yt-dlp");
        apply_container_args(
            &mut command,
            Quality::AudioOnly,
            AudioQuality::Kbps128,
            Container::Flac,
            DEFAULT_VIDEO_CODEC,
            &DEFAULT_VIDEO_CODEC_PRIORITY,
            Container::Flac,
            AudioCodec::Flac,
            &DEFAULT_AUDIO_CODEC_PRIORITY,
        );
        assert_eq!(args(&command), vec!["-x", "--audio-format", "flac"]);

        let mut command = Command::new("yt-dlp");
        apply_container_args(
            &mut command,
            Quality::P1080,
            AudioQuality::Best,
            Container::Webm,
            DEFAULT_VIDEO_CODEC,
            &DEFAULT_VIDEO_CODEC_PRIORITY,
            Container::M4a,
            AudioCodec::Aac,
            &DEFAULT_AUDIO_CODEC_PRIORITY,
        );
        assert_eq!(
            args(&command),
            vec![
                "--merge-output-format",
                "webm",
                "--remux-video",
                "webm",
                "--format-sort",
                "vcodec:h264,vcodec:h265,vcodec:vp8,vcodec:vp9,vcodec:av1,vcodec:theora,vcodec:mpeg4,acodec:aac,acodec:mp3,acodec:opus,acodec:vorbis,acodec:flac,acodec:alac,acodec:ac3"
            ]
        );
    }

    #[test]
    fn passes_the_managed_deno_path_to_yt_dlp() {
        fn args(command: &Command) -> Vec<String> {
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        }

        let mut command = Command::new("yt-dlp");
        apply_js_runtime_args(&mut command, Path::new("/managed tools/deno"));
        assert_eq!(
            args(&command),
            vec!["--js-runtimes", "deno:/managed tools/deno"]
        );
    }

    #[test]
    fn yt_dlp_receives_a_normalized_bilibili_url() {
        let mut task = task();
        task.url = "https://www.bilibili.com/ja/video/BV1xx411c7mD?spm_id_from=333.1007".into();
        assert_eq!(
            yt_dlp_url(&task.url),
            "https://www.bilibili.com/video/BV1xx411c7mD"
        );
        // 表示・ログ用の URL は元の値を保持する。
        assert_eq!(
            compact_url(&task.url),
            "bilibili.com/ja/video/BV1xx411c7mD?spm_id_from=333.1007"
        );

        task.url = "https://www.bilibili.com/ja/video/BV1xx411c7mD?p=2&spm_id_from=1".into();
        assert_eq!(
            yt_dlp_url(&task.url),
            "https://www.bilibili.com/video/BV1xx411c7mD?p=2"
        );
    }

    #[test]
    fn disables_playlists_for_video_urls_with_a_list_parameter() {
        assert!(is_video_with_playlist(
            "https://youtu.be/OHuNxItVx_A?list=RDOHuNxItVx_A"
        ));
        assert!(is_video_with_playlist(
            "https://www.youtube.com/watch?v=OHuNxItVx_A&list=RDOHuNxItVx_A"
        ));
        assert!(is_video_with_playlist(
            "https://www.youtube.com/shorts/abc?list=PL1"
        ));

        assert!(!is_video_with_playlist(
            "https://www.youtube.com/playlist?list=PL1"
        ));
        assert!(!is_video_with_playlist(
            "https://www.youtube.com/@channel/videos"
        ));
        assert!(!is_video_with_playlist(
            "https://www.youtube.com/watch?v=OHuNxItVx_A"
        ));
    }

    #[test]
    fn single_item_downloads_are_limited_to_one_playlist_entry() {
        fn args(command: &Command) -> Vec<String> {
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        }

        let mut task = task();
        task.single_item = true;
        let mut command = Command::new("yt-dlp");
        apply_single_item_args(&mut command, &task);
        assert_eq!(
            args(&command),
            vec!["--no-playlist", "--playlist-items", "1"]
        );

        task.single_item = false;
        let mut command = Command::new("yt-dlp");
        apply_single_item_args(&mut command, &task);
        assert!(args(&command).is_empty());
    }

    #[test]
    fn bilibili_downloads_use_chunked_ranges() {
        fn args(command: &Command) -> Vec<String> {
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        }

        let mut command = Command::new("yt-dlp");
        apply_bilibili_chunk_args(&mut command, "https://www.bilibili.com/video/BV1aa4y1u7Ct");
        assert_eq!(args(&command), vec!["--http-chunk-size", "10M"]);

        let mut command = Command::new("yt-dlp");
        apply_bilibili_chunk_args(&mut command, "https://www.youtube.com/watch?v=x");
        assert!(args(&command).is_empty());
    }

    #[test]
    fn detects_cookie_extraction_errors() {
        assert!(is_cookies_extraction_error(
            "ERROR: could not find firefox cookies database in '/Users/tester/Library/Application Support/Firefox/Profiles'"
        ));
        assert!(is_cookies_extraction_error(
            "ERROR: [Errno 1] Operation not permitted: '/Users/tester/Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies'"
        ));
        assert!(is_cookies_extraction_error(
            "ERROR: [Errno 1] Operation not permitted: '/Users/tester/Library/Application Support/Google/Chrome/Default/Cookies'"
        ));
        assert!(is_cookies_extraction_error(
            "ERROR: could not find chromium cookie database"
        ));
        assert!(!is_cookies_extraction_error(
            "ERROR: unable to download video data: HTTP Error 403: Forbidden"
        ));
    }

    #[test]
    fn parses_progress_template_line() {
        let progress = parse_progress("TMD_PROGRESS|1024|4096|0|12").unwrap();
        assert!((progress.percent() - 25.0).abs() < f32::EPSILON);
        assert_eq!(progress.downloaded, 1024.0);
        assert_eq!(progress.total, 4096.0);
        assert_eq!(progress.eta, Some(12.0));
    }

    #[test]
    fn uses_the_size_estimate_when_the_total_is_unknown() {
        let progress = parse_progress("TMD_PROGRESS|1024|NA|4096|12").unwrap();
        assert!((progress.percent() - 25.0).abs() < f32::EPSILON);
        assert_eq!(progress.total, 4096.0);
    }

    #[test]
    fn ignores_unknown_progress_values() {
        let progress = parse_progress("TMD_PROGRESS|NA|NA|NA|NA").unwrap();
        assert_eq!(progress.percent(), 0.0);

        assert!(parse_progress("[download] Destination: /tmp/video.mp4").is_none());
    }

    #[test]
    fn parses_the_partial_file_from_progress() {
        let progress = parse_progress("TMD_PROGRESS|1024|4096|0|12|/tmp/video.mp4.part").unwrap();
        assert_eq!(
            progress.partial_path.as_deref(),
            Some("/tmp/video.mp4.part")
        );

        let unknown = parse_progress("TMD_PROGRESS|1024|4096|0|12|NA").unwrap();
        assert_eq!(unknown.partial_path, None);
    }

    #[test]
    fn discarding_a_partial_removes_sidecars() {
        // ディレクトリ名に `.part` が含まれても、末尾の部分ファイルだけを基点にする。
        let directory = std::env::temp_dir().join(format!("tmd.partial-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("create temp directory");
        let video = directory.join("video.mp4");
        let part = directory.join("video.mp4.part");
        let ytdl = directory.join("video.mp4.ytdl");
        let temp = directory.join("video.mp4.temp");
        for path in [&part, &ytdl, &temp] {
            std::fs::write(path, b"partial").expect("write partial file");
        }

        discard_partial(part.to_str().unwrap());

        assert!(!part.exists());
        assert!(!ytdl.exists());
        assert!(!temp.exists());
        assert!(!video.exists());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn treats_authentication_errors_as_fatal() {
        assert!(is_fatal_error("ERROR: Sign in to confirm you’re not a bot"));
        assert!(is_fatal_error("ERROR: Private video"));
        assert!(!is_fatal_error("ERROR: HTTP Error 429: Too Many Requests"));
        assert!(!is_fatal_error(
            "yt-dlpが180秒間出力を返さなかったためタイムアウトしました"
        ));
    }

    #[test]
    fn rate_limit_waits_longer_before_retrying() {
        assert_eq!(
            retry_delay("ERROR: HTTP Error 429: Too Many Requests"),
            Duration::from_secs(15)
        );
        assert_eq!(
            retry_delay("ERROR: unable to download video data"),
            Duration::from_secs(2)
        );
    }

    #[test]
    fn parses_video_ids_from_print_output() {
        let (metadata, invalid_lines) =
            parse_probe_metadata("{\"id\":\"abc123\"}\n\n{\"id\":\" def456 \"}\n{\"id\":\"NA\"}\n");
        assert_eq!(invalid_lines, 0);
        let ids: Vec<_> = metadata
            .iter()
            .filter_map(|entry| metadata_value(entry.id.as_deref()))
            .collect();
        assert_eq!(ids, vec!["abc123", "def456"]);
    }

    #[test]
    fn parses_video_metadata_from_json_print_output() {
        let stdout = concat!(
            "{\"id\":\"abc123\",\"title\":\"日本語 \\\"タイトル\\\"\",\"thumbnail\":\"https://example.com/thumb.jpg\"}\n",
            "{\"id\":\"def456\",\"title\":\"\",\"thumbnail\":\"NA\"}\n",
        );
        let (metadata, invalid_lines) = parse_probe_metadata(stdout);
        assert_eq!(invalid_lines, 0);
        assert_eq!(metadata.len(), 2);
        assert_eq!(metadata[0].id.as_deref(), Some("abc123"));
        assert_eq!(metadata[0].title.as_deref(), Some("日本語 \"タイトル\""));
        assert_eq!(
            metadata[0].thumbnail.as_deref(),
            Some("https://example.com/thumb.jpg")
        );
        let (metadata, invalid_lines) = parse_probe_metadata("{\"id\":\"abc123\"}\nnot-json");
        assert_eq!(metadata.len(), 1);
        assert_eq!(invalid_lines, 1);
    }

    #[test]
    fn parses_after_move_metadata_without_losing_escaped_text() {
        let metadata = parse_metadata_line(
            "TMD_METADATA:{\"title\":\"1行目\\n2行目\",\"thumbnail\":\"https://example.com/thumb.jpg\",\"filepath\":\"/tmp/video.mp4\"}",
        )
        .expect("parse metadata line");

        assert_eq!(metadata.title.as_deref(), Some("1行目\n2行目"));
        assert_eq!(
            metadata.thumbnail.as_deref(),
            Some("https://example.com/thumb.jpg")
        );
        assert_eq!(metadata.filepath.as_deref(), Some("/tmp/video.mp4"));
        assert!(parse_metadata_line("TMD_METADATA:not-json").is_none());
        assert!(parse_metadata_line("[download] Destination: /tmp/video.mp4").is_none());
    }

    #[test]
    fn ignores_empty_metadata_values() {
        assert_eq!(metadata_value(Some("  ")), None);
        assert_eq!(metadata_value(Some("NA")), None);
        assert_eq!(
            metadata_value(Some(" タイトル ")).as_deref(),
            Some("タイトル")
        );
        assert_eq!(
            output_path_value(Some(" /tmp/video.mkv ".into())).as_deref(),
            Some(" /tmp/video.mkv ")
        );
        assert_eq!(output_path_value(Some("  ".into())).as_deref(), Some("  "));
        assert_eq!(output_path_value(Some(String::new())), None);
        assert_eq!(output_path_value(Some("NA".into())), None);
    }

    #[test]
    fn actual_height_accepts_only_positive_numbers() {
        assert_eq!(
            actual_height_value(Some(&serde_json::json!(1080))),
            Some(1080)
        );
        assert_eq!(
            actual_height_value(Some(&serde_json::json!("720"))),
            Some(720)
        );
        assert_eq!(actual_height_value(Some(&serde_json::json!(null))), None);
        assert_eq!(actual_height_value(Some(&serde_json::json!("NA"))), None);
        assert_eq!(actual_height_value(Some(&serde_json::json!(0))), None);
        assert_eq!(actual_height_value(None), None);
    }

    #[test]
    fn height_from_ffprobe_output_reads_the_first_video_stream() {
        assert_eq!(
            height_from_ffprobe_output(r#"{"streams":[{"height":480}]}"#),
            Some(480)
        );
        assert_eq!(
            height_from_ffprobe_output(r#"{"streams":[{"height":"N/A"}]}"#),
            None
        );
        assert_eq!(height_from_ffprobe_output(r#"{"streams":[]}"#), None);
        assert_eq!(height_from_ffprobe_output("not json"), None);
    }

    #[test]
    fn detects_ids_as_separate_filename_tokens() {
        assert!(file_name_has_id(
            "20260907_title [abc123][1080p].mkv",
            "abc123"
        ));
        assert!(file_name_has_id("title_abc123.mp4", "abc123"));
        assert!(file_name_has_id("abc123.mkv", "abc123"));
        assert!(file_name_has_id("title [ZqSsDmJI-3s].webm", "ZqSsDmJI-3s"));

        assert!(!file_name_has_id("title_abc1234.mp4", "abc123"));
        assert!(!file_name_has_id("title_def456.mp4", "abc123"));
        assert!(!file_name_has_id("title.mp4", ""));
    }

    #[test]
    fn ignores_partial_and_sidecar_files() {
        assert!(is_download_artifact("title [abc123].mp4.part"));
        assert!(is_download_artifact("title [abc123].mp4.ytdl"));
        assert!(is_download_artifact("title [abc123].info.json"));
        assert!(is_download_artifact("title [abc123].webp"));

        assert!(!is_download_artifact("title [abc123].mp4"));
        assert!(!is_download_artifact("title [abc123].webm"));
    }

    #[test]
    fn finds_a_downloaded_media_file_by_id() {
        let directory =
            std::env::temp_dir().join(format!("tmd-existing-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create temp dir");

        std::fs::write(directory.join("title [abc123].mp4.part"), b"").expect("write part file");
        std::fs::write(directory.join("title [abc123].info.json"), b"").expect("write sidecar");
        std::fs::write(directory.join("empty [def456].mp4"), b"").expect("write empty file");
        assert!(find_file_with_id(&directory, "abc123").is_none());
        assert!(find_file_with_id(&directory, "def456").is_none());

        let media = directory.join("title [abc123].mp4");
        std::fs::write(&media, b"video").expect("write media file");
        assert_eq!(find_file_with_id(&directory, "abc123"), Some(media));
        assert!(find_file_with_id(&directory, "abc1234").is_none());

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn find_existing_files_searches_destinations_in_parallel() {
        let directory =
            std::env::temp_dir().join(format!("tmd-parallel-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create temp dir");
        let mut targets = Vec::new();
        for index in 0..20_u64 {
            let video_id = format!("{index:011}");
            std::fs::write(directory.join(format!("title [{video_id}].mp4")), b"video")
                .expect("write media file");
            targets.push((
                100 + index,
                format!("https://www.youtube.com/watch?v={video_id}"),
                directory.display().to_string(),
            ));
        }
        targets.push((
            999,
            "https://www.youtube.com/watch?v=99999999999".to_string(),
            directory.display().to_string(),
        ));

        let found = find_existing_files(&targets, 4);
        assert_eq!(found.len(), 20);
        assert!(found.iter().all(|file| file.id != 999));
        assert!(found.iter().all(|file| file.path.contains("title [")));

        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn reports_the_actual_size_of_completed_output_files() {
        let directory =
            std::env::temp_dir().join(format!("tmd-output-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create temp dir");
        let first = directory.join("first.mp4");
        let second = directory.join("second.m4a");
        std::fs::write(&first, vec![0; 1024]).expect("write first output");
        std::fs::write(&second, vec![0; 1024]).expect("write second output");

        assert_eq!(
            output_size(&[first.display().to_string(), second.display().to_string()]),
            Some("2.0 KB".to_string())
        );

        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn formats_eta_and_bytes() {
        assert_eq!(format_eta(12.0), "残り 00:12");
        assert_eq!(format_eta(3723.0), "残り 01:02:03");
        assert_eq!(format_bytes(1024.0), "1.0 KB");
    }
}
