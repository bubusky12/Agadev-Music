use crate::model;
// Catalog and direct audio metadata. The audio visitor is separate from Google login.
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{json, Value as V};
use std::{io::Read, sync::Mutex, time::Duration};
use url::Url;
#[path = "radio.rs"]
pub(super) mod radio;
#[path = "search_suggestions.rs"]
pub(super) mod suggestions;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Song,
    Album,
    Artist,
    Playlist,
    Video,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Song => "Songs",
            Self::Album => "Albums",
            Self::Artist => "Artists",
            Self::Playlist => "Playlists",
            Self::Video => "Videos",
        }
    }
    fn filter(self) -> &'static str {
        match self {
            Self::Song => "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Self::Album => "EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Self::Artist => "EgWKAQIgAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            Self::Playlist => "EgeKAQQoADgBahIQAxAEEAkQDhAKEAUQERAQEBU%3D",
            Self::Video => "EgWKAQIQAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: Kind,
    pub image: String,
    pub shelf: String,
}
impl Item {
    pub fn song(&self) -> bool {
        matches!(self.kind, Kind::Song | Kind::Video)
    }
    pub fn url(&self) -> Option<String> {
        if !valid(&self.id) {
            return None;
        }
        let suffix = match self.kind {
            Kind::Song | Kind::Video if self.id.len() == 11 => format!("watch?v={}", self.id),
            Kind::Artist => format!("channel/{}", self.id),
            Kind::Playlist => format!(
                "playlist?list={}",
                self.id.strip_prefix("VL").unwrap_or(&self.id)
            ),
            Kind::Album => format!("browse/{}", self.id),
            _ => return None,
        };
        Some(format!("https://music.youtube.com/{suffix}"))
    }
}
pub fn valid(s: &str) -> bool {
    (2..=180).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Home,
    Explore,
    Releases,
    Charts,
    ForYou,
    RecentlyDiscovered,
    ArtistMix,
    Search(String, Option<Kind>),
    Browse(String, String),
    Google(String),
    MyLists,
    Likes,
}
impl Request {
    pub fn name(&self) -> String {
        match self {
            Self::Home => "Home".into(),
            Self::Explore => "Explore".into(),
            Self::Releases => "New releases".into(),
            Self::Charts => "Charts".into(),
            Self::ForYou => "Musik Untukmu".into(),
            Self::RecentlyDiscovered => "Recently Discovered".into(),
            Self::ArtistMix => "Artist Mix".into(),
            Self::Search(q, _) | Self::Google(q) => q.clone(),
            Self::Browse(_, t) => t.clone(),
            Self::MyLists => "Your YouTube playlists".into(),
            Self::Likes => "Liked videos".into(),
        }
    }
    pub fn private(&self) -> bool {
        matches!(self, Self::MyLists | Self::Likes)
    }
}
pub fn client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(18))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("AgadevMusic/0.3 (Desktop)")
        .build()
        .map_err(|_| "Cannot initialize HTTPS".into())
}
pub fn bytes(r: RequestBuilder, max: u64) -> Result<Vec<u8>, String> {
    let response = r
        .send()
        .map_err(|_| "Could not reach the service. Check the connection and try again.")?;
    let code = response.status();
    if !code.is_success() {
        return Err(match code.as_u16() {
            401 => "Session expired. Sign in again.".into(),
            403 => "Access denied. Check permissions or API quota.".into(),
            429 => "Too many requests. Try again later.".into(),
            _ => format!("Service returned HTTP {}", code.as_u16()),
        });
    }
    let mut data = Vec::new();
    response
        .take(max + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Incomplete response.")?;
    if data.len() as u64 > max {
        return Err("Response too large.".into());
    }
    Ok(data)
}
pub fn json_response(b: RequestBuilder) -> Result<V, String> {
    serde_json::from_slice(&bytes(b, 10_000_000)?).map_err(|_| "Invalid metadata response.".into())
}
pub fn parse_link(s: &str) -> Option<Request> {
    let u = Url::parse(s.trim()).ok()?;
    if u.scheme() != "https"
        || !matches!(
            u.host_str()?,
            "music.youtube.com" | "www.youtube.com" | "youtube.com" | "m.youtube.com"
        )
    {
        return None;
    }
    let id = match u.path() {
        "/playlist" | "/watch" => format!("VL{}", u.query_pairs().find(|(k, _)| k == "list")?.1),
        path => path
            .strip_prefix("/browse/")
            .or_else(|| path.strip_prefix("/channel/"))?
            .to_string(),
    };
    valid(&id).then_some(Request::Browse(id, "YouTube Music".into()))
}
pub fn fetch(req: &Request, region: &str, key: String) -> Result<Vec<Item>, String> {
    let gl = region.trim().to_ascii_uppercase();
    if gl.len() != 2 || !gl.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("Enter a two-letter region, e.g. ID.".into());
    }
    if crate::web::handles(req) {
        return crate::web::load(req);
    }
    if req.private() {
        return Err("Silakan pilih Sign in with Google terlebih dahulu.".into());
    }
    if let Request::Google(q) = req {
        let query = if q.is_empty() {
            crate::catalog::Query::Charts
        } else {
            crate::catalog::Query::Search(q.clone())
        };
        return crate::catalog::fetch(key, query, gl).map(|v| {
            v.into_iter()
                .map(|v| Item {
                    image: format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", v.id),
                    id: v.id,
                    title: v.title,
                    subtitle: v.creator,
                    kind: Kind::Video,
                    shelf: "YouTube".into(),
                })
                .collect()
        });
    }
    let body = match req {
        Request::Home => json!({"browseId":"FEmusic_home"}),
        Request::Explore => json!({"browseId":"FEmusic_explore"}),
        Request::Releases => json!({"browseId":"FEmusic_new_releases_albums"}),
        Request::Charts => {
            json!({"browseId":"FEmusic_charts","params":"sgYPRkVtdXNpY19leHBsb3Jl","formData":{"selectedValues":[gl]}})
        }
        Request::Browse(id, _) if valid(id) => json!({"browseId":id}),
        Request::Search(q, Some(k)) => json!({"query":q,"params":k.filter()}),
        Request::Search(q, None) => json!({"query":q}),
        _ => return Err("Invalid catalog request".into()),
    };
    let path = if body.get("query").is_some() {
        "search"
    } else {
        "browse"
    };
    let v = web_remix(path, body, &gl)?;
    let mut results = parse(&v);
    if matches!(req, Request::Search(_, Some(Kind::Video))) {
        for item in results.iter_mut().filter(|item| item.song()) {
            item.kind = Kind::Video;
        }
    }
    if results.is_empty() && v.get("contents").is_none() {
        return Err(
            "YouTube Music did not return catalog data. Try the official API in Settings.".into(),
        );
    }
    Ok(results)
}
fn web_remix(path: &str, mut body: V, gl: &str) -> Result<V, String> {
    const VERSION: &str = "1.20261006.10.00";
    body["context"] = json!({"client":{"clientName":"WEB_REMIX","clientVersion":VERSION,"gl":gl,"hl":"en","platform":"DESKTOP"}});
    json_response(
        client()?
            .post(format!(
                "https://music.youtube.com/youtubei/v1/{path}?prettyPrint=false"
            ))
            .header("Origin", "https://music.youtube.com")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", VERSION)
            .json(&body),
    )
}
/// First value stored under `key` anywhere in the response that passes `ok`.
fn find<'a>(v: &'a V, key: &str, ok: &dyn Fn(&V) -> bool) -> Option<&'a V> {
    match v {
        V::Object(m) => m
            .get(key)
            .filter(|x| ok(x))
            .or_else(|| m.values().find_map(|x| find(x, key, ok))),
        V::Array(a) => a.iter().find_map(|x| find(x, key, ok)),
        _ => None,
    }
}
/// A direct audio address for one video.
pub struct AudioUrl {
    pub url: String,
    pub agent: &'static str,
    pub seconds: f32,
}
// The client yt-dlp uses when it has no JavaScript runtime: its addresses need no
// signature solving. YouTube may change this at any time; yt-dlp is the fallback.
const PLAYER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const PLAYER_VERSION: &str = "1.02";

