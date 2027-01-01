use super::*;

#[path = "discovery_ui_tests.rs"]
mod discovery_ui_tests;
#[path = "home_custom_tests.rs"]
mod home_custom_tests;

fn draw(
    app: &mut App,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ctx| app.interface(ctx),
    )
}

fn label(frame: &egui::FullOutput, text: &str) -> Rect {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                let r = t.visual_bounding_rect();
                assert!(
                    s.clip_rect.expand(1.).contains_rect(r),
                    "{text}: {r:?} outside {:?}",
                    s.clip_rect
                );
                Some(r)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing {text}"))
}

fn click(app: &mut App, ctx: &egui::Context, size: Vec2, pos: egui::Pos2) {
    let btn = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(
        app,
        ctx,
        size,
        vec![egui::Event::PointerMoved(pos), btn(true)],
    );
    draw(app, ctx, size, vec![btn(false)]);
}

#[test]
fn old_libraries_stay_default_and_switching_restores_the_saved_appearance() {
    let lib: Library = serde_json::from_str(r#"{"offline":true,"light":true,"accent":3,"home":{"mode":"Color","color":[206,220,228],"animated":true}}"#).unwrap();
    let original = lib.home.clone();
    let mut app = App::from_library(lib, false, String::new());
    app.page = Page::Settings;
    let ctx = egui::Context::default();
    app.theme(&ctx);
    let size = vec2(1040., 640.);
    assert!(!app.liquid() && app.custom_page());
    let frame = draw(&mut app, &ctx, size, vec![]);
    click(
        &mut app,
        &ctx,
        size,
        label(&frame, "Liquid Glass V1").center(),
    );
    assert!(app.liquid() && !app.custom_page());
    assert_eq!(app.desktop_accent(), MINT);
    assert!(app.library.light && !ctx.style().visuals.dark_mode);
    assert_eq!(app.accent(), ACCENTS[3]);
    let bytes = serde_json::to_vec(&app.library).unwrap();
    let mut app = App::from_library(
        serde_json::from_slice(&bytes).unwrap(),
        false,
        String::new(),
    );
    assert!(app.liquid());
    app.mini = true;
    assert!(!app.liquid());
    assert_eq!(app.desktop_accent(), ACCENTS[3]);
    app.mini = false;
    app.page = Page::Settings;
    let frame = draw(&mut app, &ctx, size, vec![]);
    click(&mut app, &ctx, size, label(&frame, "Default").center());
    assert!(!app.liquid() && app.custom_page());
    assert_eq!(app.library.home, original);
    assert!(app.library.light && app.library.accent == 3);
}

#[test]
fn v1_libraries_keep_their_style_until_v2_is_selected_and_saved() {
    let old: Library = serde_json::from_str(r#"{"liquid_glass":true,"offline":true,"glass_theme":{"transparency":55,"backdrop":{"mode":"Color","color":[29,31,47]}}}"#).unwrap();
    let theme = old.glass_theme.clone();
    let mut app = App::from_library(old, false, String::new());
    assert!(app.liquid() && !app.liquid_v2());
    app.page = Page::Settings;
    let ctx = egui::Context::default();
    let size = vec2(1040., 640.);
    app.theme(&ctx);
    let frame = draw(&mut app, &ctx, size, vec![]);
    let v1 = label(&frame, "Liquid Glass V1");
    let v2 = label(&frame, "Liquid Glass V2");
    assert!(v1.right() < v2.left());
    click(&mut app, &ctx, size, v2.center());
    assert!(app.liquid_v2());
    let saved = serde_json::to_vec(&app.library).unwrap();
    let mut app = App::from_library(
        serde_json::from_slice(&saved).unwrap(),
        false,
        String::new(),
    );
    assert!(app.liquid_v2());
    assert_eq!(app.library.glass_theme, theme);
    app.mini = true;
    assert!(!app.liquid() && !app.liquid_v2());
    app.mini = false;
    app.page = Page::Settings;
    let frame = draw(&mut app, &ctx, size, vec![]);
    label(&frame, "Accent Editor");
    label(&frame, "Ketebalan tepi");
    label(&frame, "Transparansi kaca");
    label(&frame, "Kegelapan latar");
    click(
        &mut app,
        &ctx,
        size,
        label(&frame, "Liquid Glass V1").center(),
    );
    assert!(app.liquid() && !app.liquid_v2());
    assert_eq!(app.library.glass_theme, theme);
    let frame = draw(&mut app, &ctx, size, vec![]);
    click(&mut app, &ctx, size, label(&frame, "Default").center());
    assert!(!app.liquid() && !app.liquid_v2());
}

#[test]
fn v2_accent_editor_updates_player_and_round_trips_without_leaking_to_v1() {
    let (mut app, ctx) = now_fixture();
    app.page = Page::Settings;
    let size = vec2(1280., 800.);
    let frame = draw(&mut app, &ctx, size, vec![]);
    label(&frame, "Accent Editor");
    label(&frame, "Ketebalan tepi");
    label(&frame, "Transparansi kaca");
    let blue = Color32::from_rgb(119, 188, 255);
    let swatch = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.fill == blue && c.radius == 9. => Some(c.center),
            _ => None,
        })
        .expect("blue preset");
    let original = app.library.glass_theme.panel(Color32::WHITE);
    click(&mut app, &ctx, size, swatch);
    assert_eq!(app.desktop_accent(), blue);
    let frame = draw(&mut app, &ctx, size, vec![]);
    label(&frame, "#77BCFF");
    for name in ["Transparansi kaca", "Ketebalan tepi"] {
        let y = label(&frame, name).center().y;
        click(&mut app, &ctx, size, pos2(swatch.x + 33., y));
    }
    let glass = serde_json::to_value(&app.library.glass_theme).unwrap();
    assert!(glass["v2"]["transparency"].as_u64().unwrap() > 50);
    assert!(glass["v2"]["edge_quarters"].as_u64().unwrap() > 6);
    assert_eq!(glass["transparency"], 32);
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.fill == blue && r.rect.top() >= size.y - 90. && r.rect.width() > 100.
    )));
    let saved = serde_json::to_vec(&app.library).unwrap();
    let mut app = App::from_library(
        serde_json::from_slice(&saved).unwrap(),
        false,
        String::new(),
    );
    assert_eq!(app.desktop_accent(), blue);
    assert_eq!(
        serde_json::to_value(&app.library.glass_theme).unwrap(),
        glass
    );
    app.library.glass_version = GlassVersion::V1;
    assert_eq!(app.desktop_accent(), MINT);
    assert_eq!(app.library.glass_theme.panel(Color32::WHITE), original);
    app.page = Page::Settings;
    assert!(!has_text(
        &draw(&mut app, &ctx, size, vec![]),
        "Accent Editor"
    ));
    app.library.glass_version = GlassVersion::V2;
    let frame = draw(&mut app, &ctx, size, vec![]);
    click(
        &mut app,
        &ctx,
        size,
        label(&frame, "Reset aksen & kaca").center(),
    );
    assert_eq!(
        app.library.glass_theme.finish(),
        liquid_v2::Finish::default()
    );
}

