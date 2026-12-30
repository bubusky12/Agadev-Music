// Discord Rich Presence ("Listening to …") over the local pipe of the Discord app.
// Activity updates go through the local client. Sharing can be disabled in Settings.
use super::*;
mod presence;
pub use presence::Style;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    time::{SystemTime, UNIX_EPOCH},
};

const INTERVAL: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_secs(15);
pub const DEFAULT_ID: &str = "1406926960248225822";

pub fn valid_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

#[derive(Clone)]
struct Update {
    app: String,
    /// None clears the status.
    activity: Option<Value>,
}
/// What is on show, to send only real changes.
#[derive(Clone, PartialEq)]
struct Shown {
    app: String,
    track: usize,
    title: String,
    artist: String,
    album: String,
    video: Option<String>,
    cover: Option<String>,
    style: Style,
    start: i64,
    length: i64,
}

#[derive(Default)]
pub struct State {
    tx: Option<mpsc::Sender<Update>>,
    shown: Option<Shown>,
}

fn write_frame(pipe: &mut impl Write, op: u32, body: &Value) -> std::io::Result<()> {
    let data = body.to_string().into_bytes();
    let mut frame = op.to_le_bytes().to_vec();
    frame.extend((data.len() as u32).to_le_bytes());
    frame.extend(data);
    pipe.write_all(&frame)?;
    pipe.flush()
}
/// Send one message and return Discord's answer, or why it refused.
fn exchange(pipe: &mut (impl Read + Write), op: u32, body: &Value) -> Result<(), String> {
    let lost = |_| "Sambungan ke Discord terputus.".to_string();
    write_frame(pipe, op, body).map_err(lost)?;
    let mut head = [0; 8];
    pipe.read_exact(&mut head).map_err(lost)?;
    let [a, b, c, d, e, f, g, h] = head;
    let (op, len) = (
        u32::from_le_bytes([a, b, c, d]),
        u32::from_le_bytes([e, f, g, h]) as usize,
    );
    if len > 64 * 1024 {
        return Err("Balasan Discord tidak dikenal.".into());
    }
    let mut data = vec![0; len];
    pipe.read_exact(&mut data).map_err(lost)?;
    let answer: Value = serde_json::from_slice(&data).unwrap_or_default();
    // Opcode 2 closes the pipe, for example when the application ID is wrong.
    if op == 2 || answer["evt"] == "ERROR" {
        let why = answer["message"]
            .as_str()
            .or_else(|| answer["data"]["message"].as_str())
            .unwrap_or("permintaan ditolak");
        return Err(format!("Discord: {why}"));
    }
    Ok(())
}

#[cfg(windows)]
type Pipe = std::fs::File;
#[cfg(test)]
fn open_pipe() -> Option<Pipe> {
    // Tests that play synthetic audio must never update a real Discord profile.
    None
}
#[cfg(all(windows, not(test)))]
fn open_pipe() -> Option<Pipe> {
    (0..10).find_map(|i| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{i}"))
            .ok()
    })
}
#[cfg(unix)]
type Pipe = std::os::unix::net::UnixStream;
#[cfg(all(unix, not(test)))]
fn open_pipe() -> Option<Pipe> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from);
    (0..10).find_map(|i| {
        let pipe = Pipe::connect(dir.join(format!("discord-ipc-{i}"))).ok()?;
        pipe.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        Some(pipe)
    })
}

