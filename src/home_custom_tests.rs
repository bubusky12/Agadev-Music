use super::*;
use crate::home_layout::Section::ListenAgain;

#[test]
fn hidden_home_shelves_are_excluded_from_new_queues_only() {
    let mut app = App::from_library(Library::default(), false, String::new());
    app.first = false;
    app.route = Some(Request::Home);
    let titles = ["Amber", "Hidden", "Blue"].map(String::from);
    app.library.home_layout.merge_shelves(&titles);
    app.library.home_layout.shelves.swap(0, 2);
    app.library.home_layout.shelves[1].visible = false;
    let songs: Vec<_> = titles
        .iter()
        .enumerate()
        .map(|(index, title)| Item {
            id: format!("shelf{index:06}"),
            title: format!("Song {index}"),
            subtitle: "Singer".into(),
            kind: Kind::Song,
            image: String::new(),
            shelf: title.clone(),
        })
        .collect();
    app.results = songs.clone().into();
    app.queue = (0..songs.len())
        .map(|i| app.catalog_track(&songs[i]).unwrap())
        .collect();
    let original = app.queue.clone();
    let groups = app.home_groups(&app.results.clone());
    assert_eq!(&*groups, &[vec![2], vec![0]]);
    let (order, pos) = app.catalog_order(&songs[0], original[0]);
    assert_eq!(order, [original[2], original[0]]);
    assert_eq!(pos, 1);
    assert_eq!(app.queue, original);
    app.route = Some(Request::Explore);
    assert_eq!(app.catalog_order(&songs[0], original[0]), (original, 0));
}

#[test]
fn empty_home_remains_editable_and_hidden_feed_avoids_network() {
    let mut lib = Library::default();
    for row in &mut lib.home_layout.rows {
        row.visible = false;
    }
    let mut app = App::from_library(lib, false, String::new());
    let ctx = egui::Context::default();
    app.theme(&ctx);
    app.go(&ctx, Request::Home);
    let size = vec2(1040., 640.);
    let frame = draw(&mut app, &ctx, size, vec![]);
    label(&frame, "Home masih kosong");
    assert!(app.pending.is_none());
    click(&mut app, &ctx, size, label(&frame, "Atur Home").center());
    draw(&mut app, &ctx, size, vec![]);
    let frame = draw(&mut app, &ctx, size, vec![]);
    assert!(app.home_custom.editing());
    label(&frame, "Bagian Home");
}

#[test]
fn sidebar_editor_filters_online_groups_and_can_restore_them() {
    let mut app = App::from_library(Library::default(), false, String::new());
    app.first = false;
    app.route = Some(Request::Home);
    let ctx = egui::Context::default();
    app.theme(&ctx);
    app.results = ["First shelf", "Second shelf"]
        .into_iter()
        .enumerate()
        .map(|(i, title)| Item {
            id: format!("shelf{i:06}"),
            kind: Kind::Song,
            title: format!("Song {i}"),
            subtitle: String::new(),
            image: String::new(),
            shelf: title.into(),
        })
        .collect::<Vec<_>>()
        .into();
    let size = vec2(1040., 640.);
    let frame = draw(&mut app, &ctx, size, vec![]);
    let home = label(&frame, "Home");
    let grip = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Circle(c)
                if c.radius == 2.1 && (c.center.y - home.center().y).abs() < 4. =>
            {
                Some(c.center)
            }
            _ => None,
        })
        .unwrap();
    for (action, hidden) in [("First shelf", true), ("Reset", false)] {
        click(&mut app, &ctx, size, grip);
        assert!(app.home_custom.editing());
        for label_text in ["Kategori YouTube", action, "Simpan"] {
            draw(&mut app, &ctx, size, vec![]);
            let mut frame = draw(&mut app, &ctx, size, vec![]);
            frame.shapes.reverse();
            click(&mut app, &ctx, size, label(&frame, label_text).center());
        }
        let frame = draw(&mut app, &ctx, size, vec![]);
        assert_eq!(has_text(&frame, "First shelf"), !hidden);
        label(&frame, "Second shelf");
        assert!(app.pending.is_none() && app.queue.is_empty());
    }
}

