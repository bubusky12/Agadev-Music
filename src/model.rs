use lofty::{
    prelude::{Accessor, AudioFile, TaggedFileExt},
    read_from_path,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub seconds: f32,
}
impl Track {
    pub fn read(path: PathBuf) -> Result<Self, String> {
        let path = fs::canonicalize(&path).map_err(|e| format!("File is unavailable: {e}"))?;
        if !path.is_file() || !supported(&path) {
            return Err("Unsupported local audio format.".into());
        }
        let filename = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut t = Self {
            path,
            title: filename,
            artist: "Unknown artist".into(),
            album: "Local library".into(),
            seconds: 0.0,
        };
        if let Ok(file) = read_from_path(&t.path) {
            t.seconds = file.properties().duration().as_secs_f32();
            if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
                if let Some(s) = tag.title() {
                    t.title = s.into_owned();
                }
                if let Some(s) = tag.artist() {
                    t.artist = s.into_owned();
                }
                if let Some(s) = tag.album() {
                    t.album = s.into_owned();
                }
            }
        }
        Ok(t)
    }
    pub(super) fn search_text(&self) -> String {
        format!("{} {} {}", self.title, self.artist, self.album).to_lowercase()
    }
}

pub fn supported(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "mp4" | "aiff" | "alac"
    )
}

