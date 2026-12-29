//! YouTube 再生リストURLから動画URLを取得・展開する。

use std::collections::HashSet;

use serde_json::Value;

use crate::domain::download::{Site, is_http_url};

/// 再生リストページを取得して、含まれる動画URLを順に返す port。
pub(crate) trait PlaylistLoader: Send + Sync {
    fn load_video_urls(
        &self,
        url: &str,
        cookies_from_browser: Option<&str>,
    ) -> Result<Vec<String>, String>;
}

/// YouTube の再生リストを指すURLなら、取得用の再生リストURLを返す。
///
/// `watch?v=...&list=...` も再生リストとして扱い、動画ページではなく
/// 再生リストページを取得する。
pub(crate) fn playlist_fetch_url(url: &str) -> Option<String> {
    if !is_http_url(url) {
        return None;
    }
    let (_, rest) = url.split_once("://")?;
    let (authority, _) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_start_matches("www.")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host != "youtube.com" && host != "youtu.be" && !host.ends_with(".youtube.com") {
        return None;
    }

    let without_fragment = url.split('#').next().unwrap_or(url);
    let (_, query) = without_fragment.split_once('?')?;
    let list = query_value(query, "list")?;
    if list.is_empty()
        || list.len() > 128
        || !list
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return None;
    }
    Some(format!("https://www.youtube.com/playlist?list={list}"))
}

/// 再生リスト取得に失敗したとき、動画単体として追加できるURLを返す。
pub(crate) fn single_video_fallback_url(url: &str) -> Option<String> {
    let id = Site::video_id_from_url(url)?;
    Some(format!("https://www.youtube.com/watch?v={id}"))
}

/// 再生リストページの解析結果。
pub(crate) struct ParsedPlaylistPage {
    pub(crate) urls: Vec<String>,
    /// 続きページがある場合、この結果は先頭ページ分だけを含む。
    pub(crate) has_more: bool,
}

/// 再生リストページのHTMLから動画URLと続きの有無を抽出する。
///
/// 画面のDOM構造は変わりやすいため、まず埋め込みJSON（ytInitialData）から
/// 構造化データを読み取る。見つからない場合だけ、`id="items"` かつ
/// `playlist-items` クラスを持つ要素内のリンクを読む。
pub(crate) fn parse_playlist_page(html: &str) -> ParsedPlaylistPage {
    let mut ids = Vec::new();
    let mut has_more = false;
    if let Some(data) = extract_yt_initial_data(html) {
        collect_json_video_ids(&data, &mut ids);
        has_more = json_has_continuation(&data);
    }
    if ids.is_empty() {
        collect_dom_video_ids(html, &mut ids);
    }
    let urls = dedupe_video_ids(ids)
        .into_iter()
        .map(|id| format!("https://www.youtube.com/watch?v={id}"))
        .collect();
    ParsedPlaylistPage { urls, has_more }
}

/// 再生リストページのHTMLから動画URLだけを抽出する。
#[cfg(test)]
pub(crate) fn parse_playlist_video_urls(html: &str) -> Vec<String> {
    parse_playlist_page(html).urls
}

fn json_has_continuation(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            if map.contains_key("continuationCommand")
                || map.contains_key("continuationItemRenderer")
                || map.contains_key("continuationItemViewModel")
                || map.contains_key("continuationEndpoint")
            {
                return true;
            }
            map.values().any(json_has_continuation)
        }
        Value::Array(items) => items.iter().any(json_has_continuation),
        _ => false,
    }
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        name.eq_ignore_ascii_case(key).then_some(value)
    })
}

