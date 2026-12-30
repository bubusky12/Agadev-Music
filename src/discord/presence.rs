//! Format the Discord activity while preserving previously saved styles.
use super::*;
use egui::Ui;
use serde::{Deserialize, Serialize};

// Discord member list uses the activity name unless we select Details (2).
const STATUS_DETAILS: u8 = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Picture {
    #[default]
    Logo,
    Cover,
    None,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Target {
    #[default]
    Off,
    Music,
    Video,
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Button {
    target: Target,
    label: String,
    url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    listening: bool,
    #[serde(default)]
    name: String,
    details: String,
    state: String,
    picture: Picture,
    icon: String,
    tooltip: String,
    pub(super) timer: bool,
    pub(super) local: bool,
    buttons: [Button; 2],
}
impl Default for Style {
    fn default() -> Self {
        Self {
            listening: true,
            name: "Music".into(),
            details: "{title}".into(),
            state: "by {artist}".into(),
            picture: Picture::Cover,
            icon: "agadev".into(),
            tooltip: String::new(),
            timer: true,
            local: true,
            buttons: [
                Button {
                    target: Target::Music,
                    label: "Play on Music".into(),
                    url: String::new(),
                },
                Button::default(),
            ],
        }
    }
}

impl Library {
    pub(crate) fn apply_discord_preset(&mut self) {
        if self.discord_preset_applied {
            return;
        }
        self.discord_preset_applied = true;
        let unset = self.discord_app_id.trim().is_empty();
        if unset {
            self.discord_app_id = DEFAULT_ID.into();
            self.discord = true;
        }
        if self.discord_app_id.trim() != DEFAULT_ID {
            return;
        }
        let s = &mut self.discord_style;
        if s.name.is_empty() {
            s.name = "Music".into();
        }
        // Upgrade only the old stock logo, tooltip and original first button.
        // Keep custom links, privacy choices and hand-written text intact.
        if s.picture == Picture::Logo && s.icon == "agadev" && s.tooltip == "AgaDev Music" {
            s.picture = Picture::Cover;
            s.tooltip.clear();
            let first = &mut s.buttons[0];
            if matches!(first.target, Target::Music | Target::Off)
                && first.label == "Dengarkan di YouTube Music"
                && first.url.is_empty()
                && s.details == "{title}"
                && s.state == "by {artist}"
            {
                first.target = Target::Music;
                first.label = "Play on Music".into();
            }
        }
    }
}

fn https(text: &str) -> Option<String> {
    let text = text.trim();
    if text.chars().any(char::is_whitespace) {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.as_str().len() <= 512)
        .then(|| url.to_string())
}

// Substitute only in the template. Braces in a song title are literal.
fn format_line(template: &str, track: &Track, online: bool, length: i64) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((prefix, tail)) = rest.split_once('{') {
        out.push_str(prefix);
        let Some((tag, after)) = tail.split_once('}') else {
            out.push('{');
            rest = tail;
            break;
        };
        match tag {
            "title" => out.push_str(&track.title),
            "artist" => out.push_str(&track.artist),
            "album" => out.push_str(&track.album),
            "duration" => out.push_str(&clock(length.max(0) as f32)),
            "source" => out.push_str(if online { "YouTube Music" } else { "Lokal" }),
            _ => {
                out.push('{');
                out.push_str(tag);
                out.push('}');
            }
        }
        rest = after;
    }
    out.push_str(rest);
    let mut result: String = out
        .trim()
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(128)
        .collect();
    if result.chars().count() == 1 {
        result.push('\u{2800}');
    }
    result
}

impl Button {
    fn render(&self, video: Option<&str>) -> Option<Value> {
        let label = self.label.trim();
        if label.is_empty() || label.chars().count() > 32 {
            return None;
        }
        let url = match self.target {
            Target::Off => return None,
            Target::Music => format!("https://music.youtube.com/watch?v={}", video?),
            Target::Video => format!("https://www.youtube.com/watch?v={}", video?),
            Target::Custom => https(&self.url)?,
        };
        Some(json!({"label":label,"url":url}))
    }
}

impl Style {
    pub(super) fn activity(
        &self,
        track: &Track,
        video: Option<&str>,
        saved_cover: Option<&str>,
        start: i64,
        length: i64,
    ) -> Value {
        let video = video.filter(|id| stream::video_id(id));
        let line = |s: &str| format_line(s, track, video.is_some(), length);
        let mut a = json!({"type":if self.listening{2}else{0},"instance":false});
        if !self.name.trim().is_empty() {
            a["name"] = json!(self.name.trim());
        }
        for (key, template) in [("details", &self.details), ("state", &self.state)] {
            let value = line(template);
            if !value.is_empty() {
                a[key] = json!(value);
            }
        }
        // Keep the full card's name and respect the user's title template.
        if self.listening && a.get("details").is_some() {
            a["status_display_type"] = json!(STATUS_DETAILS);
        }
        if self.picture != Picture::None {
            let image = match (self.picture, video) {
                (Picture::Cover, Some(id)) => saved_cover
                    .and_then(art::catalog_cover)
                    .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
                _ => self.icon.trim().to_ascii_lowercase(),
            };
            a["assets"] = json!({"large_image":image});
            let tooltip = line(&self.tooltip);
            if !tooltip.is_empty() {
                a["assets"]["large_text"] = json!(tooltip);
            }
        }
        if self.timer && length > 0 {
            a["timestamps"] = json!({"start":start,"end":start+length});
        }
        let buttons: Vec<_> = self
            .buttons
            .iter()
            .filter_map(|b| b.render(video))
            .collect();
        if !buttons.is_empty() {
            a["buttons"] = Value::Array(buttons);
        }
        a
    }
}

impl App {
    pub(crate) fn discord_settings(&mut self, ui: &mut Ui) {
        const LABEL: &str = "Discord Rich Presence";
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(LABEL).strong().size(18.));
            let (rect, mut response) = ui.allocate_exact_size(Vec2::new(66., 28.), Sense::click());
            if response.clicked() {
                self.library.discord = !self.library.discord;
                // An older, disabled installation may have no valid ID saved.
                if self.library.discord && !valid_id(self.library.discord_app_id.trim()) {
                    self.library.discord_app_id = DEFAULT_ID.into();
                }
                self.save();
                self.update_discord();
                response.mark_changed();
            }
            let on = self.library.discord;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), on, LABEL)
            });
            let visuals = ui.style().interact(&response);
            let (fill, ink) = if on {
                (self.accent(), Color32::from_rgb(18, 22, 32))
            } else {
                (visuals.bg_fill, visuals.fg_stroke.color)
            };
            let painter = ui.painter();
            painter.rect_filled(rect, 14., fill);
            if response.hovered() || response.has_focus() {
                painter.rect_stroke(rect, 14., visuals.fg_stroke, egui::StrokeKind::Inside);
            }
            let center = rect.center();
            let side = if on { 1. } else { -1. };
            painter.circle_filled(center + Vec2::new(side * 19., 0.), 9., ink);
            painter.text(
                center - Vec2::new(side * 11., 0.),
                Align2::CENTER_CENTER,
                if on { "ON" } else { "OFF" },
                FontId::proportional(13.),
                ink,
            );
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track() -> Track {
        Track {
            path: PathBuf::from("D:/private/clip.mp3"),
            title: "夜空".into(),
            artist: "Aga".into(),
            album: "Biru".into(),
            seconds: 210.,
        }
    }
    #[test]
    fn music_preset_shows_cover_title_artist_timer_and_link() {
        let lib = Library::default();
        assert!(lib.discord);
        assert_eq!(lib.discord_app_id, "1406926960248225822");
        assert!(valid_id(&lib.discord_app_id));
        let saved = "https://yt3.googleusercontent.com/album=w60-h60-l90-rj?private=1";
        let a = lib
            .discord_style
            .activity(&track(), Some("abcdefghijk"), Some(saved), 100, 210);
        assert_eq!(
            a,
            json!({
                "type": 2, "name": "Music", "instance": false, "status_display_type": 2,
                "details":"夜空", "state":"by Aga",
                "timestamps":{"start":100,"end":310},
                "assets":{"large_image":"https://yt3.googleusercontent.com/album=w640-h640-l90-rj"},
                "buttons":[{"label":"Play on Music","url":"https://music.youtube.com/watch?v=abcdefghijk"}]
            })
        );
        let next = lib.discord_style.activity(
            &track(),
            Some("abcdefghij2"),
            Some("https://unknown.example/secret"),
            100,
            210,
        );
        assert_eq!(
            next["assets"]["large_image"],
            "https://i.ytimg.com/vi/abcdefghij2/hqdefault.jpg"
        );
        assert_eq!(
            next["buttons"][0]["url"],
            "https://music.youtube.com/watch?v=abcdefghij2"
        );
    }

    #[test]
    fn member_list_follows_the_song_without_renaming_the_profile_card() {
        let mut song = track();
        let mut style = Style::default();
        for title in ["Bilang I Love You", "Shy Smith"] {
            song.title = title.into();
            let a = style.activity(&song, None, None, 0, 210);
            assert_eq!(a["status_display_type"], 2);
            assert_eq!(a["details"], title);
            assert_eq!(a["name"], "Music");
        }
        style.details = "Lagu pribadi".into();
        let private = style.activity(&song, None, None, 0, 210);
        assert_eq!(private["details"], "Lagu pribadi");
        assert!(!private.to_string().contains("Shy Smith"));
        song.album.clear();
        style.details = "{album}".into();
        let empty = style.activity(&song, None, None, 0, 210);
        assert!(empty.get("status_display_type").is_none());
    }

    #[test]
    fn upgrades_old_logo_and_off_button_only_once() {
        let mut lib: Library = serde_json::from_value(json!({
            "discord":true,"discord_app_id":DEFAULT_ID,
            "discord_style":{"picture":"Logo","icon":"agadev","tooltip":"AgaDev Music",
                "buttons":[{"target":"Off","label":"Dengarkan di YouTube Music"},{}]}
        }))
        .unwrap();
        lib.apply_discord_preset();
        assert!(lib.discord);
        assert_eq!(lib.discord_style, Style::default());
        lib.discord = false;
        lib.discord_style.buttons[0].target = Target::Off;
        lib.discord_style.name.clear();
        let mut again: Library =
            serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        again.apply_discord_preset();
        assert!(!again.discord);
        assert_eq!(again.discord_style, lib.discord_style);
    }

    #[test]
    fn unconfigured_install_gets_default_id_and_custom_settings_survive() {
        let mut lib: Library =
            serde_json::from_str(r#"{"discord":false,"discord_app_id":""}"#).unwrap();
        lib.apply_discord_preset();
        assert!(lib.discord);
        assert_eq!(lib.discord_app_id, DEFAULT_ID);
        let mut custom: Library = serde_json::from_value(json!({
            "discord":false,"discord_app_id":"123456789012345678",
            "discord_style":{"local":false,"details":"Hi","picture":"None"}
        }))
        .unwrap();
        let original = custom.discord_style.clone();
        custom.apply_discord_preset();
        assert!(!custom.discord);
        assert_eq!(custom.discord_app_id, "123456789012345678");
        assert_eq!(custom.discord_style, original);
    }

    #[test]
    fn old_libraries_and_new_settings_round_trip() {
        let mut lib: Library =
            serde_json::from_str(r#"{"discord":true,"discord_app_id":"123456789012345678"}"#)
                .unwrap();
        assert_eq!(lib.discord_style, Style::default());
        lib.discord_style.details = "{artist} • {title}".into();
        lib.discord_style.local = false;
        lib.discord_style.buttons[1] = Button {
            target: Target::Custom,
            label: "Agadev".into(),
            url: "https://example.org/".into(),
        };
        let again: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        assert_eq!(again.discord_style, lib.discord_style);
        assert_eq!(again.discord_app_id, lib.discord_app_id);
        assert!(again.discord);
    }

    #[test]
    fn templates_handle_unicode_and_do_not_expand_metadata_twice() {
        let mut song = track();
        song.title = "Musik {artist}".into();
        assert_eq!(
            format_line(
                "{title} / {album} / {artist} / {source} / {duration}",
                &song,
                true,
                210
            ),
            "Musik {artist} / Biru / Aga / YouTube Music / 3:30"
        );
        assert_eq!(format_line("{source}", &song, false, 0), "Lokal");
        assert_eq!(
            format_line(&"夜".repeat(150), &song, true, 0)
                .chars()
                .count(),
            128
        );
    }
    #[test]
    fn artwork_and_buttons_follow_the_track_without_exposing_local_paths() {
        let mut style = Style::default();
        style.picture = Picture::Cover;
        style.buttons[1] = Button {
            target: Target::Custom,
            label: "My site".into(),
            url: "https://example.org/profile".into(),
        };
        let online = style.activity(&track(), Some("abcdefghijk"), None, 100, 210);
        assert_eq!(
            online["assets"]["large_image"],
            "https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg"
        );
        assert_eq!(online["buttons"].as_array().unwrap().len(), 2);
        let local = style.activity(&track(), None, None, 100, 210);
        assert_eq!(local["assets"]["large_image"], "agadev");
        assert_eq!(local["buttons"].as_array().unwrap().len(), 1);
        assert_eq!(local["buttons"][0]["label"], "My site");
        assert!(!local.to_string().contains("private"));
    }
    #[test]
    fn minimal_status_omits_hidden_fields() {
        let style = Style {
            listening: false,
            name: String::new(),
            details: "Lagi santai".into(),
            state: String::new(),
            picture: Picture::None,
            timer: false,
            buttons: Default::default(),
            ..Default::default()
        };
        let shown = style.activity(&track(), Some("abcdefghijk"), None, 100, 210);
        assert_eq!(
            shown,
            json!({"type":0,"instance":false,"details":"Lagi santai"})
        );
    }
    #[test]
    fn invalid_links_never_reach_the_activity() {
        let mut style = Style::default();
        style.buttons[0].target = Target::Custom;
        for url in [
            "",
            "javascript:alert(1)",
            "file:///private",
            "http://example.com",
            "https://secret@example.com",
        ] {
            style.buttons[0].url = url.into();
            assert!(style
                .activity(&track(), None, None, 0, 0)
                .get("buttons")
                .is_none());
        }
        style.buttons[0].url = "https://example.com".into();
        assert_eq!(
            style.activity(&track(), None, None, 0, 0)["buttons"][0]["url"],
            "https://example.com/"
        );
    }

    #[test]
    fn settings_only_show_the_toggle_and_preserve_saved_preferences() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.discord_app_id = "123456789012345678".into();
        app.library.discord_style.local = false;
        let saved = app.library.discord_style.clone();
        let ctx = egui::Context::default();
        app.theme(&ctx);
        let draw = |app: &mut App, events| {
            let out = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.discord_settings(ui));
                },
            );
            let mut labels = Vec::new();
            let mut target = None;
            for shape in &out.shapes {
                if let egui::Shape::Text(t) = &shape.shape {
                    labels.push(t.galley.text());
                    if matches!(t.galley.text(), "ON" | "OFF") {
                        target = Some(t.visual_bounding_rect().center());
                    }
                }
            }
            assert_eq!(
                labels,
                [
                    "Discord Rich Presence",
                    if app.library.discord { "ON" } else { "OFF" }
                ]
            );
            target.unwrap()
        };
        for enabled in [false, true] {
            let pos = draw(&mut app, vec![]);
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(&mut app, vec![egui::Event::PointerMoved(pos), click(true)]);
            draw(&mut app, vec![click(false)]);
            assert_eq!(app.library.discord, enabled);
            let mut restored: Library =
                serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
            restored.apply_discord_preset();
            assert_eq!(restored.discord, enabled);
            assert_eq!(restored.discord_app_id, "123456789012345678");
            assert_eq!(restored.discord_style, saved);
        }
    }
}