// Only called from streaming workers. Serialize visitor requests so a late
// denial from prefetch cannot discard a session already refreshed by playback.
fn cached_visitor(
    cache: &Mutex<Option<String>>,
    rejected: Option<&str>,
    fetch: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let mut id = cache.lock().ok()?;
    if id.is_none() || id.as_deref() == rejected {
        *id = fetch().filter(|value| !value.trim().is_empty());
    }
    id.clone()
}

fn visitor(rejected: Option<&str>) -> Option<String> {
    static ID: Mutex<Option<String>> = Mutex::new(None);
    cached_visitor(&ID, rejected, || {
        let v = web_remix("visitor_id", json!({}), "US").ok()?;
        v["responseContext"]["visitorData"]
            .as_str()
            .map(str::to_owned)
    })
}
fn parse_player(v: &V, video: &str) -> Result<AudioUrl, String> {
    let status = &v["playabilityStatus"];
    if status["status"].as_str() != Some("OK") {
        let why = status["reason"].as_str().unwrap_or("tidak bisa diputar");
        return Err(format!("YouTube: {why}"));
    }
    if v["videoDetails"]["videoId"].as_str() != Some(video) {
        return Err("YouTube membalas dengan video lain.".into());
    }
    let url = v["streamingData"]["adaptiveFormats"]
        .as_array()
        .and_then(|formats| formats.iter().find(|f| f["itag"].as_u64() == Some(140)))
        .and_then(|f| f["url"].as_str())
        .ok_or("Tidak ada alamat audio langsung.")?;
    Ok(AudioUrl {
        url: url.into(),
        agent: PLAYER_AGENT,
        seconds: v["videoDetails"]["lengthSeconds"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0),
    })
}
pub(super) fn audio_url(video: &str) -> Result<(AudioUrl, impl Fn() -> Option<String>), String> {
    let original = visitor(None);
    let found = player_url(video, original.as_deref())?;
    let video = video.to_owned();
    let refresh = move || {
        let fresh = visitor(original.as_deref())?;
        player_url(&video, Some(&fresh)).ok().map(|a| a.url)
    };
    Ok((found, refresh))
}