#[test]
fn v2_custom_glass_preserves_legacy_transparency_and_bounds_the_border() {
    let old: home::GlassTheme = serde_json::from_str(r#"{"transparency":67}"#).unwrap();
    assert_eq!(old.finish(), liquid_v2::Finish::legacy(67));
    let theme: home::GlassTheme = serde_json::from_str(
        r#"{"transparency":67,"v2":{"accent":[55,160,230],"edge_quarters":255,"transparency":0}}"#,
    )
    .unwrap();
    assert_eq!(theme.panel(Color32::WHITE), old.panel(Color32::WHITE));
    let finish = theme.finish();
    assert_eq!(finish.accent(), Color32::from_rgb(55, 160, 230));
    let egui::Shape::Vec(parts) = finish.panel(
        Rect::from_min_size(pos2(0., 0.), vec2(200., 100.)),
        17,
        Color32::WHITE,
    ) else {
        panic!()
    };
    assert!(matches!(&parts[1], egui::Shape::Rect(r) if r.fill == Color32::WHITE));
    assert!(matches!(parts.last(), Some(egui::Shape::Rect(r)) if r.stroke.width == 3.));
}

#[test]
fn glass_controls_are_available_and_separate_from_default() {
    let mut app = App::from_library(
        Library {
            offline: true,
            liquid_glass: true,
            ..Default::default()
        },
        false,
        String::new(),
    );
    let ctx = egui::Context::default();
    app.theme(&ctx);
    app.page = Page::Settings;
    let size = vec2(1040., 640.);
    let before = app.library.home.clone();
    let frame = draw(&mut app, &ctx, size, vec![]);
    for field in [
        "Gambar",
        "Transparansi kaca",
        "Kegelapan latar",
        "Animated Background",
    ] {
        label(&frame, field);
    }
    click(
        &mut app,
        &ctx,
        size,
        label(&frame, "Dynamic Album Theme").center(),
    );
    assert!(
        serde_json::to_value(&app.library.glass_theme).unwrap()["dynamic_album"]
            .as_bool()
            .unwrap()
    );
    let frame = draw(&mut app, &ctx, size, vec![]);
    click(&mut app, &ctx, size, label(&frame, "Warna").center());
    let frame = draw(&mut app, &ctx, size, vec![]);
    label(&frame, "Warna kustom");
    click(
        &mut app,
        &ctx,
        size,
        label(&frame, "Animated Background").center(),
    );
    let frame = draw(&mut app, &ctx, size, vec![]);
    label(&frame, "Kecepatan");
    label(&frame, "Intensitas");
    let custom = app.library.glass_theme.clone();
    assert_ne!(custom, home::GlassTheme::default());
    click(&mut app, &ctx, size, label(&frame, "Default").center());
    let frame = draw(&mut app, &ctx, size, vec![]);
    assert!(!app.liquid());
    assert!(!frame
        .shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Transparansi kaca")));
    assert_eq!(app.library.home, before);
    assert_eq!(app.library.glass_theme, custom);
}

#[test]
fn rows_player_and_sidebar_work_at_minimum_and_wide_sizes() {
    for version in [GlassVersion::V1, GlassVersion::V2] {
        for (width, height) in [(1040., 640.), (1280., 800.), (1536., 1024.)] {
            let mut lib = Library {
                liquid_glass: true,
                glass_version: version,
                offline: true,
                ..Default::default()
            };
            lib.tracks.push(Track {
                title: "Seventeen".into(),
                artist: "JKT48".into(),
                album: "Demo".into(),
                seconds: 226.,
                path: "fixture.wav".into(),
            });
            lib.history.push(0);
            lib.session = Some(Session {
                current: Some(0),
                queue: vec![0],
                position: 64.,
                ..Default::default()
            });
            let mut app = App::from_library(lib, false, String::new());
            let ctx = egui::Context::default();
            app.theme(&ctx);
            app.page = Page::Home;
            let size = vec2(width, height);
            draw(&mut app, &ctx, size, vec![]);
            let frame = draw(&mut app, &ctx, size, vec![]);
            for text in [
                "Settings",
                "Import audio",
                "Agadev Music",
                "Listen again",
                "Seventeen",
                "1:04 / 3:46",
            ] {
                label(&frame, text);
            }
            let time = label(&frame, "1:04 / 3:46");
            assert!(time.left() > width / 2. && time.top() >= height - 76.);
            let duration = label(&frame, "3:46");
            let bars = indicator_bars(&frame);
            assert!(bars.iter().any(|bar| {
                bar.right() < duration.left() && (bar.center().y - duration.center().y).abs() < 8.
            }));
            assert!(bars.iter().all(|bar| bar.left() > width / 2.));
            let rail = if version == GlassVersion::V2 {
                Rect::from_min_size(pos2(31., height - 87.), vec2(width - 62., 3.))
            } else {
                Rect::from_min_size(pos2(0., height - 73.), vec2(width, 3.))
            };
            assert!(frame.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect == rail
            )));
            assert!(frame.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect.min == rail.min && r.fill == MINT
                    && (r.rect.width() - rail.width() * 64. / 226.).abs() < 1.
            )));
            click(&mut app, &ctx, size, rail.center());
            assert!(
                (app.position() - 113.).abs() < 3.,
                "seek at {width} landed at {}",
                app.position()
            );
            click(&mut app, &ctx, size, pos2(width / 2. - 144., height - 36.));
            assert_eq!(app.library.favorites, [0]);
            click(&mut app, &ctx, size, pos2(41., height - 36.));
            assert!(app.page == Page::NowPlaying);
        }
    }
}

