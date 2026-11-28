//! ファイルを OS の既定アプリで開くための port。

pub trait FileLauncher: Send + Sync {
    fn open_output_file(&self, path: &str) -> Result<(), String>;

    fn open_output_folder(&self, path: &str) -> Result<(), String>;
}
