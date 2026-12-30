use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeResult {
    pub video_id: String,
    pub title: String,
    pub url: String,
}

static VIDEO_RENDERER_RX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#""videoRenderer":\{"videoId":"([A-Za-z0-9_-]{11})"[\s\S]{0,1800}?"title":\{"runs":\[\{"text":"((?:\\.|[^"\\])+)"\}"#)
        .unwrap()
});

fn decode_json_string(raw: &str) -> String {
    let wrapped = format!("\"{raw}\"");
    serde_json::from_str::<String>(&wrapped).unwrap_or_else(|_| raw.to_string())
}

pub fn parse_youtube_search_html(html: &str, max_results: usize) -> Vec<YouTubeResult> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    for cap in VIDEO_RENDERER_RX.captures_iter(html) {
        if results.len() >= max_results {
            break;
        }
        let video_id = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        if video_id.is_empty() || !seen.insert(video_id.to_string()) {
            continue;
        }
        let raw_title = cap.get(2).map(|m| m.as_str()).unwrap_or("");
        let title = decode_json_string(raw_title);
        results.push(YouTubeResult {
            video_id: video_id.to_string(),
            title,
            url: format!("https://www.youtube.com/watch?v={video_id}"),
        });
    }
    results
}

pub async fn search_youtube(query: &str, max_results: usize) -> Result<Vec<YouTubeResult>, String> {
    let clean = query.trim();
    if clean.is_empty() {
        return Err("Thiếu từ khóa YouTube.".into());
    }
    let encoded = urlencoding::encode(clean);
    let url = format!("https://www.youtube.com/results?search_query={encoded}&hl=vi");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let html = client
        .get(&url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .header("Accept-Language", "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7")
        .send()
        .await
        .map_err(|e| format!("YouTube fetch failed: {e}"))?
        .text()
        .await
        .map_err(|e| format!("YouTube body read failed: {e}"))?;
    Ok(parse_youtube_search_html(&html, max_results))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_youtube_search_html() {
        let sample = r#"
            "videoRenderer":{"videoId":"Llw9Q6akRo4","thumbnail":{},"title":{"runs":[{"text":"L\u1ea0C TR\u00d4I \u0026 S\u01a0N T\u00d9NG"}]}}
            "videoRenderer":{"videoId":"Llw9Q6akRo4","thumbnail":{},"title":{"runs":[{"text":"Dup"}]}}
            "videoRenderer":{"videoId":"xypzmu5mMPY","thumbnail":{},"title":{"runs":[{"text":"Chúng Ta Của Hiện Tại"}]}}
        "#;
        let items = parse_youtube_search_html(sample, 5);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].video_id, "Llw9Q6akRo4");
        assert_eq!(items[0].title, "LẠC TRÔI & SƠN TÙNG");
        assert_eq!(items[1].video_id, "xypzmu5mMPY");
    }
}
