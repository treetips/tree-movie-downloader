//! `session.json` の読み書き。

use std::path::PathBuf;

use crate::application::session::{SessionSnapshot, SessionStore};
use crate::infrastructure::settings::{config_dir, write_json_atomic};

#[derive(Default)]
pub struct JsonSessionStore {
    path: Option<PathBuf>,
}

impl JsonSessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub(crate) fn with_path(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn path(&self) -> PathBuf {
        self.path
            .clone()
            .unwrap_or_else(|| config_dir().join("session.json"))
    }
}

impl SessionStore for JsonSessionStore {
    fn load(&self) -> Option<SessionSnapshot> {
        let text = match std::fs::read_to_string(self.path()) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                eprintln!("セッションの読み込みに失敗しました: {error}");
                return None;
            }
        };
        match serde_json::from_str::<SessionSnapshot>(&text) {
            Ok(snapshot) if snapshot.version == 1 => Some(snapshot),
            Ok(_) => {
                eprintln!("セッションの形式バージョンが一致しないため復元をスキップしました");
                None
            }
            Err(error) => {
                eprintln!("セッションの読み込みに失敗しました: {error}");
                None
            }
        }
    }

    fn save(&self, snapshot: &SessionSnapshot) -> std::io::Result<()> {
        write_json_atomic(&self.path(), snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::session::SessionItem;

    #[test]
    fn session_round_trips_through_json_file() {
        let dir = std::env::temp_dir().join(format!(
            "tree-movie-downloader-session-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = JsonSessionStore::with_path(dir.join("session.json"));
        let snapshot = SessionSnapshot {
            version: 1,
            dialog: None,
            destinations: vec!["/tmp/downloads".to_string()],
            items: vec![SessionItem {
                url: "https://example.com/video".to_string(),
                destination: "/tmp/downloads".to_string(),
                progress: 42.0,
                ..SessionItem::default()
            }],
        };

        store.save(&snapshot).expect("save session");
        assert_eq!(store.load(), Some(snapshot));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_broken_session_loads_as_none() {
        let dir = std::env::temp_dir().join(format!(
            "tree-movie-downloader-session-test-missing-{}",
            std::process::id()
        ));
        let store = JsonSessionStore::with_path(dir.join("session.json"));
        assert_eq!(store.load(), None);

        std::fs::create_dir_all(&dir).expect("create session test dir");
        std::fs::write(dir.join("session.json"), "not json").expect("write broken session");
        assert_eq!(store.load(), None);

        std::fs::write(dir.join("session.json"), r#"{"version":99,"items":[]}"#)
            .expect("write future session");
        assert_eq!(store.load(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