fn is_video_id(value: &str) -> bool {
    value.len() == 11
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn dedupe_video_ids(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

fn extract_yt_initial_data(html: &str) -> Option<Value> {
    let marker = "ytInitialData";
    let mut from = 0;
    while let Some(offset) = html[from..].find(marker) {
        let marker_end = from + offset + marker.len();
        let after = &html[marker_end..];
        if let Some(equals) = after.find('=') {
            let value = &after[equals + 1..];
            let trimmed = value.trim_start();
            if trimmed.starts_with('{')
                && let Some(json) = balanced_json_object(trimmed)
                && let Ok(value) = serde_json::from_str::<Value>(json)
            {
                return Some(value);
            }
        }
        from = marker_end;
    }
    None
}

fn balanced_json_object(input: &str) -> Option<&str> {
    let bytes = input.as_bytes();
    if bytes.first() != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, &byte) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&input[..=index]);
                }
            }
            _ => {}
        }
    }
    None
}

fn collect_json_video_ids(value: &Value, ids: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for renderer in ["playlistVideoRenderer", "playlistPanelVideoRenderer"] {
                if let Some(video) = map.get(renderer).and_then(Value::as_object)
                    && let Some(id) = video.get("videoId").and_then(Value::as_str)
                    && is_video_id(id)
                {
                    ids.push(id.to_string());
                }
            }
            if map.get("contentType").and_then(Value::as_str) == Some("LOCKUP_CONTENT_TYPE_VIDEO")
                && let Some(id) = map.get("contentId").and_then(Value::as_str)
                && is_video_id(id)
            {
                ids.push(id.to_string());
            }
            for child in map.values() {
                collect_json_video_ids(child, ids);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_json_video_ids(child, ids);
            }
        }
        _ => {}
    }
}

fn collect_dom_video_ids(html: &str, ids: &mut Vec<String>) {
    let Some(fragment) = playlist_items_fragment(html) else {
        return;
    };
    let mut from = 0;
    while let Some(offset) = fragment[from..].find('<') {
        let start = from + offset;
        let Some(end) = tag_end(fragment, start) else {
            break;
        };
        let tag = &fragment[start + 1..end];
        if !tag.starts_with('/') && !tag.starts_with('!') {
            let (name, attrs) = parse_tag(tag);
            if name.eq_ignore_ascii_case("a")
                && let Some(href) = attr(&attrs, "href")
                && let Some(id) = video_id_from_href(href)
            {
                ids.push(id);
            }
        }
        from = end + 1;
    }
}

fn playlist_items_fragment(html: &str) -> Option<&str> {
    let mut from = 0;
    while let Some(offset) = html[from..].find('<') {
        let start = from + offset;
        if html[start..].starts_with("<!--") {
            let end = html[start + 4..].find("-->")?;
            from = start + 4 + end + 3;
            continue;
        }
        let Some(end) = tag_end(html, start) else {
            break;
        };
        let tag = &html[start + 1..end];
        if tag.starts_with('/') || tag.starts_with('!') || tag.starts_with('?') {
            from = end + 1;
            continue;
        }
        let (name, attrs) = parse_tag(tag);
        let is_items = attr(&attrs, "id") == Some("items")
            && attr(&attrs, "class").is_some_and(|class| {
                class
                    .split_whitespace()
                    .any(|token| token == "playlist-items")
            });
        if is_items && !tag.trim_end().ends_with('/') {
            let content_start = end + 1;
            let content_end = matching_close(html, content_start, name)?;
            return Some(&html[content_start..content_end]);
        }
        from = end + 1;
    }
    None
}

fn tag_end(html: &str, start: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut quote = None;
    for (index, &byte) in bytes.iter().enumerate().skip(start + 1) {
        match quote {
            Some(open) => {
                if byte == open {
                    quote = None;
                }
            }
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'>' => return Some(index),
                _ => {}
            },
        }
    }
    None
}

