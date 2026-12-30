use super::*;

#[test]
fn adaptive_jpeg_decodes_a_smaller_raster_and_keeps_the_center_crop() {
    let source = image::RgbImage::from_fn(2048, 1024, |x, _| {
        if (512..1536).contains(&x) {
            image::Rgb([16, 200, 32])
        } else {
            image::Rgb([200, 16, 32])
        }
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode_image(&source)
        .unwrap();
    let scaled = scaled_jpeg(&bytes, 2048, 1024, 48).unwrap();
    assert_eq!((scaled.width(), scaled.height()), (256, 128));
    assert_eq!(scaled.as_bytes().len() * 64, source.as_raw().len());
    println!(
        "RGB raster before final resize: {} -> {} bytes",
        source.as_raw().len(),
        scaled.as_bytes().len()
    );
    // A request on the same wide original must scale by the short side.
    let larger = scaled_jpeg(&bytes, 2048, 1024, 96).unwrap();
    assert_eq!((larger.width(), larger.height()), (512, 256));
    assert!(scaled_jpeg(&bytes, 2048, 1024, LARGE).is_none());

    let target = AtomicU32::new(48);
    let (thumb, limit) = decode_cover(&bytes, &target, || false).unwrap();
    assert_eq!((thumb.size, limit), ([48, 48], 48));
    for x in [2, 24, 45] {
        let color = thumb[(x, 24)];
        assert!(color.g() > 180 && color.r() < 30);
    }
    target.store(LARGE, Ordering::Release);
    let (full, limit) = decode_cover(&bytes, &target, || false).unwrap();
    assert_eq!((full.size, limit), ([640, 640], LARGE));
}

#[test]
fn adaptive_cover_preserves_grayscale_transparency_limits_and_cancellation() {
    let gray = image::GrayImage::from_pixel(385, 397, image::Luma([131]));
    let mut data = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut data)
        .encode_image(&gray)
        .unwrap();
    let scaled = scaled_jpeg(&data, 385, 397, 48).unwrap();
    assert_eq!((scaled.width(), scaled.height()), (97, 100));
    assert_eq!(scaled.color(), image::ColorType::L8);
    let target = AtomicU32::new(48);
    let cancelled = std::cell::Cell::new(false);
    assert!(decode_cover(&data, &target, || cancelled.replace(true)).is_none());
    assert!(decode_cover(&data[..16], &target, || false).is_none());

    for format in [image::ImageFormat::Png, image::ImageFormat::WebP] {
        let mut encoded = Cursor::new(Vec::new());
        let pixel = [200, 40, 80, 110];
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8, 8, image::Rgba(pixel)))
            .write_to(&mut encoded, format)
            .unwrap();
        let (art, _) = decode_cover(encoded.get_ref(), &target, || false).unwrap();
        assert_eq!(art.size, [8, 8]);
        assert_eq!(
            art.pixels[0],
            ColorImage::from_rgba_unmultiplied([1, 1], &pixel).pixels[0]
        );
    }

    let mut too_wide = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(4501, 8)
        .write_to(&mut too_wide, image::ImageFormat::Jpeg)
        .unwrap();
    assert!(decode_cover(too_wide.get_ref(), &target, || false).is_none());
}

#[test]
fn disk_cache_only_serves_public_artwork_without_query_or_fragment() {
    let thumb = "https://i.ytimg.com/vi/abcdefghijk/mqdefault.jpg";
    let google = "https://lh3.googleusercontent.com/demo=w60-h60";
    assert!(persistent(&Key::catalog(google, true), google));
    assert!(!persistent(&Key::catalog(google, false), google));
    assert!(persistent(&Key::Large(vec![]), thumb));
    assert!(!persistent(&Key::Large(vec![]), google));
    for url in [format!("{thumb}?signature=abc"), format!("{thumb}#id")] {
        assert!(!persistent(&Key::catalog(&url, true), &url));
    }
}