#[test]
fn v2_filters_fit_and_the_artist_shelf_keeps_the_song_menu() {
    let mut lib = Library {
        liquid_glass: true,
        glass_version: GlassVersion::V2,
        offline: true,
        ..Default::default()
    };
    for n in 0..7 {
        lib.tracks.push(Track {
            title: format!("Track {n}"),
            artist: "Demo".into(),
            album: "Album".into(),
            seconds: 200.,
            path: format!("glass-demo-{n}.wav").into(),
        });
    }
    lib.history.push(0);
    let mut app = App::from_library(lib, false, String::new());
    let ctx = egui::Context::default();
    app.theme(&ctx);
    app.page = Page::Home;
    let size = vec2(1040., 640.);
    let frame = draw(&mut app, &ctx, size, vec![]);
    // Measure the laid-out text origin. The ink bounds of "Party" include
    // the descender of y, even on the same baseline as "Relax".
    let row_y = |text: &str| {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos.y),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {text}"))
    };
    assert_eq!(row_y("Relax"), row_y("Party"));
    let heading = label(&frame, "More from your artists");
    let a = label(&frame, "Track 1");
    let b = label(&frame, "Track 2");
    assert!(a.left() < b.left());
    assert_eq!(row_y("Track 1"), row_y("Track 2"));
    assert!(a.top() > heading.bottom() + 100.);
    let pos = a.center() - vec2(0., 80.);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Secondary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(
        &mut app,
        &ctx,
        size,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    draw(&mut app, &ctx, size, vec![button(false)]);
    let popup = draw(&mut app, &ctx, size, vec![]);
    label(&popup, "Add to queue");
    assert!(app.queue.is_empty());
}