#[test]
fn home_editor_arrows_change_order_after_saving_and_survive_reload() {
    let mut lib = Library {
        offline: true,
        ..Default::default()
    };
    lib.tracks.push(Track {
        title: "First".into(),
        artist: "Amber".into(),
        album: String::new(),
        path: "tests/tone-plain.m4a".into(),
        seconds: 3.,
    });
    lib.history.push(0);
    let mut app = App::from_library(lib, false, String::new());
    let ctx = egui::Context::default();
    app.theme(&ctx);
    let size = vec2(1040., 640.);
    app.open_page(Page::Settings);
    for name in ["Home Customization", "↓", "Simpan"] {
        draw(&mut app, &ctx, size, vec![]);
        let frame = draw(&mut app, &ctx, size, vec![]);
        click(&mut app, &ctx, size, label(&frame, name).center());
    }
    let lib: Library = serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
    assert_eq!(lib.home_layout.rows[0].section, ListenAgain);
    let mut restored = App::from_library(lib, false, String::new());
    let frame = draw(&mut restored, &ctx, size, vec![]);
    assert!(label(&frame, "Listen again").top() < label(&frame, "Relax").top());
}

#[test]
fn home_sections_cancel_save_and_reset_offline_in_every_theme() {
    let size = vec2(1040., 640.);
    for theme in [None, Some(GlassVersion::V1), Some(GlassVersion::V2)] {
        let lib = Library {
            offline: true,
            discord: false,
            liquid_glass: theme.is_some(),
            glass_version: theme.unwrap_or_default(),
            tracks: vec![Track {
                path: "fixture.wav".into(),
                title: "Daybreak".into(),
                artist: "Amber".into(),
                album: String::new(),
                seconds: 180.,
            }],
            history: vec![0],
            ..Default::default()
        };
        let mut app = App::from_library(lib, false, String::new());
        app.first = false;
        let ctx = egui::Context::default();
        app.theme(&ctx);
        let press = |app: &mut App, text: &str| {
            let mut frame = draw(app, &ctx, size, vec![]);
            frame.shapes.reverse();
            click(app, &ctx, size, label(&frame, text).center());
        };

        for (edit, finish, visible) in [
            ("Listen again", "Batal", true),
            ("Listen again", "Simpan", false),
            ("Reset", "Simpan", true),
        ] {
            let before = app.library.home_layout.visible(ListenAgain);
            app.open_page(Page::Settings);
            press(&mut app, "Home Customization");
            draw(&mut app, &ctx, size, vec![]);
            let mut modal = draw(&mut app, &ctx, size, vec![]);
            // Prefer the modal over matching labels in the sidebar and Settings.
            modal.shapes.reverse();
            for section in [
                "Kategori suasana",
                "Listen again",
                "More from your artists",
                "YouTube Music",
                "Local library",
                "Favorites",
                "Recently Discovered",
            ] {
                label(&modal, section);
            }
            press(&mut app, edit);
            assert_eq!(app.library.home_layout.visible(ListenAgain), before);
            press(&mut app, finish);
            assert_eq!(app.library.home_layout.visible(ListenAgain), visible);
            let settings = draw(&mut app, &ctx, size, vec![]);
            assert!(!has_text(&settings, "Kategori suasana"));

            app.open_page(Page::Home);
            draw(&mut app, &ctx, size, vec![]);
            let home = draw(&mut app, &ctx, size, vec![]);
            assert_eq!(
                has_text(&home, "Listen again"),
                visible,
                "{theme:?} {finish}"
            );
            label(&home, "Daybreak");
            assert_eq!(app.library.history, [0]);
        }
    }
}