#[test]
fn disk_original_serves_two_sizes_without_initializing_https() {
    let scratch = std::env::temp_dir().join(format!("agadev-art-test-{}", rand::random::<u64>()));
    std::fs::create_dir(&scratch).unwrap();
    let store = Store::new(&scratch);
    let url = "https://i.ytimg.com/vi/abcdefghijk/mqdefault.jpg";
    let mut original = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(140, 100)
        .write_to(&mut original, image::ImageFormat::Png)
        .unwrap();
    store
        .image(
            url,
            || false,
            || Some((original.into_inner(), 3600)),
            |_| Some(()),
        )
        .unwrap();
    let client = Client::new();
    let stopped = AtomicBool::new(false);
    let target = AtomicU32::new(48);
    let thumbnail = read(
        &Key::catalog(url, true),
        &client,
        Some(&store),
        &target,
        &stopped,
    )
    .unwrap();
    assert_eq!(thumbnail.0.size, [48, 48]);
    target.store(640, Ordering::Release);
    let large = read(
        &Key::Large(vec!["http://example.invalid/".into(), url.into()]),
        &client,
        Some(&store),
        &target,
        &stopped,
    )
    .unwrap();
    assert_eq!(large.0.size, [100, 100]);
    assert!(client.get().is_none());
    let disabled = Client::from(None);
    assert!(read(
        &Key::catalog(url, false),
        &disabled,
        Some(&store),
        &target,
        &stopped
    )
    .is_none());
    assert!(read(&Key::catalog(url, true), &disabled, None, &target, &stopped).is_none());
    std::fs::remove_dir_all(scratch).unwrap();
}

fn channels(cache: &mut Cache) -> (mpsc::Receiver<Task>, mpsc::SyncSender<Done>) {
    let (send, jobs) = mpsc::sync_channel(32);
    let (done, recv) = mpsc::sync_channel(32);
    cache.workers = Some(Workers {
        send,
        recv,
        stopped: Default::default(),
        idle_until: None,
    });
    (jobs, done)
}

fn complete(done: &mpsc::SyncSender<Done>, (key, _, target): Task, original: usize) {
    let limit = target.load(Ordering::Acquire);
    let side = original.min(limit as usize);
    let img = ColorImage::new([side; 2], egui::Color32::RED);
    assert!(done.send((key, target, Some((img, limit)))).is_ok());
}

#[test]
fn only_continuously_offscreen_art_expires_even_after_workers_sleep() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let (jobs, done) = channels(&mut cache);
    let keys = ["playing", "back", "stale", "palette"].map(|s| Key::File(s.into()));
    for key in &keys {
        cache.get(key.clone(), &ctx, 145.);
        complete(&done, jobs.try_recv().unwrap(), 240);
    }
    cache.finish_frame(&ctx, false);
    cache.suspend();
    let id = |i: usize| cache.cache[&keys[i]].texture.as_ref().unwrap().id();
    let (playing, back) = (id(0), id(1));
    let now = Instant::now();
    let deadline = now + OFFSCREEN_GRACE;
    let tick = |cache: &mut Cache, at: Instant, show_back: bool| {
        let out = ctx.run(Default::default(), |ctx| {
            assert_eq!(cache.get(keys[0].clone(), ctx, 145.).unwrap().id(), playing);
            if show_back {
                assert_eq!(cache.get(keys[1].clone(), ctx, 145.).unwrap().id(), back);
            }
            assert!(cache.colors(&keys[3]).is_some());
            cache.trim(ctx, false, at);
            cache.frame += 1;
        });
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    tick(&mut cache, now, false);
    tick(&mut cache, now + Duration::from_secs(2), true);
    tick(&mut cache, now + Duration::from_secs(3), false);
    let delay = tick(&mut cache, deadline - Duration::from_secs(1), false);
    assert_eq!(delay, Duration::from_secs(1));
    assert_eq!(cache.cache.len(), 4);
    tick(&mut cache, deadline, false);
    assert!(!cache.cache.contains_key(&keys[2]));
    assert!(cache.cache.contains_key(&keys[1]));
    tick(&mut cache, deadline + Duration::from_secs(3), false);
    assert_eq!(cache.cache.len(), 2);
    assert!(!cache.has_offscreen && cache.workers.is_none());
}

