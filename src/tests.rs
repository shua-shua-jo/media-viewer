//! Unit tests for folder scanning, favorites reading and the filter rules.
//! Run with:  cargo test

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::media::{
    Filter, Kind, Media, Sort, load_favs, natural_cmp, scan_cancellable, scan_folder, scan_limited,
    sort_media,
};

use eframe::egui::{Rect, pos2, vec2};

/// Creates an empty, uniquely named folder under the system temp directory.
fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "media_viewer_test_{tag}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn filter_rules() {
    assert!(Filter::All.matches(true));
    assert!(Filter::All.matches(false));
    assert!(Filter::Favorites.matches(true));
    assert!(!Filter::Favorites.matches(false));
    assert!(!Filter::NotFavorites.matches(true));
    assert!(Filter::NotFavorites.matches(false));
}

#[test]
fn scan_keeps_only_media_sorted_by_name() {
    let dir = temp_dir("scan");
    for name in ["b.jpg", "a.PNG", "notes.txt", "clip.mp4"] {
        fs::write(dir.join(name), b"x").unwrap();
    }
    // Files inside subfolders (like Favorites) must not be listed.
    fs::create_dir(dir.join("Favorites")).unwrap();
    fs::write(dir.join("Favorites").join("c.jpg"), b"x").unwrap();

    let items = scan_folder(&dir, false).unwrap().items;
    let names: Vec<String> = items
        .iter()
        .map(|m| m.path.file_name().unwrap().to_string_lossy().to_string())
        .collect();

    assert_eq!(names, ["a.PNG", "b.jpg", "clip.mp4"]);
    assert!(items[0].kind == Kind::Image); // upper-case extension still recognised
    assert!(items[2].kind == Kind::Video);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn scan_empty_folder_gives_empty_list() {
    let dir = temp_dir("empty");
    assert!(scan_folder(&dir, false).unwrap().items.is_empty());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn scan_missing_folder_is_an_error() {
    assert!(scan_folder(Path::new("/this/folder/does/not/exist/xyz"), false).is_err());
}

#[test]
fn favorites_are_read_from_the_subfolder() {
    let dir = temp_dir("favs");
    fs::create_dir(dir.join("Favorites")).unwrap();
    fs::write(dir.join("Favorites").join("x.jpg"), b"x").unwrap();

    let favs = load_favs(&dir);
    assert_eq!(favs.len(), 1);
    assert!(favs.contains(Path::new("x.jpg")));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_favorites_folder_means_no_favorites() {
    let dir = temp_dir("nofavs");
    assert!(load_favs(&dir).is_empty());
    fs::remove_dir_all(&dir).unwrap();
}

// ---- sorting ----

fn media(name: &str, size: u64, modified_secs: Option<u64>) -> Media {
    let mut m = Media::new(PathBuf::from(name), Kind::Image);
    m.size = size;
    m.modified = modified_secs.map(|s| UNIX_EPOCH + Duration::from_secs(s));
    m
}

fn names(items: &[Media]) -> Vec<String> {
    items
        .iter()
        .map(|m| m.path.file_name().unwrap().to_string_lossy().to_string())
        .collect()
}

#[test]
fn natural_order_compares_numbers_and_ignores_case() {
    let mut v = vec!["img10.jpg", "IMG2.jpg", "img1.jpg", "Img03.jpg"];
    v.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(v, ["img1.jpg", "IMG2.jpg", "Img03.jpg", "img10.jpg"]);
}

#[test]
fn sort_by_name_both_directions() {
    let mut items = vec![
        media("b10.jpg", 1, None),
        media("b2.jpg", 1, None),
        media("a.jpg", 1, None),
    ];

    sort_media(&mut items, Sort::NameAsc);
    assert_eq!(names(&items), ["a.jpg", "b2.jpg", "b10.jpg"]);

    sort_media(&mut items, Sort::NameDesc);
    assert_eq!(names(&items), ["b10.jpg", "b2.jpg", "a.jpg"]);
}

#[test]
fn sort_by_size_both_directions() {
    let mut items = vec![
        media("a.jpg", 300, None),
        media("b.jpg", 100, None),
        media("c.jpg", 200, None),
    ];

    sort_media(&mut items, Sort::SizeAsc);
    assert_eq!(names(&items), ["b.jpg", "c.jpg", "a.jpg"]);

    sort_media(&mut items, Sort::SizeDesc);
    assert_eq!(names(&items), ["a.jpg", "c.jpg", "b.jpg"]);
}

#[test]
fn sort_by_date_treats_missing_dates_as_oldest() {
    let mut items = vec![
        media("a.jpg", 1, Some(200)),
        media("b.jpg", 1, None),
        media("c.jpg", 1, Some(100)),
    ];

    sort_media(&mut items, Sort::DateAsc);
    assert_eq!(names(&items), ["b.jpg", "c.jpg", "a.jpg"]);

    sort_media(&mut items, Sort::DateDesc);
    assert_eq!(names(&items), ["a.jpg", "c.jpg", "b.jpg"]);
}

#[test]
fn equal_sizes_fall_back_to_name_order() {
    let mut items = vec![
        media("c.jpg", 5, None),
        media("a.jpg", 5, None),
        media("b.jpg", 5, None),
    ];
    sort_media(&mut items, Sort::SizeAsc);
    assert_eq!(names(&items), ["a.jpg", "b.jpg", "c.jpg"]);
}

// ---- subfolders ----

fn names_of(items: &[Media]) -> Vec<String> {
    let mut v: Vec<String> = items
        .iter()
        .map(|m| m.path.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

#[test]
fn recursive_scan_includes_subfolders_but_skips_favorites_hidden_and_other_files() {
    let dir = temp_dir("recursive");
    let write = |rel: &str| {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    };
    write("a.jpg");
    write("sub/b.jpg");
    write("sub/deeper/c.png");
    write("sub/notes.txt");
    write(".hidden/d.jpg");
    write("Favorites/e.jpg");
    write("sub/Favorites/f.jpg");

    let flat = scan_folder(&dir, false).unwrap();
    assert_eq!(names_of(&flat.items), ["a.jpg"]);

    let deep = scan_folder(&dir, true).unwrap();
    assert_eq!(names_of(&deep.items), ["a.jpg", "b.jpg", "c.png"]);
    assert!(!deep.truncated);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn scan_stops_at_the_file_limit_and_says_so() {
    let dir = temp_dir("limit");
    for i in 0..5 {
        fs::write(dir.join(format!("{i}.jpg")), b"x").unwrap();
    }

    let capped = scan_limited(&dir, false, 3).unwrap();
    assert_eq!(capped.items.len(), 3);
    assert!(capped.truncated);

    // Exactly at the limit is not "truncated".
    let exact = scan_limited(&dir, false, 5).unwrap();
    assert_eq!(exact.items.len(), 5);
    assert!(!exact.truncated);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn name_sort_groups_files_by_folder_first() {
    let root = PathBuf::from("root");
    let mut items = vec![
        Media::new(root.join("b").join("img1.jpg"), Kind::Image),
        Media::new(root.join("a").join("img10.jpg"), Kind::Image),
        Media::new(root.join("a").join("img2.jpg"), Kind::Image),
    ];

    sort_media(&mut items, Sort::NameAsc);

    let order: Vec<PathBuf> = items.iter().map(|m| m.path.clone()).collect();
    assert_eq!(
        order,
        [
            root.join("a").join("img2.jpg"),
            root.join("a").join("img10.jpg"),
            root.join("b").join("img1.jpg"),
        ]
    );
}

#[test]
fn favorites_in_subfolders_are_read_as_relative_paths() {
    let dir = temp_dir("favs_nested");
    fs::create_dir_all(dir.join("Favorites").join("Day1")).unwrap();
    fs::write(dir.join("Favorites").join("top.jpg"), b"x").unwrap();
    fs::write(dir.join("Favorites").join("Day1").join("nested.jpg"), b"x").unwrap();

    let favs = load_favs(&dir);

    assert_eq!(favs.len(), 2);
    assert!(favs.contains(Path::new("top.jpg")));
    assert!(favs.contains(&PathBuf::from("Day1").join("nested.jpg")));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_sort_option_has_its_own_labels() {
    let mut full: Vec<&str> = Sort::ALL.iter().map(|s| s.label()).collect();
    let mut short: Vec<&str> = Sort::ALL.iter().map(|s| s.short_label()).collect();
    full.sort();
    full.dedup();
    short.sort();
    short.dedup();
    assert_eq!(full.len(), Sort::ALL.len());
    assert_eq!(short.len(), Sort::ALL.len());
}

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};

fn scan_test_dir(name: &str, files: &[&str]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("media-viewer-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in files {
        std::fs::write(dir.join(f), b"x").unwrap();
    }
    dir
}

#[test]
fn cancelled_scan_returns_nothing() {
    let dir = scan_test_dir("cancelled", &["a.jpg", "b.jpg"]);
    let cancel = AtomicBool::new(true);
    let progress = AtomicUsize::new(0);
    let result = scan_cancellable(&dir, true, 100, &cancel, &progress).unwrap();
    assert!(result.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scan_reports_progress() {
    let dir = scan_test_dir("progress", &["a.jpg", "b.png", "c.mp4", "notes.txt"]);
    let cancel = AtomicBool::new(false);
    let progress = AtomicUsize::new(0);
    let scan = scan_cancellable(&dir, false, 100, &cancel, &progress)
        .unwrap()
        .unwrap();
    assert_eq!(scan.items.len(), 3);
    assert_eq!(progress.load(AtomicOrdering::Relaxed), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scan_limit_still_applies() {
    let dir = scan_test_dir("limit", &["a.jpg", "b.jpg", "c.jpg"]);
    let cancel = AtomicBool::new(false);
    let progress = AtomicUsize::new(0);
    let scan = scan_cancellable(&dir, false, 2, &cancel, &progress)
        .unwrap()
        .unwrap();
    assert_eq!(scan.items.len(), 2);
    assert!(scan.truncated);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_lead_dot_is_brightest_and_the_trail_fades_behind_it() {
    use crate::widgets::trail_strength;

    assert!((trail_strength(0.5, 0.5) - 1.0).abs() < 1e-6); // at the head
    assert!((trail_strength(0.5, 0.25) - 0.75).abs() < 1e-6); // a quarter turn behind
    assert!(trail_strength(0.5, 0.45) > trail_strength(0.5, 0.25)); // closer = brighter
    assert!(trail_strength(0.5, 0.51) < 0.05); // just ahead of the head: nearly gone
}

#[test]
fn the_trail_wraps_around_the_ring() {
    use crate::widgets::trail_strength;

    // The head is just past the top; the dot just before the top is right behind it.
    assert!((trail_strength(0.02, 0.98) - 0.96).abs() < 1e-5);
}

#[test]
fn the_sun_stays_inside_the_frame_and_rides_highest_in_the_middle() {
    use crate::config::LOADER_SUN_SECS;
    use crate::widgets::loader_sun;

    // Check a few seconds' worth of frames, and a time far into a long session.
    for start in [0.0, 1.0e7] {
        for step in 0..400 {
            let (x, y) = loader_sun(start + step as f64 * 0.01);
            assert!((1.0 - 1e-4..=7.0 + 1e-4).contains(&x), "x = {x}");
            assert!((1.7 - 1e-4..=3.0 + 1e-4).contains(&y), "y = {y}");
        }
    }

    let (x, y) = loader_sun(0.0);
    assert!((x - 4.0).abs() < 1e-4 && (y - 1.7).abs() < 1e-4); // middle, highest

    let (x, y) = loader_sun(LOADER_SUN_SECS / 4.0);
    assert!((x - 7.0).abs() < 1e-4 && (y - 3.0).abs() < 1e-4); // far right, lowest
}

#[test]
fn the_mountain_swing_goes_from_0_to_1_and_repeats() {
    use crate::widgets::loader_bob;

    let period = 1.1;
    assert!(loader_bob(0.0, period, 0.0).abs() < 1e-6);
    assert!((loader_bob(period / 2.0, period, 0.0) - 1.0).abs() < 1e-6);
    assert!((loader_bob(0.3, period, 0.0) - loader_bob(0.3 + period, period, 0.0)).abs() < 1e-4);

    // The shifted hill is out of step with the other one.
    assert!(loader_bob(0.0, period, 0.25) > loader_bob(0.0, period, 0.0));

    // Always within 0..=1, even after a very long run.
    for step in 0..200 {
        let v = loader_bob(1.0e7 + step as f64 * 0.013, period, 0.25);
        assert!((0.0..=1.0).contains(&v), "v = {v}");
    }
}
#[test]
fn the_volume_hover_zone_covers_the_speaker_the_panel_and_the_gap_between() {
    use crate::widgets::hover_zone;

    let icon = Rect::from_min_size(pos2(100.0, 200.0), vec2(28.0, 22.0));
    let panel = Rect::from_min_size(pos2(60.0, 150.0), vec2(110.0, 36.0));

    // Closed: only around the speaker.
    let closed = hover_zone(icon, None, 10.0);
    assert!(closed.contains(pos2(114.0, 211.0)));
    assert!(closed.contains(pos2(114.0, 195.0))); // just above it, inside the margin
    assert!(!closed.contains(pos2(114.0, 160.0))); // where the panel will appear

    // Open: the panel, the gap between panel and speaker, and the margin are all inside.
    let open = hover_zone(icon, Some(panel), 10.0);
    assert!(open.contains(pos2(114.0, 160.0)));
    assert!(open.contains(pos2(114.0, 192.0))); // the gap
    assert!(!open.contains(pos2(114.0, 100.0))); // far above
    assert!(!open.contains(pos2(300.0, 211.0))); // far to the side
}
