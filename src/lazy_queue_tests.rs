use super::*;

fn row(n: u8) -> Item {
    Item {
        id: format!("queue{n:06}"),
        kind: if n == 3 { Kind::Video } else { Kind::Song },
        title: format!("Track {n}"),
        subtitle: "Singer • Album".into(),
        image: String::new(),
        shelf: String::new(),
    }
}

fn catalog() -> (App, Vec<usize>) {
    let mut app = App::from_library(Library::default(), false, String::new());
    app.results = (0..4).map(row).collect::<Vec<_>>().into();
    let selected = app.catalog_track(&row(0)).unwrap();
    let (ids, pos) = app.catalog_order(&row(0), selected);
    assert_eq!((ids.len(), pos, ids[0]), (4, 0, selected));
    assert!(app.library.queued_songs.contains_key(&ids[3]));
    app.current = Some(selected);
    (app, ids)
}

#[test]
fn shuffled_session_restores_deferred_request_and_original_order() {
    let (mut app, ids) = catalog();
    let request = ids[3];
    app.library.queued_songs.get_mut(&request).unwrap().seconds = 123.;
    app.install_order(ids.clone(), 0, vec![request], true);
    app.save_session();
    let bytes = serde_json::to_vec(&app.library).unwrap();
    let lib = serde_json::from_slice(&bytes).unwrap();
    let mut restored = App::from_library(lib, false, String::new());
    assert_eq!(restored.queue, app.queue);
    assert_eq!(restored.current, app.current);
    assert_eq!(restored.pending_requests(), [request]);
    assert_eq!(
        restored.library.queue_meta(request),
        Some(("Track 3", "Singer"))
    );
    assert_eq!(restored.library.queue_video(request), Some("queue000003"));
    assert!(restored.library.queue_cover(request).is_some());
    restored.toggle_shuffle();
    assert_eq!(restored.queue, [ids[0], request, ids[1], ids[2]]);
    let id = restored.resolve_queued(request).unwrap();
    assert_eq!(restored.library.tracks[id].seconds, 123.);
}

#[test]
fn switching_catalogs_preserves_the_last_good_session_only_until_commit() {
    let (mut app, ids) = catalog();
    app.install_order(ids, 0, vec![], false);
    app.save_session();
    app.results = vec![row(5), row(6)].into();
    let real = app.catalog_track(&row(5)).unwrap();
    let (ids, pos) = app.catalog_order(&row(5), real);
    app.current = Some(real);
    app.install_order(ids, pos, vec![], false);
    let lib = serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
    let old = App::from_library(lib, false, String::new());
    assert_eq!(old.library.queue_video(old.queue[1]), Some("queue000001"));
    assert_eq!(old.library.queued_songs.len(), 3);
    app.save_session();
    assert_eq!(app.library.queued_songs.len(), 1);
    assert_eq!(app.library.queue_video(app.queue[1]), Some("queue000006"));
}

#[test]
fn resolving_a_repeat_updates_both_orders_without_duplicating_the_track() {
    let (mut app, mut ids) = catalog();
    let deferred = ids[3];
    ids.push(deferred);
    app.install_order(ids, 0, vec![], true);
    app.save_session();
    let count = app.library.tracks.len();
    let real = app.resolve_queued(deferred).unwrap();
    assert_eq!(app.library.tracks.len(), count + 1);
    assert!(app.library.video_kinds[&row(3).id]);
    assert!(!app.library.queued_songs.contains_key(&deferred));
    let session = app.library.session.as_ref().unwrap();
    for order in [
        &app.queue,
        app.before_shuffle.as_ref().unwrap(),
        &session.queue,
        session.before_shuffle.as_ref().unwrap(),
    ] {
        assert!(!order.contains(&deferred));
        assert_eq!(order.iter().filter(|&&id| id == real).count(), 2);
    }
    assert!(app.downloads.is_empty() && app.library.history.is_empty());
}

#[test]
fn clear_keeps_deferred_metadata_only_until_history_is_discarded() {
    let (mut app, ids) = catalog();
    app.install_order(ids, 0, vec![], false);
    let real = app.catalog_track(&row(3)).unwrap();
    app.enqueue(real);
    assert_eq!(app.queue.len(), 4);
    assert_eq!(app.pending_requests(), [real]);
    app.enqueue(real);
    assert_eq!(app.pending_requests(), [real, real]);
    app.clear_upcoming();
    assert_eq!(app.queue, [app.current.unwrap()]);
    assert_eq!(app.manual_count, 0);
    assert_eq!(app.library.queue_history.len(), 1);
    assert_eq!(app.library.queued_songs.len(), 2);
    app.clear_queue_history();
    assert!(app.library.queued_songs.is_empty());
}