fn indicator_bars(frame: &egui::FullOutput) -> Vec<Rect> {
    frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == MINT && (r.rect.width() - 2.6).abs() < 0.001 => {
                Some(r.rect)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn indicator_moves_only_while_playing_and_visible() {
    let ctx = egui::Context::default();
    let frame = |time, playing: bool, x| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(200., 80.))),
            time: Some(time),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                playback_indicator(ui, pos2(x, 40.), playing.then_some(rendering::MOTION), MINT);
            });
        })
    };
    let first = indicator_bars(&frame(0., true, 100.));
    let second = indicator_bars(&frame(0.1, true, 100.));
    assert_eq!(first.len(), 4);
    assert_eq!(second.len(), 4);
    assert_ne!(first, second);
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(a.center(), b.center());
    }
    let pause = indicator_bars(&frame(0.2, false, 100.));
    assert_eq!(pause.len(), 4);
    assert_eq!(pause, indicator_bars(&frame(0.3, false, 100.)));
    assert!(indicator_bars(&frame(0.4, true, 300.)).is_empty());
}

fn now_fixture() -> (App, egui::Context) {
    let mut lib = Library {
        liquid_glass: true,
        glass_version: GlassVersion::V2,
        offline: true,
        discord: false,
        ..Default::default()
    };
    for i in 0..6 {
        lib.tracks.push(Track {
            path: format!("test-now-{i}.wav").into(),
            title: format!("Track {i}"),
            artist: "Test artist".into(),
            album: "Album".into(),
            seconds: 226.,
        });
    }
    lib.session = Some(Session {
        current: Some(0),
        queue: (0..6).collect(),
        position: 64.,
        ..Default::default()
    });
    let mut app = App::from_library(lib, false, String::new());
    let ctx = egui::Context::default();
    app.theme(&ctx);
    app.open_page(Page::NowPlaying);
    (app, ctx)
}

fn has_text(frame: &egui::FullOutput, text: &str) -> bool {
    frame
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==text))
}

