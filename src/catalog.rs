// Metadata-only integration with documented YouTube Data API v3.
// No cookies, stream URLs, browser sessions, downloaded audio or remote player.
use serde::Deserialize;
use std::{io::Read, time::Duration};

#[derive(Clone, Debug, PartialEq)]
pub struct CatalogItem {
    pub id: String,
    pub title: String,
    pub creator: String,
}
#[derive(Deserialize)]
struct Snippet {
    title: String,
    #[serde(rename = "channelTitle")]
    channel_title: String,
}
#[derive(Deserialize)]
struct SearchId {
    #[serde(rename = "videoId")]
    video_id: String,
}
#[derive(Deserialize)]
struct SearchItem {
    id: SearchId,
    snippet: Snippet,
}
#[derive(Deserialize)]
struct VideoItem {
    id: String,
    snippet: Snippet,
}
#[derive(Deserialize)]
struct Response<T> {
    items: Vec<T>,
}

pub enum Query {
    Search(String),
    Charts,
}

fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn clean(s: String) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}
pub fn fetch(key: String, query: Query, region: String) -> Result<Vec<CatalogItem>, String> {
    if key.trim().is_empty() {
        return Err("Enter a YouTube Data API key in Settings first.".into());
    }
    let region = region.trim().to_ascii_uppercase();
    if region.len() != 2 || !region.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("Region must be a two-letter ISO code, e.g. ID.".into());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not initialize the HTTPS client.")?;
    let common = [
        ("part", "snippet"),
        ("maxResults", "25"),
        ("regionCode", region.as_str()),
        ("key", key.trim()),
    ];
    let response = match &query {
        Query::Search(q) => client
            .get("https://www.googleapis.com/youtube/v3/search")
            .query(&common)
            .query(&[
                ("type", "video"),
                ("videoCategoryId", "10"),
                ("q", q.as_str()),
            ])
            .send(),
        Query::Charts => client
            .get("https://www.googleapis.com/youtube/v3/videos")
            .query(&common)
            .query(&[("chart", "mostPopular"), ("videoCategoryId", "10")])
            .send(),
    }
    .map_err(|_| "Network request failed. Check your internet connection.")?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            400 => "Google rejected the request or API key.",
            403 => "Access denied: check API enablement, key restrictions or quota.",
            429 => "API rate limit reached. Try again later.",
            _ => "The catalog provider returned an error.",
        }
        .into());
    }
    // Avoid retaining or logging API response URLs that may include a key.
    let mut bytes = Vec::new();
    response
        .take(5_000_001)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the response.")?;
    if bytes.len() > 5_000_000 {
        return Err("Response is too large.".into());
    }
    match query {
        Query::Search(_) => {
            let r: Response<SearchItem> =
                serde_json::from_slice(&bytes).map_err(|_| "Unexpected catalog response.")?;
            Ok(r.items
                .into_iter()
                .filter(|x| valid_video_id(&x.id.video_id))
                .map(|x| CatalogItem {
                    id: x.id.video_id,
                    title: clean(x.snippet.title),
                    creator: clean(x.snippet.channel_title),
                })
                .collect())
        }
        Query::Charts => {
            let r: Response<VideoItem> =
                serde_json::from_slice(&bytes).map_err(|_| "Unexpected catalog response.")?;
            Ok(r.items
                .into_iter()
                .filter(|x| valid_video_id(&x.id))
                .map(|x| CatalogItem {
                    id: x.id,
                    title: clean(x.snippet.title),
                    creator: clean(x.snippet.channel_title),
                })
                .collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_url_only() {
        assert!(valid_video_id("abcdefghijk"));
        assert!(!valid_video_id("../../evil"));
    }
    #[test]
    fn escaped_titles() {
        assert_eq!(clean("A &amp; B".into()), "A & B");
    }
}
