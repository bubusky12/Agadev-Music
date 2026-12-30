// The signed-in YouTube Music library, read the way the web player reads it.
// The browser profile keeps the Google session; this app only holds the cookies in memory.
use super::*;
use crate::music::{Item, Kind, Request};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::{
    path::Path,
    sync::RwLock,
    time::{SystemTime, UNIX_EPOCH},
};

const ORIGIN: &str = "https://music.youtube.com";
const VERSION: &str = "1.20261006.10.00";
const EXPIRED: &str = "Sesi Google berakhir. Klik Sign in with Google lagi.";

static COOKIE: RwLock<Option<String>> = RwLock::new(None);

fn profile() -> Option<PathBuf> {
    Some(Library::location()?.parent()?.join("youtube-login"))
}
fn marker() -> Option<PathBuf> {
    Some(profile()?.join("signed-in"))
}
/// True once the user has signed in, until they sign out.
pub fn active() -> bool {
    !cfg!(test) && marker().is_some_and(|m| m.is_file())
}

/// Run the sign-in window (in its own process) and keep the session it returns.
/// `silent` reuses the browser profile without showing anything.
pub fn sign_in(silent: bool) -> Result<(), String> {
    let dir = profile().ok_or("Folder data aplikasi tidak ditemukan.")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Tidak bisa menyiapkan login: {e}"))?;
    let exe = std::env::current_exe().map_err(|_| "Aplikasi tidak ditemukan.")?;
    let mut command = std::process::Command::new(exe);
    command.arg(login_window::FLAG).arg(&dir);
    if silent {
        command.arg("--silent");
    }
    let out = command
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Jendela login tidak bisa dibuka: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().last().unwrap_or_default();
    if let Some(cookie) = line.strip_prefix("cookie ") {
        if let Ok(mut held) = COOKIE.write() {
            *held = Some(cookie.to_owned());
        }
        let _ = std::fs::write(dir.join("signed-in"), "");
        Ok(())
    } else if let Some(error) = line.strip_prefix("failed ") {
        Err(format!(
            "Login gagal: {error} (pastikan Microsoft Edge WebView2 terpasang)"
        ))
    } else if silent {
        Err(EXPIRED.into())
    } else {
        Err("Login dibatalkan.".into())
    }
}
pub fn sign_out() {
    if let Ok(mut held) = COOKIE.write() {
        *held = None;
    }
    if let Some(marker) = marker() {
        let _ = std::fs::remove_file(marker);
    }
    // The browser can hold its files for a moment after closing.
    if let Some(dir) = profile() {
        std::thread::spawn(move || {
            for _ in 0..10 {
                if std::fs::remove_dir_all(&dir).is_ok() || !Path::new(&dir).exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
}

fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header
        .split("; ")
        .find_map(|c| c.strip_prefix(name)?.strip_prefix('='))
}
/// The proof Google's web clients send along with their cookies.
fn authorization(cookie: &str, time: u64) -> Option<String> {
    let parts: Vec<String> = [
        ("SAPISIDHASH", "SAPISID"),
        ("SAPISID1PHASH", "__Secure-1PAPISID"),
        ("SAPISID3PHASH", "__Secure-3PAPISID"),
    ]
    .iter()
    .filter_map(|(label, name)| {
        let secret = cookie_value(cookie, name)?;
        let hash = Sha1::digest(format!("{time} {secret} {ORIGIN}"));
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        Some(format!("{label} {time}_{hex}"))
    })
    .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key).or_else(|| m.values().find_map(|x| find(x, key))),
        Value::Array(a) => a.iter().find_map(|x| find(x, key)),
        _ => None,
    }
}
fn signed_out(v: &Value) -> bool {
    v["responseContext"]["serviceTrackingParams"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["params"].as_array().into_iter().flatten())
        .any(|p| p["key"] == "logged_in" && p["value"] == "0")
}

fn post(query: &str, mut body: Value) -> Result<Value, String> {
    let cookie = COOKIE.read().ok().and_then(|c| c.clone()).ok_or(EXPIRED)?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let authorization = authorization(&cookie, time).ok_or(EXPIRED)?;
    body["context"] = json!({"client": {"clientName": "WEB_REMIX", "clientVersion": VERSION, "hl": "en", "platform": "DESKTOP"}});
    let request = music::client()?
        .post(format!(
            "{ORIGIN}/youtubei/v1/browse?prettyPrint=false{query}"
        ))
        .header("Cookie", cookie)
        .header("Authorization", authorization)
        .header("Origin", ORIGIN)
        .header("X-Origin", ORIGIN)
        .header("X-Goog-AuthUser", "0")
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", VERSION)
        .json(&body);
    let response = music::json_response(request)?;
    if signed_out(&response) {
        return Err(EXPIRED.into());
    }
    Ok(response)
}

enum Next {
    Old(String),
    New(String),
}
/// The rows of one page of a list, and how to ask for the next one.
fn page(v: &Value) -> (Vec<Item>, Option<Next>) {
    // Stay inside the list itself, so suggestions below it are not mixed in.
    let list = [
        "musicPlaylistShelfRenderer",
        "musicPlaylistShelfContinuation",
        "gridRenderer",
        "gridContinuation",
        "appendContinuationItemsAction",
    ]
    .iter()
    .find_map(|key| find(v, key))
    .unwrap_or(v);
    let rows = ["contents", "items", "continuationItems"]
        .iter()
        .find_map(|key| list.get(key))
        .unwrap_or(list);
    let token = |v: &Value| v.as_str().map(str::to_owned);
    let next = find(list, "continuationCommand")
        .and_then(|c| token(&c["token"]))
        .map(Next::New)
        .or_else(|| {
            find(list, "nextContinuationData")
                .and_then(|c| token(&c["continuation"]))
                .map(Next::Old)
        });
    (music::parse(&json!({ "contents": rows })), next)
}

fn all_pages(browse: &str) -> Result<Vec<Item>, String> {
    let mut response = post("", json!({ "browseId": browse }))?;
    let mut items: Vec<Item> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..60 {
        let (rows, next) = page(&response);
        let before = items.len();
        items.extend(rows.into_iter().filter(|r| seen.insert(r.id.clone())));
        if items.len() == before {
            break;
        }
        // Keep what has arrived if a later page fails.
        let more = match next {
            Some(Next::New(t)) => post("", json!({ "continuation": t })),
            Some(Next::Old(t)) => {
                let t: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
                post(
                    &format!("&ctoken={t}&continuation={t}&type=next"),
                    json!({ "browseId": browse }),
                )
            }
            None => break,
        };
        match more {
            Ok(v) => response = v,
            Err(_) => break,
        }
    }
    Ok(items)
}

/// Requests that should use the signed-in session.
pub fn handles(req: &Request) -> bool {
    active()
        && match req {
            Request::MyLists | Request::Likes => true,
            Request::Browse(id, _) => id.starts_with("VL"),
            _ => false,
        }
}
pub fn load(req: &Request) -> Result<Vec<Item>, String> {
    let browse = match req {
        Request::MyLists => "FEmusic_liked_playlists",
        Request::Likes => "VLLM",
        Request::Browse(id, _) if music::valid(id) => id,
        _ => return Err("Invalid playlist".into()),
    };
    if COOKIE.read().is_ok_and(|c| c.is_none()) {
        sign_in(true)?;
    }
    let mut items = all_pages(browse).or_else(|e| {
        if e != EXPIRED {
            return Err(e);
        }
        // The browser profile may still have a newer session.
        sign_in(true)?;
        all_pages(browse)
    })?;
    if *req == Request::MyLists && !items.iter().any(|i| i.id == "VLLM") {
        items.insert(
            0,
            Item {
                id: "VLLM".into(),
                title: "Liked Music".into(),
                subtitle: "Lagu yang disukai".into(),
                image: String::new(),
                kind: Kind::Playlist,
                shelf: String::new(),
            },
        );
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signs_requests_like_the_web_client() {
        let cookie = "A=1; SAPISID=abc; __Secure-3PAPISID=def";
        let auth = authorization(cookie, 1700000000).unwrap();
        let expected: String = Sha1::digest("1700000000 abc https://music.youtube.com")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert!(auth.starts_with(&format!("SAPISIDHASH 1700000000_{expected} SAPISID3PHASH ")));
        assert_eq!(authorization("A=1", 1), None);
    }
    #[test]
    fn reads_library_pages_and_continuations() {
        let tile = |id: &str| {
            json!({"musicTwoRowItemRenderer": {"title": {"runs": [{"text": id}]},
                "navigationEndpoint": {"browseEndpoint": {"browseId": id}}}})
        };
        let first = json!({"contents": {"x": {"gridRenderer": {
            "items": [tile("VLPLone"), tile("VLPLtwo")],
            "continuations": [{"nextContinuationData": {"continuation": "abc"}}]}}}});
        let (rows, next) = page(&first);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, Kind::Playlist);
        assert!(matches!(next, Some(Next::Old(t)) if t == "abc"));
        let second = json!({"onResponseReceivedActions": [{"appendContinuationItemsAction": {
            "continuationItems": [tile("VLPLthree"), {"continuationItemRenderer": {
                "continuationEndpoint": {"continuationCommand": {"token": "more"}}}}]}}]});
        let (rows, next) = page(&second);
        assert_eq!(rows.len(), 1);
        assert!(matches!(next, Some(Next::New(t)) if t == "more"));
        let out = json!({"responseContext": {"serviceTrackingParams": [{"params": [{"key": "logged_in", "value": "0"}]}]}});
        assert!(signed_out(&out) && !signed_out(&first));
    }
}