#[test]
fn v2_now_playing_controls_keep_lyrics_seek_and_back_navigation() {
    let (mut app, ctx) = now_fixture();
    app.lyrics.replace(model::parse_lyrics(
        "[00:44.00]Earlier\n[01:03.00]Current\n[01:12.00]Later",
    ));
    app.library.offsets.insert(0, 0.5);
    app.lyrics_online.source = "Local timing".into();
    let size = vec2(1280., 800.);
    draw(&mut app, &ctx, size, vec![]);
    let frame = draw(&mut app, &ctx, size, vec![]);
    let toggle = label(&frame, "Atur lirik").center();
    assert!(!has_text(&frame, "Asli"));
    let title = label(&frame, "Now Playing");
    let line = label(&frame, "Later");
    assert!(line.left() > size.x * 0.43 && line.bottom() < size.y - 90.);
    click(&mut app, &ctx, size, line.center());
    assert!((app.position() - 72.5).abs() < 0.1);
    click(&mut app, &ctx, size, toggle);
    let expanded = draw(&mut app, &ctx, size, vec![]);
    for item in [
        "Local timing",
        "Sinkronkan manual",
        "Asli",
        "Latin",
        "Asli + Latin",
    ] {
        label(&expanded, item);
    }
    assert!(expanded.shapes.iter().any(
        |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().starts_with("Offset "))
    ));
    click(&mut app, &ctx, size, toggle);
    let collapsed = draw(&mut app, &ctx, size, vec![]);
    assert!(!has_text(&collapsed, "Asli"));
    click(&mut app, &ctx, size, pos2(40., title.center().y));
    assert!(app.page == Page::Home);
    assert_eq!(app.current, Some(0));
}

#[test]
fn v2_missing_lyrics_preview_is_bounded_and_follows_queue() {
    let (mut app, ctx) = now_fixture();
    let size = vec2(1040., 640.);
    draw(&mut app, &ctx, size, vec![]);
    let frame = draw(&mut app, &ctx, size, vec![]);
    for text in [
        "Lirik tidak ditemukan.",
        "Up next",
        "Track 1",
        "Track 2",
        "Track 3",
    ] {
        label(&frame, text);
    }
    assert!(!has_text(&frame, "Track 4"));
    assert_eq!(app.queue, vec![0, 1, 2, 3, 4, 5]);
    app.queue.swap(2, 5);
    let moved = draw(&mut app, &ctx, size, vec![]);
    assert!(has_text(&moved, "Track 5") && !has_text(&moved, "Track 2"));
    app.show_queue = true;
    draw(&mut app, &ctx, size, vec![]);
    let queue = draw(&mut app, &ctx, size, vec![]);
    assert!(!has_text(&queue, "Up next"));
    assert!(label(&queue, "Lyrics").right() < label(&queue, "Smart Queue").left());
    app.lyrics.replace(model::parse_lyrics(
        "First untimed line\nSecond untimed line",
    ));
    let plain = draw(&mut app, &ctx, size, vec![]);
    label(&plain, "First untimed line");
    app.show_queue = false;
    app.library.glass_version = GlassVersion::V1;
    let v1 = draw(&mut app, &ctx, size, vec![]);
    assert!(has_text(&v1, "Close") && !has_text(&v1, "Atur lirik"));
    app.library.liquid_glass = false;
    let default = draw(&mut app, &ctx, size, vec![]);
    assert!(has_text(&default, "Close") && !has_text(&default, "Atur lirik"));
}

#[test]
fn v2_cover_supports_favorites_and_song_menu_with_long_titles() {
    let (mut app, ctx) = now_fixture();
    app.library.tracks[0].title =
        "The Long Way Home (Live Session at the Riverside) - Special Edition, Acoustic Version"
            .into();
    app.show_queue = true;
    let size = vec2(1040., 640.);
    draw(&mut app, &ctx, size, vec![]);
    let frame = draw(&mut app, &ctx, size, vec![]);
    let title = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.text().starts_with("The Long Way") && t.galley.rows.len() == 2 =>
            {
                Some(t.visual_bounding_rect())
            }
            _ => None,
        })
        .expect("long titles use two lines");
    assert!(title.bottom() < size.y - 110.);
    let heart = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Circle(c)
                if c.radius == 17. && c.center.y > title.top() && c.center.y < title.bottom() =>
            {
                Some(c.center)
            }
            _ => None,
        })
        .expect("favorite button beside title");
    assert!(heart.x > title.right());
    click(&mut app, &ctx, size, heart);
    assert_eq!(app.library.favorites, vec![0]);
    let point = pos2(160., 240.);
    let press = |pressed| egui::Event::PointerButton {
        pos: point,
        pressed,
        button: egui::PointerButton::Secondary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(
        &mut app,
        &ctx,
        size,
        vec![egui::Event::PointerMoved(point), press(true)],
    );
    draw(&mut app, &ctx, size, vec![press(false)]);
    let menu = draw(&mut app, &ctx, size, vec![]);
    assert!(has_text(&menu, "Add to queue"));
    assert_eq!(app.queue, vec![0, 1, 2, 3, 4, 5]);
}