/// Traverse only a folder the user explicitly selected, skipping links and junctions.
/// The limits bound scanning large directory trees; no background scan runs at startup.
pub fn scan_folder(root: PathBuf) -> (Vec<Track>, usize, bool) {
    const MAX_FILES: usize = 5_000;
    const MAX_ENTRIES: usize = 100_000;
    let mut dirs = vec![root];
    let mut tracks = Vec::new();
    let mut skipped = 0;
    let mut entries = 0;
    while let Some(dir) = dirs.pop() {
        let Ok(iter) = fs::read_dir(dir) else {
            skipped += 1;
            continue;
        };
        for entry in iter {
            if tracks.len() >= MAX_FILES || entries >= MAX_ENTRIES {
                return (tracks, skipped, true);
            }
            entries += 1;
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                skipped += 1;
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                // Do not traverse Windows reparse points (e.g. junctions).
                if entry
                    .metadata()
                    .map_or(true, |m| m.file_attributes() & 0x400 != 0)
                {
                    continue;
                }
            }
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if kind.is_file() && supported(&entry.path()) {
                match Track::read(entry.path()) {
                    Ok(track) => tracks.push(track),
                    Err(_) => skipped += 1,
                }
            }
        }
    }
    (tracks, skipped, false)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<usize>,
}
/// What was playing when the app was last open.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Session {
    /// Identifies the exact full save that a playback checkpoint belongs to.
    pub generation: u64,
    pub listening_progress: crate::wrapped::Progress,
    pub queue: Vec<usize>,
    pub manual_count: usize,
    pub before_shuffle: Option<Vec<usize>>,
    pub cursor: usize,
    pub current: Option<usize>,
    pub position: f32,
    pub shuffle: bool,
    pub(crate) repeat: crate::Repeat,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub links: std::collections::BTreeMap<String, usize>,
    pub tracks: Vec<Track>,
    pub favorites: Vec<usize>,
    pub playlists: Vec<Playlist>,
    pub playlist_folders: crate::playlist_folders::Folders,
    pub animated_transitions: bool,
    pub smart_playlists: Vec<crate::interface::smart_playlists::Rule>,
    pub listening: crate::wrapped::Listening,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) daily_mix: Option<crate::daily_mix::Saved>,
    pub mini_player: crate::interface::mini_player::Options,
    pub romanized: crate::romanized::Options,
    pub history: Vec<usize>,
    pub search_history: Vec<String>,
    /// Shuffle policy. The transport's on/off state lives in Session.
    pub smart_shuffle: bool,
    pub smart_autoplay: bool,
    pub volume: f32,
    pub output_device: Option<crate::devices::Choice>,
    pub light: bool,
    pub liquid_glass: bool,
    pub glass_version: crate::interface::liquid::GlassVersion,
    pub home: crate::home::Theme,
    pub home_layout: crate::home_layout::HomeLayout,
    pub glass_theme: crate::home::GlassTheme,
    pub performance: crate::performance::Options,
    pub keybinds: crate::keybinds::Bindings,
    pub accent: usize,
    pub gains: [f32; 10],
    pub crossfade: f32,
    pub gapless: bool,
    pub normalize_volume: bool,
    pub region: String,
    pub offline: bool,
    pub network_cache: bool,
    pub compact: bool,
    pub offsets: std::collections::BTreeMap<usize, f32>,
    /// Play online songs straight from the network instead of caching them first.
    pub stream: bool,
    pub cache_dir: Option<PathBuf>,
    pub discord: bool,
    pub discord_app_id: String,
    pub discord_style: crate::discord::Style,
    // Old libraries lack this marker. Do not reapply the preset after opt-out.
    #[serde(default)]
    pub discord_preset_applied: bool,
    /// The catalog's own cover address for streamed songs, by video ID.
    pub covers: std::collections::BTreeMap<String, String>,
    /// Catalog classification by YouTube ID. Absent on older installations.
    pub video_kinds: std::collections::BTreeMap<String, bool>,
    pub island_lyrics: bool,
    pub island_theme: crate::island_theme::Theme,
    pub island_position: Option<[f32; 2]>,
    /// Shrink to cover and title while the mouse is elsewhere.
    pub island_small: bool,
    pub island_scale: f32,
    pub island_opacity: f32,
    /// Only the unplayed catalog entries referenced by a queue need this data.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) queued_songs: std::collections::BTreeMap<usize, crate::lazy_queue::Song>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) queue_history: Vec<crate::queue_history::Entry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) favorite_queues: Vec<crate::queue_history::Favorite>,
    pub session: Option<Session>,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            links: Default::default(),
            tracks: vec![],
            favorites: vec![],
            playlists: vec![],
            playlist_folders: Default::default(),
            animated_transitions: true,
            smart_playlists: vec![],
            listening: Default::default(),
            daily_mix: None,
            mini_player: Default::default(),
            romanized: Default::default(),
            history: vec![],
            search_history: Vec::new(),
            smart_shuffle: true,
            smart_autoplay: true,
            volume: 0.75,
            output_device: None,
            light: false,
            liquid_glass: false,
            glass_version: Default::default(),
            home: Default::default(),
            home_layout: Default::default(),
            glass_theme: Default::default(),
            performance: Default::default(),
            keybinds: Default::default(),
            accent: 1,
            gains: [0.; 10],
            crossfade: 0.,
            gapless: true,
            normalize_volume: true,
            region: "ID".into(),
            offline: false,
            network_cache: true,
            stream: true,
            cache_dir: None,
            discord: true,
            discord_app_id: crate::discord::DEFAULT_ID.into(),
            discord_style: Default::default(),
            discord_preset_applied: true,
            covers: Default::default(),
            video_kinds: Default::default(),
            island_lyrics: true,
            island_theme: Default::default(),
            island_position: None,
            island_small: false,
            island_scale: 1.0,
            island_opacity: 1.0,
            queued_songs: Default::default(),
            queue_history: Vec::new(),
            favorite_queues: Vec::new(),
            session: None,
            compact: false,
            offsets: Default::default(),
        }
    }
}
const LIBRARY_BUFFER: usize = 64 * 1024;