#[test]
fn favorite_preserves_deferred_metadata_across_restart_until_removed() {
    let (mut app, ids) = catalog();
    app.install_order(ids.clone(), 0, vec![ids[3]], true);
    app.clear_upcoming();
    app.save_favorite_queue(Some(0), "Lari");
    app.clear_queue_history();
    assert_eq!(app.library.queued_songs.len(), 3);
    let bytes = serde_json::to_vec(&app.library).unwrap();
    let mut app = App::from_library(
        serde_json::from_slice(&bytes).unwrap(),
        false,
        String::new(),
    );
    assert!(app.library.queue_history.is_empty());
    let real = app.catalog_track(&row(3)).unwrap();
    app.restore_favorite_queue(0);
    assert!(app.shuffle && !app.playing());
    assert_eq!(app.pending_requests(), [real]);
    assert_eq!(
        app.before_shuffle.as_deref().unwrap(),
        [ids[0], real, ids[1], ids[2]]
    );
    assert_eq!(app.library.favorite_queues[0].name, "Lari");
    assert!(app.downloads.is_empty() && app.buffers.is_empty());
    app.clear_upcoming();
    app.clear_queue_history();
    assert_eq!(app.library.queued_songs.len(), 2);
    app.remove_favorite_queue(0);
    assert!(app.library.queued_songs.is_empty());
}

#[test]
fn archived_queue_survives_restart_and_reuses_newly_resolved_songs() {
    let (mut app, ids) = catalog();
    app.install_order(ids.clone(), 0, vec![], false);
    app.clear_upcoming();
    let bytes = serde_json::to_vec(&app.library).unwrap();
    let mut app = App::from_library(
        serde_json::from_slice(&bytes).unwrap(),
        false,
        String::new(),
    );
    let resolved = app.catalog_track(&row(2)).unwrap();
    app.restore_queue(0);
    assert_eq!(app.queue, [ids[0], ids[1], resolved, ids[3]]);
    assert_eq!(app.library.tracks.len(), 2);
    assert_eq!(app.library.queue_video(app.queue[3]), Some("queue000003"));
    app.clear_queue_history();
    assert_eq!(app.library.queued_songs.len(), 2);
    assert!(app.downloads.is_empty() && app.buffers.is_empty());
}

#[test]
fn catalog_keeps_linked_files_offline_and_filters_duplicates_and_invalid_rows() {
    let mut app = App::from_library(Library::default(), false, String::new());
    app.library.tracks.push(Track {
        path: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        title: "Local".into(),
        artist: "Local artist".into(),
        album: String::new(),
        seconds: 0.,
    });
    app.library.links.insert(row(1).id, 0);
    let selected = app.catalog_track(&row(0)).unwrap();
    let invalid = Item {
        id: "bad".into(),
        ..row(4)
    };
    let album = Item {
        kind: Kind::Album,
        ..row(5)
    };
    app.results = vec![row(1), row(0), row(1), row(2), row(2), invalid, album].into();
    let (ids, pos) = app.catalog_order(&row(0), selected);
    assert_eq!((&ids[..2], pos, ids.len()), (&[0, selected][..], 1, 3));
    app.library.offline = true;
    let (ids, pos) = app.catalog_order(&row(0), selected);
    assert_eq!((ids, pos), (vec![0, selected], 1));
}

#[test]
fn large_catalog_keeps_the_full_order_without_growing_the_library() {
    let rows: Vec<_> = (0..1000)
        .map(|n| Item {
            id: format!("demo{n:07}"),
            title: format!("Track {n}"),
            image: format!("https://lh3.googleusercontent.com/cover{n}"),
            ..row(0)
        })
        .collect();
    let mut app = App::from_library(Library::default(), false, String::new());
    app.results = rows.clone().into();
    let selected = app.catalog_track(&rows[500]).unwrap();
    let (ids, pos) = app.catalog_order(&rows[500], selected);
    app.current = Some(selected);
    app.install_order(ids, pos, vec![], false);
    app.results = Default::default();
    app.save_session();
    assert_eq!((app.queue.len(), app.cursor), (1000, 500));
    assert_eq!(app.library.tracks.len(), 1);
    assert_eq!(app.library.queued_songs.len(), 999);
    assert_eq!(app.library.covers.len(), 1);
    assert_eq!(app.library.video_kinds.len(), 1);
    let lazy = serde_json::to_vec_pretty(&app.library).unwrap();

    // The old path resolved the selected entry first, then every other row.
    let mut eager = App::from_library(Library::default(), false, String::new());
    eager.current = eager.catalog_track(&rows[500]);
    let all = rows
        .iter()
        .map(|r| eager.catalog_track(r).unwrap())
        .collect();
    eager.install_order(all, 500, vec![], false);
    eager.save_session();
    let full = serde_json::to_vec_pretty(&eager.library).unwrap();
    println!(
        "1000 tracks, library.json bytes: eager={}, lazy={}",
        full.len(),
        lazy.len()
    );
    assert!(lazy.len() < full.len());
    let mut restored =
        App::from_library(serde_json::from_slice(&lazy).unwrap(), false, String::new());
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(
            restored.library.queue_video(restored.queue[i]),
            Some(row.id.as_str())
        );
    }
    let id = restored.resolve_queued(restored.queue[999]).unwrap();
    assert_eq!(restored.library.covers[&rows[999].id], rows[999].image);
    assert_eq!(restored.library.tracks[id].title, rows[999].title);
    assert_eq!(restored.library.tracks.len(), 2);
}
