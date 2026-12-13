//! 設定ファイル、同梱リソース、ユーザー提供ファイルの infrastructure。

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use crate::application::settings::{
    AppResources, SettingsStore, SoundOption, StagedSettings, WallpaperOption,
};
use crate::domain::settings::{AppSettings, WallpaperSource};

use crate::domain::app::APP_DIR_NAME;

/// 既定の背景画像フォルダ。OSの写真フォルダ（macOSではピクチャ）。
pub fn default_wallpaper_folder() -> PathBuf {
    home_dir().join("Pictures")
}

/// 種別ごとの既定サウンドフォルダ。OSのミュージックフォルダ配下を使う。
/// 成功時は ~/Music/success、失敗時は ~/Music/error。
pub fn default_sound_folder(kind: &str) -> PathBuf {
    home_dir().join("Music").join(kind)
}

/// ユーザーが編集する設定・サウンド・背景画像のディレクトリ。
/// `~/.config/tree-movie-downloader`。
pub fn config_dir() -> PathBuf {
    home_dir().join(".config").join(APP_DIR_NAME)
}

/// OS標準のダウンロードフォルダ。
pub fn default_downloads_dir() -> String {
    home_dir().join("Downloads").display().to_string()
}

/// アプリが管理する外部ツールのディレクトリ。
///
/// macOSでは `~/Library/Application Support/tree-movie-downloader/tools`。
/// それ以外のOSでは既存の設定ディレクトリ配下を使う。
pub fn tools_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir()
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME)
            .join("tools")
    }
    #[cfg(not(target_os = "macos"))]
    {
        config_dir().join("tools")
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

/// 同梱アセットのディレクトリ。
///
/// `.app` として起動した場合は `Contents/Resources/assets` を、
/// `cargo run` で起動した場合はリポジトリ直下の `assets` を使う。
pub fn assets_dir() -> PathBuf {
    bundle_resources_dir()
        .map(|resources| resources.join("assets"))
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"))
}

fn bundle_resources_dir() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    bundle_resources_for(&executable)
}

fn bundle_resources_for(executable: &Path) -> Option<PathBuf> {
    let macos_dir = executable.parent()?;
    if macos_dir.file_name()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()? != "Contents" {
        return None;
    }
    Some(contents_dir.join("Resources"))
}

#[derive(Default)]
pub struct JsonSettingsStore {
    path: Option<PathBuf>,
    cache: Mutex<Option<CachedSettings>>,
    save_lock: Arc<Mutex<()>>,
    next_revision: AtomicU64,
}

struct CachedSettings {
    modified: Option<std::time::SystemTime>,
    settings: AppSettings,
    dirty: bool,
    revision: u64,
}

impl JsonSettingsStore {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub(crate) fn with_path(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            ..Self::default()
        }
    }

    fn path(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(settings_path)
    }

    fn staged_snapshot(&self) -> Option<StagedSettings> {
        self.cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .filter(|cached| cached.dirty)
            .map(|cached| StagedSettings {
                settings: cached.settings.clone(),
                revision: cached.revision,
            })
    }

    fn save_current(&self, staged: StagedSettings) -> std::io::Result<()> {
        let should_save = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|cached| cached.revision == staged.revision && cached.dirty);
        if !should_save {
            return Ok(());
        }
        let path = self.path();
        let result = save_to(&path, &staged.settings);
        let modified = if result.is_ok() {
            fs::metadata(&path)
                .ok()
                .and_then(|metadata| metadata.modified().ok())
        } else {
            None
        };
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cache
            .as_ref()
            .is_some_and(|cached| cached.revision == staged.revision)
        {
            if result.is_ok() {
                *cache = Some(CachedSettings {
                    modified,
                    settings: staged.settings.clone(),
                    dirty: false,
                    revision: staged.revision,
                });
            } else if let Some(cached) = cache.as_mut() {
                cached.dirty = true;
            }
        }
        result
    }
}