fn parse_tag(tag: &str) -> (&str, Vec<(String, String)>) {
    let bytes = tag.as_bytes();
    let mut index = 0;
    while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    let name = &tag[..index];
    let mut attrs = Vec::new();
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'/') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let key_start = index;
        while index < bytes.len()
            && !bytes[index].is_ascii_whitespace()
            && bytes[index] != b'='
            && bytes[index] != b'/'
        {
            index += 1;
        }
        let key = tag[key_start..index].to_ascii_lowercase();
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index < bytes.len() && bytes[index] == b'=' {
            index += 1;
            while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            if index < bytes.len() && (bytes[index] == b'"' || bytes[index] == b'\'') {
                let quote = bytes[index];
                index += 1;
                let value_start = index;
                while index < bytes.len() && bytes[index] != quote {
                    index += 1;
                }
                let value = tag[value_start..index].to_string();
                if index < bytes.len() {
                    index += 1;
                }
                attrs.push((key, value));
            } else {
                let value_start = index;
                while index < bytes.len()
                    && !bytes[index].is_ascii_whitespace()
                    && bytes[index] != b'>'
                {
                    index += 1;
                }
                attrs.push((key, tag[value_start..index].to_string()));
            }
        } else if !key.is_empty() {
            attrs.push((key, String::new()));
        }
    }
    (name, attrs)
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn matching_close(html: &str, content_start: usize, tag_name: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut from = content_start;
    while let Some(offset) = html[from..].find('<') {
        let start = from + offset;
        if html[start..].starts_with("<!--") {
            let end = html[start + 4..].find("-->")?;
            from = start + 4 + end + 3;
            continue;
        }
        let end = tag_end(html, start)?;
        let tag = &html[start + 1..end];
        if let Some(closing) = tag.strip_prefix('/') {
            let closing_name = closing
                .split(|ch: char| ch.is_ascii_whitespace() || ch == '>')
                .next()
                .unwrap_or_default();
            if closing_name.eq_ignore_ascii_case(tag_name) {
                depth -= 1;
                if depth == 0 {
                    return Some(start);
                }
            }
        } else if !tag.starts_with('!') && !tag.starts_with('?') && !tag.trim_end().ends_with('/') {
            let (name, _) = parse_tag(tag);
            if name.eq_ignore_ascii_case(tag_name) {
                depth += 1;
            }
        }
        from = end + 1;
    }
    None
}

