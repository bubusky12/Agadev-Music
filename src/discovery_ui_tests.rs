use super::*;

fn discovery_fixture(theme: Option<GlassVersion>) -> (App, egui::Context) {
    let mut lib = Library {
        offline: true,
        discord: false,
        liquid_glass: theme.is_some(),
        glass_version: theme.unwrap_or_default(),
        session: Some(Session {
            queue: vec![1],
            manual_count: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    for (path, title, artist) in [
        ("tests/tone-plain.m4a", "Daybreak", "Amber"),
        ("tests/tone-dash.m4a", "Evening", "Indigo"),
    ] {
        lib.tracks.push(Track {
            path: path.into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            seconds: 180.,
        });
    }
    lib.listening
        .record(crate::wrapped::local_date().date(), 0, 30, true);
    let app = App::from_library(lib, false, String::new());
    let ctx = egui::Context::default();
    app.theme(&ctx);
    (app, ctx)
}

fn preview_order(frame: &egui::FullOutput) -> [usize; 2] {
    if label(frame, "Daybreak").top() < label(frame, "Evening").top() {
        [0, 1]
    } else {
        [1, 0]
    }
}

#[test]
fn explore_discovery_tabs_work_offline_at_minimum_size_in_every_theme() {
    let size = vec2(1040., 640.);
    for theme in [None, Some(GlassVersion::V1), Some(GlassVersion::V2)] {
        let (mut app, ctx) = discovery_fixture(theme);
        let press = |app: &mut App, text: &str| {
            let frame = draw(app, &ctx, size, vec![]);
            click(app, &ctx, size, label(&frame, text).center());
            let frame = draw(app, &ctx, size, vec![]);
            assert_eq!(app.queue, [1], "{theme:?} after {text}");
            assert_eq!(app.manual_count, 1);
            assert!(app.current.is_none() && app.audio.is_none() && app.waiting.is_none());
            assert!(app.pending.is_none() && app.downloads.is_empty());
            frame
        };

        let tabs = press(&mut app, "Explore");
        assert_eq!(app.route, Some(Request::Explore));
        let recent = label(&tabs, "Recently Discovered");
        assert!(!recent.intersects(label(&tabs, "Artist Mix")));

        let recent = press(&mut app, "Recently Discovered");
        assert_eq!(app.route, Some(Request::RecentlyDiscovered));
        label(&recent, "Putar semua");
        label(&recent, "Daybreak");
        assert!(!has_text(&recent, "Evening"));
        let saved = press(&mut app, "Simpan playlist");
        label(&saved, "Tersimpan di Playlists");
        assert_eq!(app.library.playlists.len(), 1);
        assert_eq!(app.library.playlists[0].tracks, [0]);

        press(&mut app, "Artist Mix");
        assert_eq!(app.route, Some(Request::ArtistMix));
        let empty = press(&mut app, "Buat mix");
        assert!(!has_text(&empty, "Putar mix"));
        press(&mut app, "Amber");
        press(&mut app, "Indigo");
        let mix = press(&mut app, "Buat mix");
        label(&mix, "Putar mix");
        let order = preview_order(&press(&mut app, "Acak ulang"));
        assert_ne!(order, preview_order(&mix));
        let saved = press(&mut app, "Simpan playlist");
        label(&saved, "Tersimpan di Playlists");
        assert_eq!(app.library.playlists.len(), 2);
        assert_eq!(app.library.playlists[1].tracks, order);

        press(&mut app, "Recently Discovered");
        let reopened = press(&mut app, "Artist Mix");
        assert_eq!(preview_order(&reopened), order);
        press(&mut app, "Ubah artis");
        press(&mut app, "Amber");
        let edited = press(&mut app, "Buat mix");
        label(&edited, "Evening");
        assert!(!has_text(&edited, "Daybreak"));
        assert_eq!(app.library.playlists[1].tracks, order);
    }
}

#[test]
fn artist_picker_caps_selections_and_allows_replacement() {
    let (mut app, ctx) = discovery_fixture(Some(GlassVersion::V2));
    for artist in ["Cyan", "Gold", "Jade", "Violet"] {
        app.library.tracks.push(Track {
            artist: artist.into(),
            ..app.library.tracks[0].clone()
        });
    }
    app.go(&ctx, Request::ArtistMix);
    let size = vec2(1040., 640.);
    let mut frame = draw(&mut app, &ctx, size, vec![]);
    for artist in ["Amber", "Indigo", "Cyan", "Gold", "Jade", "Violet"] {
        click(&mut app, &ctx, size, label(&frame, artist).center());
        frame = draw(&mut app, &ctx, size, vec![]);
    }
    label(&frame, "5 / 5 artis");
    assert!(!has_text(&frame, "Violet  ×"));
    for button in ["Amber  ×", "Violet"] {
        click(&mut app, &ctx, size, label(&frame, button).center());
        frame = draw(&mut app, &ctx, size, vec![]);
    }
    label(&frame, "5 / 5 artis");
    label(&frame, "Violet  ×");
}