impl SettingsStore for JsonSettingsStore {
    fn load(&self) -> AppSettings {
        let snapshot = {
            let cache = self
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            cache.as_ref().map(|cached| {
                (
                    cached.revision,
                    cached.modified,
                    cached.settings.clone(),
                    cached.dirty,
                )
            })
        };
        if snapshot.as_ref().is_some_and(|(_, _, _, dirty)| *dirty) {
            return snapshot.expect("dirty snapshot checked above").2;
        }
        let path = self.path();
        let modified = fs::metadata(&path)
            .ok()
            .and_then(|metadata| metadata.modified().ok());
        if let Some((_, cached_modified, settings, false)) = &snapshot
            && *cached_modified == modified
        {
            return settings.clone();
        }
        let settings = load_from(&path);
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let unchanged = match snapshot {
            None => cache.is_none(),
            Some((revision, _, _, false)) => cache
                .as_ref()
                .is_some_and(|cached| cached.revision == revision && !cached.dirty),
            Some((_, _, _, true)) => false,
        };
        if !unchanged {
            return cache
                .as_ref()
                .expect("cache checked above")
                .settings
                .clone();
        }
        let revision = self.next_revision.fetch_add(1, Ordering::Relaxed);
        *cache = Some(CachedSettings {
            modified,
            settings: settings.clone(),
            dirty: false,
            revision,
        });
        settings
    }

    fn stage(&self, settings: &AppSettings) -> u64 {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let revision = self.next_revision.fetch_add(1, Ordering::Relaxed);
        *cache = Some(CachedSettings {
            modified: None,
            settings: settings.clone(),
            dirty: true,
            revision,
        });
        revision
    }

    fn cached(&self) -> Option<AppSettings> {
        self.cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(|cached| cached.settings.clone())
    }

    fn flush(&self) -> std::io::Result<()> {
        let _guard = self
            .save_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while let Some(staged) = self.staged_snapshot() {
            self.save_current(staged)?;
        }
        Ok(())
    }

    fn save(&self, staged: StagedSettings) -> std::io::Result<()> {
        let _guard = self
            .save_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.save_current(staged)
    }
}

fn load_from(path: &Path) -> AppSettings {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_to(path: &Path, settings: &AppSettings) -> std::io::Result<()> {
    write_json_atomic(path, settings)
}

pub(crate) fn write_json_atomic<T: serde::Serialize>(
    path: &Path,
    value: &T,
) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(value)?;
    static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);
    let nonce = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = path.with_extension(format!(
        "json.tmp-{}-{timestamp}-{nonce}",
        std::process::id()
    ));
    let result = (|| {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

const SOUND_EXTENSIONS: [&str; 8] = ["mp3", "wav", "flac", "m4a", "aac", "ogg", "aiff", "caf"];

/// 同梱サウンドとユーザーサウンドを、指定した種別について列挙する。
/// 同梱サウンド（サンプル）を先に、その後に指定フォルダのユーザーサウンドを並べる。
/// フォルダが空欄の場合はOS標準のミュージックフォルダを使う。
/// 指定フォルダにサウンドが無い場合も、同梱サンプルが先頭に残るためフォールバックとして使える。
pub fn scan_sounds(kind: &str, folder: Option<&str>) -> Vec<SoundOption> {
    let mut options = Vec::new();

    let bundled = assets_dir().join("sounds").join(kind);
    for path in files_with_extensions(&bundled, &SOUND_EXTENSIONS) {
        let name = file_name(&path);
        options.push(SoundOption {
            label: format!("（サンプル）{name}"),
            id: format!("bundled:{kind}/{name}"),
            path,
        });
    }

    // フォルダ未指定時は既定フォルダに加え、旧設定ディレクトリ配下も互換として探索する。
    let user_dirs: Vec<PathBuf> = match folder.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => vec![crate::infrastructure::file_actions::expand_path(text)],
        None => vec![
            default_sound_folder(kind),
            config_dir().join("sounds").join(kind),
        ],
    };
    for user in &user_dirs {
        for path in files_with_extensions(user, &SOUND_EXTENSIONS) {
            let name = file_name(&path);
            options.push(SoundOption {
                label: name.clone(),
                id: format!("user:{}", path.display()),
                path,
            });
        }
    }

    options
}

const WALLPAPER_EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "png", "jxl", "webp"];

/// 背景画像の選択肢。同梱画像を先に、その後にユーザー画像を並べる。
pub fn scan_wallpapers(folder: Option<&str>) -> Vec<WallpaperOption> {
    let mut options = Vec::new();

    let user = match folder.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => crate::infrastructure::file_actions::expand_path(text),
        None => default_wallpaper_folder(),
    };
    for path in files_with_extensions(&user, &WALLPAPER_EXTENSIONS) {
        if fs::File::open(&path).is_err() {
            continue;
        }
        let name = file_name(&path);
        options.push(WallpaperOption {
            label: name.clone(),
            id: format!("user:{}", path.display()),
            source: WallpaperSource::User(path),
        });
    }

    options
}

fn files_with_extensions(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| {
                        extensions
                            .iter()
                            .any(|allowed| ext.eq_ignore_ascii_case(allowed))
                    })
                    .unwrap_or(false)
        })
        .collect();
    paths.sort_by_key(|path| file_name(path).to_lowercase());
    paths
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string()
}