#[test]
fn minimized_prunes_only_older_scroll_positions_and_keeps_the_restore_frame() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let (jobs, done) = channels(&mut cache);
    let playing = Key::File("playing".into());
    let old = Key::File("old".into());
    for key in [&playing, &old] {
        cache.get(key.clone(), &ctx, 40.);
        complete(&done, jobs.try_recv().unwrap(), 240);
    }
    cache.finish_frame(&ctx, false);
    let id = cache.get(playing.clone(), &ctx, 40.).unwrap().id();
    cache.get(Key::File("loading".into()), &ctx, 40.);
    cache.finish_frame(&ctx, false);
    assert_eq!(cache.cache.len(), 2);
    cache.minimized();
    cache.minimized();
    assert!(cache.workers.is_none() && cache.loading.is_empty());
    assert!(!cache.has_offscreen && !cache.cache.contains_key(&old));
    assert_eq!(cache.get(playing, &ctx, 40.).unwrap().id(), id);
    assert!(cache.workers.is_none());
}

#[test]
fn idle_deadline_survives_cache_hits_and_keeps_visible_textures_across_restart() {
    let ctx = egui::Context::default();
    for compact in [false, true] {
        let mut cache = Cache::default();
        let (jobs, done) = channels(&mut cache);
        let stopped = cache.workers.as_ref().unwrap().stopped.clone();
        let key = Key::File("playing".into());
        cache.get(key.clone(), &ctx, 40.);
        complete(&done, jobs.try_recv().unwrap(), 120);
        cache.finish_frame(&ctx, compact);
        let deadline = cache.workers.as_ref().unwrap().idle_until.unwrap();
        let texture = cache.get(key.clone(), &ctx, 40.).unwrap().id();
        let colors = cache.colors(&key);
        let mut delay = Duration::ZERO;
        for _ in 0..4 {
            let output = ctx.run(Default::default(), |ctx| {
                cache.get(key.clone(), ctx, 40.);
                cache.retire_idle(ctx, deadline - Duration::from_secs(1));
            });
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert_eq!(delay, Duration::from_secs(1));
        assert!(!stopped.load(Ordering::Acquire));
        cache.retire_idle(&ctx, deadline);
        assert!(cache.workers.is_none() && stopped.load(Ordering::Acquire));
        assert!(matches!(
            jobs.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        assert_eq!(cache.get(key.clone(), &ctx, 40.).unwrap().id(), texture);
        assert_eq!(cache.colors(&key), colors);
        assert!(cache.workers.is_none());
        // A cache miss starts a fresh pool. A local path never uses HTTP.
        let next = Key::File("missing-after-idle.mp3".into());
        cache.get(next.clone(), &ctx, 40.);
        assert!(cache.loading.contains_key(&next));
        assert!(cache.workers.as_ref().unwrap().idle_until.is_none());
        cache.suspend();
    }
}

#[test]
fn pending_and_same_frame_requests_cancel_the_previous_idle_deadline() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let (jobs, done) = channels(&mut cache);
    let now = Instant::now();
    cache.retire_idle(&ctx, now);
    let first_deadline = now + WORKER_IDLE;
    let key = Key::File("slow".into());
    cache.get(key, &ctx, 40.);
    assert!(cache.workers.as_ref().unwrap().idle_until.is_none());
    cache.retire_idle(&ctx, first_deadline + WORKER_IDLE);
    assert!(cache.workers.as_ref().unwrap().idle_until.is_none());
    complete(&done, jobs.try_recv().unwrap(), 120);
    cache.finish_frame(&ctx, false);
    // A request that finishes before finish_frame must still reset the timer.
    cache.workers.as_mut().unwrap().idle_until = Some(now);
    cache.get(Key::File("fast".into()), &ctx, 40.);
    complete(&done, jobs.try_recv().unwrap(), 120);
    cache.finish_frame(&ctx, false);
    assert!(cache.workers.as_ref().unwrap().idle_until.unwrap() >= first_deadline);
}

#[test]
fn thumbnails_scale_by_dpi_and_full_covers_keep_their_resolution() {
    let key = Key::Remote("small".into());
    for (points, scale, pixels) in [
        (28., 1., 48),
        (40., 1.25, 64),
        (40., 2., 96),
        (150., 1., 160),
        (150., 2., 240),
    ] {
        assert_eq!(target_side(&key, points, scale), pixels);
    }
    assert_eq!(target_side(&Key::LargeFile("local".into()), 320., 1.), 640);
    assert_eq!(target_side(&Key::Large(vec![]), 240., 2.), 640);

    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let (jobs, done) = channels(&mut cache);
    for i in 0..20 {
        cache.get(Key::File(format!("{i}").into()), &ctx, 40.);
        complete(&done, jobs.try_recv().unwrap(), 240);
    }
    cache.finish_frame(&ctx, false);
    let now = cache.cache.values().map(|img| img.bytes).sum::<usize>();
    let old = 20 * 240 * 240 * 4 * 4 / 3;
    assert_eq!(now, 20 * 48 * 48 * 4 * 4 / 3);
    println!("20 simulated 240px covers, 40pt at 1x: estimated texture bytes incl mipmaps {old} -> {now}");
}

#[test]
fn coalesced_upgrade_keeps_old_texture_and_never_upscales_source() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let (jobs, done) = channels(&mut cache);
    let key = Key::File("current".into());
    cache.get(key.clone(), &ctx, 38.);
    cache.get(key.clone(), &ctx, 58.);
    let job = jobs.try_recv().unwrap();
    assert_eq!(job.2.load(Ordering::Acquire), 64);
    assert!(jobs.try_recv().is_err());
    complete(&done, job, 120);
    cache.finish_frame(&ctx, false);
    let first = cache.get(key.clone(), &ctx, 40.).unwrap();
    assert_eq!(first.size(), [64; 2]);
    let colors = cache.colors(&key);
    assert_eq!(cache.get(key.clone(), &ctx, 145.).unwrap().id(), first.id());
    complete(&done, jobs.try_recv().unwrap(), 120);
    cache.finish_frame(&ctx, false);
    let upgraded = cache.get(key.clone(), &ctx, 240.).unwrap();
    assert_eq!(upgraded.size(), [120; 2]);
    assert_eq!(
        cache.get(key.clone(), &ctx, 38.).unwrap().id(),
        upgraded.id()
    );
    assert_eq!(colors, cache.colors(&key));
    assert!(jobs.try_recv().is_err());
}

#[test]
fn navigation_and_minimize_discard_only_obsolete_work() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let (jobs, done) = channels(&mut cache);
    let playing = Key::File("playing".into());
    let other = Key::File("other".into());
    let slow = Key::File("slow".into());
    for key in [&playing, &other] {
        cache.get(key.clone(), &ctx, 40.);
        complete(&done, jobs.try_recv().unwrap(), 240);
    }
    cache.get(slow.clone(), &ctx, 40.);
    let stale = jobs.try_recv().unwrap().2;
    cache.finish_frame(&ctx, false);
    cache.page_changed();
    let id = cache.get(playing.clone(), &ctx, 40.).unwrap().id();
    cache.finish_frame(&ctx, false);
    assert!(cache.colors(&other).is_none());
    assert_eq!(stale.load(Ordering::Acquire), 0);
    cache.get(slow.clone(), &ctx, 40.);
    assert!(done.send((slow.clone(), stale, None)).is_ok());
    cache.finish_frame(&ctx, false);
    assert!(cache.loading.contains_key(&slow));
    cache.suspend();
    cache.suspend();
    assert!(cache.loading.is_empty() && cache.workers.is_none());
    assert_eq!(cache.get(playing, &ctx, 40.).unwrap().id(), id);
    let (jobs, done) = channels(&mut cache);
    cache.get(slow.clone(), &ctx, 40.);
    complete(&done, jobs.try_recv().unwrap(), 240);
    cache.finish_frame(&ctx, false);
    assert!(cache.get(slow, &ctx, 40.).is_some());
}