fn player_url(video: &str, visitor: Option<&str>) -> Result<AudioUrl, String> {
    let mut body = json!({
        "videoId": video, "contentCheckOk": true, "racyCheckOk": true,
        "context": {"client": {
            "clientName": "VISIONOS", "clientVersion": PLAYER_VERSION,
            "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
            "osName": "visionOS", "osVersion": "26.5.23O471",
            "userAgent": PLAYER_AGENT, "hl": "en",
        }},
    });
    if let Some(id) = visitor {
        body["context"]["client"]["visitorData"] = json!(id);
    }
    let mut request = client()?
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", PLAYER_AGENT)
        .header("X-YouTube-Client-Name", "101")
        .header("X-YouTube-Client-Version", PLAYER_VERSION)
        .json(&body);
    if let Some(id) = visitor {
        request = request.header("X-Goog-Visitor-Id", id);
    }
    parse_player(&json_response(request)?, video)
}
#[cfg(test)]
#[test]
fn player_response_gives_the_aac_address() {
    let v = json!({
        "playabilityStatus": {"status": "OK"},
        "videoDetails": {"videoId": "abcdefghijk", "lengthSeconds": "201"},
        "streamingData": {"adaptiveFormats": [
            {"itag": 251, "url": "https://x/opus"}, {"itag": 140, "url": "https://x/aac"}]},
    });
    let found = parse_player(&v, "abcdefghijk").unwrap();
    assert_eq!(
        (found.url.as_str(), found.seconds),
        ("https://x/aac", 201.0)
    );
    assert!(parse_player(&v, "otherotherx").is_err());
    let no = json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in"}});
    assert!(parse_player(&no, "abcdefghijk")
        .err()
        .unwrap()
        .contains("Sign in"));
}