pub fn play_sound(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("/usr/bin/afplay")
        .arg(path)
        .spawn()
        .map(|_| ())
}

pub struct FileAppResources;

impl FileAppResources {
    pub fn new() -> Self {
        Self
    }
}

impl AppResources for FileAppResources {
    fn scan_sounds(&self, kind: &str, folder: Option<&str>) -> Vec<SoundOption> {
        scan_sounds(kind, folder)
    }

    fn scan_wallpapers(&self, folder: Option<&str>) -> Vec<WallpaperOption> {
        scan_wallpapers(folder)
    }

    fn default_wallpaper_folder(&self) -> PathBuf {
        default_wallpaper_folder()
    }

    fn play_sound(&self, path: &Path) -> std::io::Result<()> {
        play_sound(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::domain::app::{APP_NAME, APP_VERSION};
    use crate::domain::settings::{AppearanceMode, CookieBrowser, FontScale, WindowSize};

    #[test]
    fn settings_save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("tmd-settings-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let settings = AppSettings {
            appearance: AppearanceMode::Light,
            font_scale: FontScale::Small,
            play_sound: true,
            wallpaper_opacity: 0.25,
            wallpaper_folder: Some("/tmp/wallpapers".into()),
            success_sound_folder: Some("/tmp/success-sounds".into()),
            error_sound_folder: Some("/tmp/error-sounds".into()),
            destinations: vec!["/tmp/saved".into()],
            cookies_from_browser: CookieBrowser::Chrome,
            window_size: Some(WindowSize {
                width: 1440.0,
                height: 900.0,
            }),
            ..AppSettings::default()
        };

        save_to(&path, &settings).expect("save settings");
        let loaded = load_from(&path);

        assert_eq!(loaded.appearance, AppearanceMode::Light);
        assert_eq!(loaded.font_scale, FontScale::Small);
        assert!(loaded.play_sound);
        assert_eq!(loaded.wallpaper_opacity, 0.25);
        assert_eq!(loaded.wallpaper_folder.as_deref(), Some("/tmp/wallpapers"));
        assert_eq!(
            loaded.success_sound_folder.as_deref(),
            Some("/tmp/success-sounds")
        );
        assert_eq!(
            loaded.error_sound_folder.as_deref(),
            Some("/tmp/error-sounds")
        );
        assert_eq!(loaded.destinations, vec!["/tmp/saved"]);
        assert_eq!(loaded.cookies_from_browser, CookieBrowser::Chrome);
        assert_eq!(
            loaded.window_size,
            Some(WindowSize {
                width: 1440.0,
                height: 900.0,
            })
        );

        let _ = fs::remove_dir_all(dir);
    }

    fn isolated_store(name: &str) -> (Arc<JsonSettingsStore>, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "tmd-settings-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("settings.json");
        (Arc::new(JsonSettingsStore::with_path(path.clone())), path)
    }

    #[test]
    fn stale_snapshots_cannot_overwrite_newer_settings() {
        let (store, path) = isolated_store("revision");
        let original = AppSettings::default();
        save_to(&path, &original).unwrap();

        let older = AppSettings {
            wallpaper_opacity: 0.25,
            ..AppSettings::default()
        };
        let older_revision = store.stage(&older);
        let newer = AppSettings {
            wallpaper_opacity: 0.75,
            ..AppSettings::default()
        };
        let newer_revision = store.stage(&newer);

        store
            .save(StagedSettings {
                settings: older,
                revision: older_revision,
            })
            .unwrap();

        assert_eq!(
            load_from(&path).wallpaper_opacity,
            original.wallpaper_opacity
        );
        assert_eq!(store.cached().unwrap().wallpaper_opacity, 0.75);

        store
            .save(StagedSettings {
                settings: newer.clone(),
                revision: newer_revision,
            })
            .unwrap();

        assert_eq!(load_from(&path).wallpaper_opacity, 0.75);
        assert_eq!(store.load().wallpaper_opacity, 0.75);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn load_returns_staged_settings_while_a_save_is_pending() {
        let (store, path) = isolated_store("staged-load");
        save_to(&path, &AppSettings::default()).unwrap();
        let _ = store.load();
        let staged = AppSettings {
            play_sound: true,
            ..AppSettings::default()
        };
        let _ = store.stage(&staged);
        save_to(
            &path,
            &AppSettings {
                wallpaper_opacity: 0.5,
                ..AppSettings::default()
            },
        )
        .unwrap();

        assert!(store.load().play_sound);
        assert_eq!(store.cached().unwrap().wallpaper_opacity, 1.0);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn flush_waits_for_the_save_lock_and_persists_the_latest_snapshot() {
        use std::{sync::mpsc, thread, time::Duration};

        let (store, path) = isolated_store("flush");
        let settings = AppSettings {
            wallpaper_opacity: 0.4,
            ..AppSettings::default()
        };
        let _ = store.stage(&settings);
        let guard = store.save_lock.lock().unwrap();
        let (sender, receiver) = mpsc::channel();
        let flush_store = store.clone();
        thread::spawn(move || {
            let _ = sender.send(flush_store.flush());
        });

        assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
        drop(guard);
        assert!(
            receiver
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .is_ok()
        );
        assert_eq!(load_from(&path).wallpaper_opacity, 0.4);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn managed_tools_use_application_support_on_macos() {
        let expected = home_dir()
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME)
            .join("tools");

        assert_eq!(tools_dir(), expected);
        assert_eq!(config_dir(), home_dir().join(".config").join(APP_DIR_NAME));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn managed_tools_stay_in_the_config_directory_on_other_platforms() {
        assert_eq!(tools_dir(), config_dir().join("tools"));
    }

    #[test]
    fn finds_resources_inside_a_macos_app_bundle() {
        let root = std::env::temp_dir().join(format!(
            "tmd-bundle-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let macos_dir = root.join("Contents").join("MacOS");
        let assets_dir = root.join("Contents").join("Resources").join("assets");
        std::fs::create_dir_all(&macos_dir).unwrap();
        std::fs::create_dir_all(&assets_dir).unwrap();

        let resources = bundle_resources_for(&macos_dir.join("tree-movie-downloader"));
        assert_eq!(resources, Some(root.join("Contents").join("Resources")));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ignores_non_bundle_executables() {
        assert!(bundle_resources_for(Path::new("/tmp/tree-movie-downloader")).is_none());
    }

    #[test]
    fn scan_wallpapers_reads_the_selected_folder() {
        let dir = std::env::temp_dir().join(format!("tmd-wallpaper-folder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create wallpaper folder");
        let file = dir.join("my-wallpaper.jpg");
        std::fs::write(&file, b"image").expect("write wallpaper file");

        let options = scan_wallpapers(Some(dir.to_str().expect("utf8 path")));

        assert!(
            options
                .iter()
                .any(|option| option.id == format!("user:{}", file.display())),
            "selected folder wallpaper is listed: {options:?}"
        );
        assert!(
            scan_wallpapers(None)
                .iter()
                .all(|option| option.id != format!("user:{}", file.display())),
            "default folder scan does not include the selected folder"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_sounds_reads_the_selected_folder_and_keeps_samples_first() {
        let dir = std::env::temp_dir().join(format!("tmd-sound-folder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create sound folder");
        let file = dir.join("my-sound.mp3");
        std::fs::write(&file, b"sound").expect("write sound file");

        let options = scan_sounds("success", Some(dir.to_str().expect("utf8 path")));

        assert!(
            options
                .iter()
                .any(|option| option.id == format!("user:{}", file.display())),
            "selected folder sound is listed: {options:?}"
        );
        assert!(
            options
                .first()
                .is_some_and(|option| option.id.starts_with("bundled:")),
            "bundled sample sounds come first as fallback: {options:?}"
        );
        assert!(
            scan_sounds("success", None)
                .iter()
                .all(|option| option.id != format!("user:{}", file.display())),
            "default folder scan does not include the selected folder"
        );
        assert_eq!(
            default_sound_folder("success"),
            home_dir().join("Music").join("success")
        );
        assert_eq!(
            default_sound_folder("error"),
            home_dir().join("Music").join("error")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exposes_a_non_empty_app_version() {
        assert!(!APP_VERSION.is_empty());
    }

    #[test]
    fn app_name_matches_release_workflow() {
        let workflow_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml");
        let Ok(workflow) = std::fs::read_to_string(&workflow_path) else {
            eprintln!(
                "リリースワークフローが見つからないため確認をスキップします: {}",
                workflow_path.display()
            );
            return;
        };
        let declared = workflow
            .lines()
            .find_map(|line| line.trim().strip_prefix("APP_NAME:"))
            .map(|value| {
                value
                    .split('#')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches(|character| character == '\'' || character == '"')
            });
        assert_eq!(
            declared,
            Some(APP_NAME),
            "リリースワークフローの APP_NAME が Rust 定数と一致しません"
        );
    }
}
