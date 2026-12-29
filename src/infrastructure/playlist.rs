//! YouTube の再生リストから動画URLを取得する。
//!
//! 公開ページのHTML解析を先に試し、ログインが必要な再生リストなどで
//! 取得できない場合は yt-dlp（ブラウザCookie対応）へフォールバックする。

use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

use crate::application::download::playlist::{
    ParsedPlaylistPage, PlaylistLoader, parse_playlist_page, playlist_fetch_url,
};
use crate::infrastructure::yt_dlp::load_playlist_video_urls;

const MAX_PLAYLIST_HTML_BYTES: u64 = 20 * 1024 * 1024;

pub(crate) struct HttpPlaylistLoader;

impl HttpPlaylistLoader {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl PlaylistLoader for HttpPlaylistLoader {
    fn load_video_urls(
        &self,
        url: &str,
        cookies_from_browser: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let fetch_url = playlist_fetch_url(url)
            .ok_or_else(|| "YouTubeの再生リストURLではありません。".to_string())?;
        let html_result = load_from_html(&fetch_url);
        if let Ok(page) = &html_result
            && !page.urls.is_empty()
            && !page.has_more
        {
            return Ok(page.urls.clone());
        }
        let html_error = match html_result {
            Ok(page) if page.urls.is_empty() => {
                "再生リストから動画を取得できませんでした。非公開・メンバー限定の可能性があります。"
                    .to_string()
            }
            Ok(_) => "再生リストが長いため、yt-dlpで全件取得できませんでした。".to_string(),
            Err(error) => error,
        };
        match load_playlist_video_urls(&fetch_url, cookies_from_browser) {
            Ok(urls) if !urls.is_empty() => Ok(urls),
            Ok(_) => Err(html_error),
            Err(yt_dlp_error) => Err(format!("{html_error} {yt_dlp_error}")),
        }
    }
}

fn load_from_html(fetch_url: &str) -> Result<ParsedPlaylistPage, String> {
    let response = playlist_agent()
        .get(fetch_url)
        .header("Accept-Language", "ja-JP,ja;q=0.9,en-US;q=0.8,en;q=0.7")
        .call()
        .map_err(|error| format!("再生リストを取得できませんでした: {error}"))?;
    if response
        .body()
        .content_length()
        .is_some_and(|length| length > MAX_PLAYLIST_HTML_BYTES)
    {
        return Err("再生リストのページサイズが大きすぎます。".into());
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_PLAYLIST_HTML_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("再生リストを読み込めませんでした: {error}"))?;
    if bytes.len() as u64 > MAX_PLAYLIST_HTML_BYTES {
        return Err("再生リストのページサイズが大きすぎます。".into());
    }
    let html = String::from_utf8_lossy(&bytes);
    Ok(parse_playlist_page(&html))
}

fn playlist_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .max_redirects(5)
            .user_agent(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
            )
            .build();
        ureq::Agent::new_with_config(config)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_urls_that_are_not_youtube_playlists() {
        let loader = HttpPlaylistLoader::new();
        assert!(
            loader
                .load_video_urls("https://example.com/video", None)
                .is_err()
        );
        assert!(
            loader
                .load_video_urls("https://www.youtube.com/watch?v=abcdefghijk", None)
                .is_err()
        );
    }
}