// Keep the previous file readable until the replacement is complete. A second
// instance must never be able to rename this process's partially written data.
pub(super) fn write_replacement(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("data");
    let tmp = path.with_extension(format!("{extension}.{}.tmp", std::process::id()));
    let mut file = fs::File::create(&tmp)?;
    let result = write(&mut file);
    drop(file);
    let result = result.and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(crate) fn replace_json(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_replacement(path, |file| file.write_all(bytes))
}

impl Library {
    pub fn location() -> Option<PathBuf> {
        // Keep the legacy data path so the rename preserves existing collections.
        static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        if let Some(path) = PATH.get() {
            return Some(path.clone());
        }
        let dirs = directories::ProjectDirs::from("org", "Nocturne", "NocturneRS")?;
        Some(
            PATH.get_or_init(|| dirs.data_local_dir().join("library.json"))
                .clone(),
        )
    }
    pub fn load() -> Result<Self, String> {
        let p = Self::location().ok_or("Cannot find application data directory")?;
        Self::load_from(&p)
    }
    pub(crate) fn load_from(p: &Path) -> Result<Self, String> {
        match fs::read(p) {
            Ok(bytes) => {
                let mut lib: Self = serde_json::from_slice(&bytes).map_err(|e| {
                    format!("Library could not be read; original was not overwritten: {e}")
                })?;
                lib.apply_discord_preset();
                let len = lib.tracks.len();
                lib.links.retain(|_, id| *id < len);
                lib.favorites.retain(|i| *i < len);
                lib.history.retain(|i| *i < len);
                for p in &mut lib.playlists {
                    p.tracks.retain(|i| *i < len);
                }
                lib.volume = lib.volume.clamp(0.0, 1.0);
                lib.crossfade = lib.crossfade.clamp(0., 12.);
                for g in &mut lib.gains {
                    *g = g.clamp(-12., 12.);
                }
                crate::resume::recover(p, &mut lib);
                Ok(lib)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Library could not be opened: {e}")),
        }
    }
    pub(crate) fn save_to(&self, p: &Path) -> Result<(), String> {
        fs::create_dir_all(p.parent().ok_or("Missing data directory")?)
            .map_err(|e| e.to_string())?;
        // Stream compact JSON without allocating a second library-sized buffer.
        write_replacement(p, |file| {
            let mut out = BufWriter::with_capacity(LIBRARY_BUFFER, file);
            serde_json::to_writer(&mut out, self)?;
            out.flush()
        })
        .map_err(|e| e.to_string())
    }
    pub fn toggle_favorite(&mut self, id: usize) {
        if let Some(i) = self.favorites.iter().position(|x| *x == id) {
            self.favorites.remove(i);
        } else if id < self.tracks.len() {
            self.favorites.push(id);
        }
    }
    pub fn record(&mut self, id: usize) {
        self.history.retain(|i| *i != id);
        self.history.insert(0, id);
        self.history.truncate(100);
    }
    pub fn add(&mut self, t: Track) -> bool {
        if self.tracks.iter().any(|x| x.path == t.path) {
            false
        } else {
            self.tracks.push(t);
            true
        }
    }
}

pub fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
#[derive(Clone, Debug, PartialEq)]
pub struct Lyric {
    pub seconds: Option<f32>,
    pub text: String,
}

/// An LRC time stamp, mm:ss.xx.
pub fn stamp(seconds: f32) -> String {
    let cs = (seconds.max(0.0) * 100.0).round() as u32;
    format!("{:02}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}
/// Split off a trailing `<mm:ss.xx>`: the time a line stops being sung.
pub fn line_end(text: &str) -> (&str, Option<f32>) {
    let found = text.strip_suffix('>').and_then(|t| {
        let (body, time) = t.rsplit_once('<')?;
        let (m, s) = time.split_once(':')?;
        Some((body, m.parse::<f32>().ok()? * 60.0 + s.parse::<f32>().ok()?))
    });
    found.map_or((text, None), |(body, end)| (body, Some(end)))
}
pub fn parse_lyrics(input: &str) -> Vec<Lyric> {
    let mut timed = vec![];
    let mut plain = vec![];
    for line in input.lines() {
        let mut rest = line.trim();
        let mut times = vec![];
        while let Some(after) = rest.strip_prefix('[') {
            let Some((stamp, remaining)) = after.split_once(']') else {
                break;
            };
            let Some((m, s)) = stamp.split_once(':') else {
                break;
            };
            let (Ok(m), Ok(s)) = (m.parse::<f32>(), s.parse::<f32>()) else {
                break;
            };
            if !m.is_finite()
                || !s.is_finite()
                || m < 0.0
                || m > 10000.0
                || !(0.0..60.0).contains(&s)
            {
                break;
            }
            times.push(m * 60.0 + s);
            rest = remaining;
        }
        if !times.is_empty() {
            for t in times {
                timed.push(Lyric {
                    seconds: Some(t),
                    text: rest.trim().to_string(),
                });
            }
        } else if !rest.is_empty() && !rest.starts_with('[') {
            plain.push(Lyric {
                seconds: None,
                text: rest.to_string(),
            });
        }
    }
    if timed.is_empty() {
        plain
    } else {
        timed.sort_by(|a, b| a.seconds.unwrap().total_cmp(&b.seconds.unwrap()));
        timed
    }
}
pub fn local_lyrics(path: &Path) -> Vec<Lyric> {
    for ext in ["lrc", "txt"] {
        let p = path.with_extension(ext);
        if fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() <= 1_000_000) {
            if let Ok(s) = fs::read_to_string(&p) {
                return parse_lyrics(&s);
            }
        }
    }
    if let Ok(file) = read_from_path(path) {
        if let Some(text) = file
            .primary_tag()
            .or_else(|| file.first_tag())
            .and_then(|t| t.get_string(&lofty::tag::ItemKey::Lyrics))
        {
            if text.len() < 1_000_000 {
                return parse_lyrics(text);
            }
        }
    }
    vec![]
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_streaming_defaults_on_and_preserves_saved_choices() {
        assert!(Library::default().stream);
        let legacy: Library = serde_json::from_str("{}").unwrap();
        assert!(legacy.stream);
        for enabled in [false, true] {
            let saved: Library =
                serde_json::from_value(serde_json::json!({"stream": enabled})).unwrap();
            let restored: Library =
                serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
            assert_eq!(restored.stream, enabled);
        }
    }

    #[test]
    fn failed_partial_write_preserves_previous_library_and_removes_temp_file() {
        let dir = std::env::temp_dir().join(format!("agadev-write-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("library.json");
        let previous = br#"{"history":[]}"#;
        replace_json(&path, previous).unwrap();
        let failure = write_replacement(&path, |file| {
            file.write_all(b"{")?;
            assert_eq!(fs::read(&path)?, previous);
            Err(io::Error::other("interrupted"))
        });
        assert!(failure.is_err());
        assert_eq!(fs::read(&path).unwrap(), previous);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn compact_library_round_trips_a_multibuffer_legacy_save() {
        let dir = std::env::temp_dir().join(format!("agadev-compact-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("library.json");
        let mut lib = Library::default();
        for i in 0..3500 {
            lib.tracks.push(Track {
                path: format!("local/{i}.wav").into(),
                title: format!("Judul {i} — 音楽"),
                artist: "Artist".into(),
                album: "Album".into(),
                seconds: 180.0,
            });
        }
        lib.offsets.insert(1, -0.35);
        lib.session = Some(Session {
            current: Some(1),
            cursor: 1,
            position: 23.5,
            queue: (0..lib.tracks.len()).collect(),
            ..Default::default()
        });
        let pretty = serde_json::to_vec_pretty(&lib).unwrap();
        fs::write(&path, &pretty).unwrap();
        Library::load_from(&path).unwrap().save_to(&path).unwrap();
        let compact = fs::read(&path).unwrap();
        println!(
            "3500 tracks, pretty {} bytes, compact {} bytes",
            pretty.len(),
            compact.len()
        );
        assert!(compact.len() > LIBRARY_BUFFER && compact.len() < pretty.len());
        assert_eq!(compact, serde_json::to_vec(&lib).unwrap());
        let restored = Library::load_from(&path).unwrap();
        assert_eq!(restored.tracks, lib.tracks);
        assert_eq!(restored.offsets, lib.offsets);
        assert_eq!(restored.session.unwrap().queue, lib.session.unwrap().queue);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lrc_multi_timestamp() {
        let l = parse_lyrics("[ar:Artist]\n[00:15.50][01:20.00] Hello\n[00:03.00] Start");
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].seconds, Some(3.0));
        assert_eq!(l[1].seconds, Some(15.5));
        assert_eq!(l[2].text, "Hello");
    }
    #[test]
    fn plain_lyrics() {
        assert_eq!(parse_lyrics("One\nTwo")[1].text, "Two");
    }
    #[test]
    fn clock_format() {
        assert_eq!(clock(185.9), "3:05");
    }
    #[test]
    fn favorites_toggle() {
        let mut l = Library::default();
        l.tracks.push(Track {
            path: "x.wav".into(),
            title: "X".into(),
            artist: "Y".into(),
            album: "Z".into(),
            seconds: 2.0,
        });
        l.toggle_favorite(0);
        assert_eq!(l.favorites, vec![0]);
        l.toggle_favorite(0);
        assert!(l.favorites.is_empty());
    }
}

// Parse Enhanced LRC markers while keeping whitespace and unmarked text intact.
pub fn words(text: &str, start: f32) -> Vec<(f32, &str)> {
    let mut parts = Vec::new();
    let mut time = start;
    let mut from = 0;
    for (index, _) in text.match_indices('<') {
        let Some((stamp, _)) = text[index + 1..].split_once('>') else {
            break;
        };
        let Some((m, s)) = stamp.split_once(':') else {
            continue;
        };
        let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<f32>()) else {
            continue;
        };
        if !(0.0..60.).contains(&s) || m > 10000 {
            continue;
        }
        if index > from {
            parts.push((time, &text[from..index]));
        }
        time = m as f32 * 60. + s;
        from = index + stamp.len() + 2;
    }
    if from < text.len() {
        parts.push((time, &text[from..]));
    }
    parts
}
impl Library {
    pub fn suggestions(&self) -> Vec<usize> {
        use std::collections::{HashMap, HashSet};
        let mut weights: HashMap<&str, usize> = HashMap::new();
        let mut exclude = HashSet::new();
        for &id in self.history.iter().take(12).chain(self.favorites.iter()) {
            if let Some(t) = self.tracks.get(id) {
                exclude.insert(id);
                if t.artist != "Unknown artist" {
                    *weights.entry(&t.artist).or_default() += 1;
                }
            }
        }
        // Keep only the eight winners and preserve library order for ties.
        let mut best = Vec::with_capacity(8);
        for (i, t) in self.tracks.iter().enumerate() {
            let Some(&weight) = weights.get(t.artist.as_str()) else {
                continue;
            };
            if exclude.contains(&i) {
                continue;
            }
            let at = best.partition_point(|&(score, _)| score >= weight);
            if at < 8 {
                best.truncate(7);
                best.insert(at, (weight, i));
            }
        }
        best.into_iter().map(|(_, i)| i).collect()
    }
}
#[test]
fn enhanced_timing() {
    assert_eq!(
        words("<00:00.00>One <00:01.50>two", 0.),
        vec![(0., "One "), (1.5, "two")]
    );
    assert_eq!(words("Hello <invalid>", 3.), vec![(3., "Hello <invalid>")]);
}
#[test]
fn personal_mix_only_from_library() {
    let mut l = Library::default();
    for artist in ["A", "B", "A"] {
        l.tracks.push(Track {
            artist: artist.into(),
            path: PathBuf::new(),
            title: String::new(),
            album: String::new(),
            seconds: 0.,
        })
    }
    l.history.push(0);
    assert_eq!(l.suggestions(), vec![2]);
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    #[test]
    fn selected_folder_includes_nested_audio_not_other_files() {
        let root = std::env::temp_dir().join(format!(
            "agadev-scan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("album")).unwrap();
        fs::write(root.join("Artist - One.wav"), []).unwrap();
        fs::write(root.join("album").join("Artist - Two.FLAC"), []).unwrap();
        fs::write(root.join("notes.txt"), []).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();
        let (tracks, skipped, limited) = scan_folder(root.clone());
        fs::remove_dir_all(root).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(skipped, 0);
        assert!(!limited);
    }
}