fn video_id_from_href(href: &str) -> Option<String> {
    let href = href.replace("&amp;", "&");
    let without_fragment = href.split('#').next().unwrap_or(&href);
    if let Some((_, query)) = without_fragment.split_once('?')
        && let Some(value) = query_value(query, "v")
        && is_video_id(value)
    {
        return Some(value.to_string());
    }
    let rest = without_fragment
        .split_once("://")
        .map_or(without_fragment, |(_, rest)| rest);
    if let Some(path) = rest.strip_prefix("youtu.be/") {
        let id = path.split(['?', '/']).next().unwrap_or_default();
        if is_video_id(id) {
            return Some(id.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_youtube_playlist_urls() {
        assert_eq!(
            playlist_fetch_url("https://www.youtube.com/watch?v=hS-sG_VdT2Q&list=PLWA-CtyjLRJs")
                .as_deref(),
            Some("https://www.youtube.com/playlist?list=PLWA-CtyjLRJs")
        );
        assert_eq!(
            playlist_fetch_url("https://www.youtube.com/playlist?list=PL1").as_deref(),
            Some("https://www.youtube.com/playlist?list=PL1")
        );
        assert_eq!(
            playlist_fetch_url("https://m.youtube.com/watch?v=abc12345678&list=PL_2-x").as_deref(),
            Some("https://www.youtube.com/playlist?list=PL_2-x")
        );
        assert_eq!(
            playlist_fetch_url("https://youtu.be/abc12345678?list=PL1").as_deref(),
            Some("https://www.youtube.com/playlist?list=PL1")
        );
    }

    #[test]
    fn ignores_non_playlist_urls() {
        for url in [
            "https://www.youtube.com/watch?v=hS-sG_VdT2Q",
            "https://youtu.be/hS-sG_VdT2Q",
            "https://www.youtube.com/@channel",
            "https://example.com/watch?v=abc12345678&list=PL1",
            "https://www.youtube.com/playlist?list=bad/id",
            "not-a-url",
        ] {
            assert_eq!(playlist_fetch_url(url), None, "{url}");
        }
    }

    #[test]
    fn parses_lockup_view_models_from_yt_initial_data() {
        let html = r#"<html><script>var ytInitialData = {"contents":{"items":[
            {"lockupViewModel":{"contentId":"abcdefghijk","contentType":"LOCKUP_CONTENT_TYPE_VIDEO"}},
            {"lockupViewModel":{"contentId":"12345678901","contentType":"LOCKUP_CONTENT_TYPE_VIDEO"}},
            {"lockupViewModel":{"contentId":"abcdefghijk","contentType":"LOCKUP_CONTENT_TYPE_VIDEO"}},
            {"lockupViewModel":{"contentId":"short","contentType":"LOCKUP_CONTENT_TYPE_VIDEO"}}
        ]}};</script></html>"#;
        assert_eq!(
            parse_playlist_video_urls(html),
            vec![
                "https://www.youtube.com/watch?v=abcdefghijk",
                "https://www.youtube.com/watch?v=12345678901",
            ]
        );
    }

    #[test]
    fn parses_legacy_playlist_renderers() {
        let html = r#"<script>var ytInitialData = {"contents":[
            {"playlistVideoRenderer":{"videoId":"aaaaaaaaaaa"}},
            {"playlistPanelVideoRenderer":{"videoId":"bbbbbbbbbbb"}},
            {"playlistVideoRenderer":{"videoId":"not-valid"}}
        ]};</script>"#;
        assert_eq!(
            parse_playlist_video_urls(html),
            vec![
                "https://www.youtube.com/watch?v=aaaaaaaaaaa",
                "https://www.youtube.com/watch?v=bbbbbbbbbbb",
            ]
        );
    }

    #[test]
    fn detects_continuation_for_long_playlists() {
        let html = r#"<script>var ytInitialData = {"contents":[
            {"lockupViewModel":{"contentId":"abcdefghijk","contentType":"LOCKUP_CONTENT_TYPE_VIDEO"}},
            {"continuationItemViewModel":{"continuationCommand":{"innertubeCommand":{"continuationCommand":{"token":"next"}}}}}
        ]};</script>"#;
        let page = parse_playlist_page(html);
        assert_eq!(
            page.urls,
            vec!["https://www.youtube.com/watch?v=abcdefghijk"]
        );
        assert!(page.has_more);
    }

    #[test]
    fn falls_back_to_items_element_links() {
        let html = r#"<div class="header" id="items"><a href="/watch?v=zzzzzzzzzzz"></a></div>
            <div class="playlist-items style-scope ytd-playlist-panel-renderer" id="items">
              <div><a class="x" href="/watch?v=aaaaaaaaaaa&amp;list=PL1&amp;index=1">A</a></div>
              <div><a href='/watch?v=bbbbbbbbbbb&list=PL1'>B</a></div>
              <a href="/watch?v=aaaaaaaaaaa&amp;list=PL1&amp;index=3">A2</a>
            </div>
            <a href="/watch?v=ccccccccccc">outside</a>"#;
        assert_eq!(
            parse_playlist_video_urls(html),
            vec![
                "https://www.youtube.com/watch?v=aaaaaaaaaaa",
                "https://www.youtube.com/watch?v=bbbbbbbbbbb",
            ]
        );
    }

    #[test]
    fn falls_back_to_single_video_for_watch_urls() {
        assert_eq!(
            single_video_fallback_url(
                "https://www.youtube.com/watch?v=hS-sG_VdT2Q&list=PLWA-CtyjLRJs"
            )
            .as_deref(),
            Some("https://www.youtube.com/watch?v=hS-sG_VdT2Q")
        );
        assert_eq!(
            single_video_fallback_url("https://www.youtube.com/playlist?list=PL1"),
            None
        );
    }
}