fn send(connection: &mut Option<(String, Pipe)>, update: &Update) -> Result<(), String> {
    if connection.as_ref().is_some_and(|c| c.0 != update.app) {
        *connection = None;
    }
    if connection.is_none() {
        // Nothing to clear if nothing was ever shown.
        if update.activity.is_none() {
            return Ok(());
        }
        let mut pipe = open_pipe().ok_or("Discord tidak ditemukan. Buka aplikasi Discord.")?;
        exchange(&mut pipe, 0, &json!({"v": 1, "client_id": update.app}))?;
        *connection = Some((update.app.clone(), pipe));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
        .to_string();
    let message = json!({
        "cmd": "SET_ACTIVITY",
        "args": {"pid": std::process::id(), "activity": update.activity},
        "nonce": nonce,
    });
    let pipe = &mut connection.as_mut().ok_or("Tidak tersambung.")?.1;
    exchange(pipe, 1, &message).inspect_err(|_| *connection = None)
}

fn worker(rx: mpsc::Receiver<Update>) {
    let mut connection = None;
    let mut unsent: Option<Update> = None;
    loop {
        let received = match &unsent {
            Some(_) => rx.recv_timeout(RETRY),
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        match received {
            Ok(update) => unsent = Some(update),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // Only the newest state matters.
        while let Ok(update) = rx.try_recv() {
            unsent = Some(update);
        }
        let Some(update) = unsent.clone() else {
            continue;
        };
        if send(&mut connection, &update).is_ok() {
            unsent = None;
            // Discord limits how often the status may change.
            std::thread::sleep(INTERVAL);
        }
    }
}

impl App {
    /// Keep the Discord status in step with the player. Called every frame.
    pub(super) fn update_discord(&mut self) {
        let app_id = self.library.discord_app_id.trim();
        let style = &self.library.discord_style;
        let wanted = self.current.and_then(|i| {
            if !self.library.discord || !valid_id(app_id) || !self.playing() || self.reconnecting()
            {
                return None;
            }
            let track = self.library.tracks.get(i)?;
            let video = stream::id_ref(&track.path);
            if !style.local && video.is_none() {
                return None;
            }
            Some((i, track, video))
        });
        let Some((index, track, video)) = wanted else {
            if let (Some(old), Some(tx)) = (self.discord.shown.take(), &self.discord.tx) {
                let _ = tx.send(Update {
                    app: old.app,
                    activity: None,
                });
            }
            return;
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let start = now - self.position() as i64;
        let length = self.duration() as i64;
        let cover = video.and_then(|id| self.library.covers.get(id));
        // Only allocate the activity when a visible field has changed.
        if self.discord.shown.as_ref().is_some_and(|old| {
            old.app == app_id
                && old.track == index
                && old.title == track.title
                && old.artist == track.artist
                && old.album == track.album
                && old.video.as_deref() == video
                && old.cover.as_ref() == cover
                && old.style == *style
                && old.length == length
                && (!style.timer || (old.start - start).abs() <= 2)
        }) {
            return;
        }
        let app = app_id.to_owned();
        let shown = Shown {
            app: app.clone(),
            track: index,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            video: video.map(str::to_owned),
            cover: cover.cloned(),
            style: style.clone(),
            start,
            length,
        };
        let activity = style.activity(track, video, cover.map(String::as_str), start, length);
        let tx = self.discord.tx.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || worker(rx));
            tx
        });
        let _ = tx.send(Update {
            app,
            activity: Some(activity),
        });
        self.discord.shown = Some(shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake {
        reply: std::io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }
    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.reply.read(b)
        }
    }
    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.sent.write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    fn fake(op: u32, reply: Value) -> Fake {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, op, &reply).unwrap();
        Fake {
            reply: std::io::Cursor::new(bytes),
            sent: Vec::new(),
        }
    }
    #[test]
    fn builds_a_listening_status() {
        let track = Track {
            path: PathBuf::new(),
            title: "X".into(),
            artist: "Singer".into(),
            album: "Test".into(),
            seconds: 200.,
        };
        let a = Style::default().activity(&track, Some("abcdefghijk"), None, 1000, 200);
        assert_eq!(a["type"], 2);
        assert_eq!(a["state"], "by Singer");
        assert_eq!(a["timestamps"]["end"], 1200);
        assert!(a["details"].as_str().unwrap().chars().count() >= 2);
        assert!(a["buttons"][0]["url"]
            .as_str()
            .unwrap()
            .ends_with("abcdefghijk"));
        assert!(Style::default()
            .activity(&track, None, None, 0, 0)
            .get("buttons")
            .is_none());
        assert!(valid_id("123456789012345678") && !valid_id("abc"));
    }
    #[test]
    fn frames_messages_and_reports_refusals() {
        let mut ok = fake(1, json!({"cmd": "DISPATCH", "evt": "READY"}));
        exchange(&mut ok, 0, &json!({"v": 1})).unwrap();
        assert_eq!(ok.sent[..8], [0, 0, 0, 0, 7, 0, 0, 0]);
        let mut closed = fake(2, json!({"code": 4000, "message": "Invalid Client ID"}));
        let e = exchange(&mut closed, 0, &json!({})).unwrap_err();
        assert!(e.contains("Invalid Client ID"), "{e}");
    }
}