/// The lyrics YouTube Music has for exactly this video.
pub struct Lyrics {
    pub text: String,
    /// True if `text` is LRC with line start and end times.
    pub timed: bool,
}
fn lyrics_page(video: &str) -> Option<String> {
    let next = web_remix("next", json!({ "videoId": video }), "US").ok()?;
    let page = find(&next, "browseId", &|x| {
        x.as_str().is_some_and(|s| s.starts_with("MPLY"))
    })?;
    page.as_str().map(str::to_owned)
}
/// Timed lines are only given to the mobile app's client identity.
fn timed_lrc(v: &V) -> Option<String> {
    let rows = find(v, "timedLyricsData", &V::is_array)?.as_array()?;
    let ms = |v: &V| {
        v.as_str()
            .and_then(|s| s.parse::<f32>().ok())
            .or_else(|| v.as_f64().map(|n| n as f32))
    };
    let lines: Vec<String> = rows
        .iter()
        .filter_map(|row| {
            let text = row["lyricLine"].as_str()?.replace(['\n', '<', '>'], " ");
            let range = &row["cueRange"];
            let start = ms(&range["startTimeMilliseconds"])? / 1000.0;
            let end = ms(&range["endTimeMilliseconds"])? / 1000.0;
            let text = text.trim();
            Some(if text.is_empty() || text == "♪" || end <= start {
                format!("[{}]{text}", model::stamp(start))
            } else {
                format!("[{}]{text}<{}>", model::stamp(start), model::stamp(end))
            })
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}
pub fn lyrics(video: &str) -> Option<Lyrics> {
    let page = lyrics_page(video)?;
    let body = json!({
        "browseId": page,
        "context": {"client": {"clientName": "ANDROID_MUSIC", "clientVersion": "7.21.50", "hl": "en"}},
    });
    let mobile = client().ok().and_then(|c| {
        let url = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";
        json_response(c.post(url).json(&body)).ok()
    });
    if let Some(text) = mobile.as_ref().and_then(timed_lrc) {
        return Some(Lyrics { text, timed: true });
    }
    let web = web_remix("browse", json!({ "browseId": page }), "US").ok()?;
    let shelf = find(&web, "musicDescriptionShelfRenderer", &|_| true)?;
    let text = label(&shelf["description"]);
    (!text.trim().is_empty()).then_some(Lyrics { text, timed: false })
}
#[cfg(test)]
#[test]
fn timed_lines_become_lrc() {
    let row = |text: &str, a: &str, b: &str| json!({"lyricLine": text, "cueRange": {"startTimeMilliseconds": a, "endTimeMilliseconds": b}});
    let v = json!({"x": {"timedLyricsData": [row("♪", "0", "9000"), row("first line", "9000", "12500")]}});
    assert_eq!(
        timed_lrc(&v).unwrap(),
        "[00:00.00]♪\n[00:09.00]first line<00:12.50>"
    );
}
fn label(v: &V) -> String {
    if let Some(s) = v["simpleText"].as_str() {
        return s.to_string();
    }
    v["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["text"].as_str())
        .collect()
}
// Only trust a watch endpoint for this exact ID. A row can contain
// unrelated endpoints for radio, recommendations or alternate versions.
fn video_type(v: &V, id: &str) -> Option<bool> {
    let endpoint = find(v, "watchEndpoint", &|w| {
        w["videoId"].as_str() == Some(id)
            && w["watchEndpointMusicSupportedConfigs"]["watchEndpointMusicConfig"]["musicVideoType"]
                .is_string()
    })?;
    match endpoint["watchEndpointMusicSupportedConfigs"]["watchEndpointMusicConfig"]
        ["musicVideoType"]
        .as_str()?
    {
        "MUSIC_VIDEO_TYPE_OMV"
        | "MUSIC_VIDEO_TYPE_UGC"
        | "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC" => Some(true),
        "MUSIC_VIDEO_TYPE_ATV" | "MUSIC_VIDEO_TYPE_PODCAST_EPISODE" => Some(false),
        _ => None,
    }
}

pub(super) fn legacy_video_type(id: &str) -> Option<bool> {
    let next = web_remix("next", json!({"videoId":id}), "US").ok()?;
    video_type(&next, id)
}

fn card(v: &V, shelf: &str) -> Option<Item> {
    let col = |i: usize| &v["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"];
    let title = if v["title"].is_null() {
        col(0)
    } else {
        &v["title"]
    };
    let name = label(title);
    if name.trim().is_empty() {
        return None;
    }
    let mut sub = label(&v["subtitle"]);
    if sub.is_empty() {
        sub = label(col(1));
    }
    let ep = if v["navigationEndpoint"].is_object() {
        &v["navigationEndpoint"]
    } else {
        &title["runs"][0]["navigationEndpoint"]
    };
    let browse = &ep["browseEndpoint"];
    let (id, kind) = if let Some(id) = browse["browseId"].as_str() {
        let kind = if id.starts_with("UC") {
            Kind::Artist
        } else if id.starts_with("VL") {
            Kind::Playlist
        } else if id.starts_with("MPRE")
            || browse["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]
                ["pageType"]
                .as_str()
                == Some("MUSIC_PAGE_TYPE_ALBUM")
        {
            Kind::Album
        } else {
            return None;
        };
        (id, kind)
    } else {
        let watch = &ep["watchEndpoint"];
        let id = v["playlistItemData"]["videoId"]
            .as_str()
            .or_else(|| watch["videoId"].as_str())?;
        if id.len() != 11 {
            return None;
        }
        let is_video = video_type(v, id)
            .unwrap_or_else(|| shelf.eq_ignore_ascii_case("Videos") || sub.starts_with("Video •"));
        (id, if is_video { Kind::Video } else { Kind::Song })
    };
    if !valid(id) {
        return None;
    }
    let image = ["thumbnail", "thumbnailRenderer"]
        .iter()
        .find_map(|k| {
            v[*k]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
                .as_array()?
                .iter()
                .rev()
                .find_map(|t| t["url"].as_str())
        })
        .unwrap_or_default()
        .to_string();
    Some(Item {
        id: id.into(),
        title: name,
        subtitle: sub,
        kind,
        image,
        shelf: shelf.into(),
    })
}
pub fn parse(v: &V) -> Vec<Item> {
    fn walk(v: &V, shelf: &str, out: &mut Vec<Item>) {
        if out.len() >= 200 {
            return;
        }
        if let Some(a) = v.as_array() {
            for x in a {
                walk(x, shelf, out)
            }
        }
        if let Some(m) = v.as_object() {
            for (k, x) in m {
                match k.as_str() {
                    "musicResponsiveListItemRenderer"
                    | "musicTwoRowItemRenderer"
                    | "musicCardShelfRenderer" => {
                        if let Some(t) = card(x, shelf) {
                            if !out.iter().any(|o| o.id == t.id) {
                                out.push(t)
                            }
                        }
                        if k == "musicCardShelfRenderer" {
                            walk(&x["contents"], shelf, out)
                        }
                    }
                    "musicCarouselShelfRenderer"
                    | "musicShelfRenderer"
                    | "musicPlaylistShelfRenderer"
                    | "gridRenderer" => {
                        let mut h =
                            label(&x["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"]);
                        if h.is_empty() {
                            h = label(&x["title"])
                        }
                        walk(&x["contents"], &h, out);
                        walk(&x["items"], &h, out)
                    }
                    "menu" | "overlay" | "trackingParams" | "navigationEndpoint"
                    | "responseContext" => (),
                    _ => walk(x, shelf, out),
                }
            }
        }
    }
    let mut out = vec![];
    walk(&v["contents"], "", &mut out);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_refresh_reuses_a_newer_visitor_for_late_denials() {
        let cache = Mutex::new(Some("old".to_string()));
        let current = cached_visitor(&cache, None, || panic!("unexpected request"));
        assert_eq!(current.as_deref(), Some("old"));
        let refreshed = cached_visitor(&cache, Some("old"), || Some("new".into()));
        assert_eq!(refreshed.as_deref(), Some("new"));
        for rejected in [Some("old"), None] {
            let next = cached_visitor(&cache, rejected, || panic!("duplicate refresh"));
            assert_eq!(next, refreshed);
        }
    }

    #[test]
    fn failed_session_refresh_drops_stale_visitor_for_manual_play() {
        let cache = Mutex::new(Some("old".to_string()));
        assert!(cached_visitor(&cache, Some("old"), || None).is_none());
        assert!(cached_visitor(&cache, None, || Some(" ".into())).is_none());
        let retried = cached_visitor(&cache, None, || Some("valid".into()));
        assert_eq!(retried.as_deref(), Some("valid"));
    }

    #[test]
    fn links_are_scoped() {
        assert!(parse_link("https://music.youtube.com/playlist?list=PL123").is_some());
        assert!(parse_link("https://music.youtube.com.evil.test/playlist?list=abc").is_none());
        assert!(parse_link("https://youtube.com/playlist?list=a%26evil").is_none());
    }
    #[test]
    fn video_metadata_is_scoped_to_the_matching_id() {
        let watch = |id: &str, kind: &str| {
            json!({"watchEndpoint":{
                "videoId":id, "watchEndpointMusicSupportedConfigs":{"watchEndpointMusicConfig":{"musicVideoType":kind}}
            }})
        };
        let row = json!({"title":{"simpleText":"Example"}, "playlistItemData":{"videoId":"abcdefghijk"},
            "overlay":watch("abcdefghijk", "MUSIC_VIDEO_TYPE_UGC"),
            "menu":watch("otherotherx", "MUSIC_VIDEO_TYPE_ATV")});
        assert_eq!(card(&row, "").unwrap().kind, Kind::Video);
        assert_eq!(video_type(&row, "otherotherx"), Some(false));
        assert_eq!(video_type(&row, "no_metadata"), None);
        assert_eq!(
            video_type(&watch("abcdefghijk", "MUSIC_VIDEO_TYPE_OMV"), "abcdefghijk"),
            Some(true)
        );
    }
    #[test]
    fn nested_catalog() {
        let t = json!({"contents":[{"musicTwoRowItemRenderer":{"title":{"runs":[{"text":"Artist"}]},"navigationEndpoint":{"browseEndpoint":{"browseId":"UCexample"}}}},{"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"abcdefghijk"},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Title"}]}}}]}}]});
        let result = parse(&t);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].kind, Kind::Artist);
        assert_eq!(result[1].title, "Title");
    }
    #[test]
    #[ignore = "optional public metadata requests"]
    fn live_metadata() {
        for req in [
            Request::Home,
            Request::Explore,
            Request::Charts,
            Request::Releases,
            Request::Search("piano".into(), None),
        ] {
            let rows = fetch(&req, "ID", String::new()).unwrap();
            println!("{}: {} results", req.name(), rows.len());
            assert!(!rows.is_empty());
        }
    }

    #[test]
    #[ignore = "public metadata requests for each search category"]
    fn live_collections() {
        for kind in [
            Kind::Song,
            Kind::Artist,
            Kind::Album,
            Kind::Playlist,
            Kind::Video,
        ] {
            let rows = fetch(
                &Request::Search("piano".into(), Some(kind)),
                "ID",
                String::new(),
            )
            .unwrap();
            println!(
                "{:?}: {} results, types {:?}",
                kind,
                rows.len(),
                rows.iter().take(3).map(|r| r.kind).collect::<Vec<_>>()
            );
            assert!(!rows.is_empty());
            if matches!(kind, Kind::Album | Kind::Playlist | Kind::Artist) {
                let item = rows.iter().find(|v| v.kind == kind).unwrap();
                let tracks = fetch(
                    &Request::Browse(item.id.clone(), item.title.clone()),
                    "ID",
                    String::new(),
                )
                .unwrap();
                println!("Opened {:?}: {} items", kind, tracks.len());
                assert!(!tracks.is_empty());
            }
        }
    }
}
