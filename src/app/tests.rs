//! Unit tests for navigation and filtering. Run with:  cargo test

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui;

use super::App;
use super::thumb_panel::ThumbMode;
use crate::media::{Filter, Kind, Media, Sort};
use crate::settings::Settings;

/// An App (with no folder opened) whose file list is exactly `names`.
fn app_with(names: &[&str]) -> App {
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.all = names
        .iter()
        .map(|n| Media::new(PathBuf::from(n), Kind::Image))
        .collect();
    app.apply_filter(None);
    app
}

#[test]
fn step_wraps_around_both_ends() {
    let mut app = app_with(&["a.jpg", "b.jpg", "c.jpg"]);
    app.step(-1);
    assert_eq!(app.index, 2);
    app.step(1);
    assert_eq!(app.index, 0);
    app.step(4);
    assert_eq!(app.index, 1);
}

#[test]
fn step_on_empty_list_does_nothing() {
    let mut app = app_with(&[]);
    app.step(1);
    app.step(-1);
    assert_eq!(app.index, 0);
}

#[test]
fn favorites_filter_shows_only_favorites_and_keeps_position() {
    let mut app = app_with(&["a.jpg", "b.jpg", "c.jpg"]);
    app.favs.insert(PathBuf::from("b.jpg"));
    app.favs.insert(PathBuf::from("c.jpg"));
    app.index = 2; // looking at c.jpg

    app.filter = Filter::Favorites;
    app.apply_filter(Some(PathBuf::from("c.jpg")));

    assert_eq!(app.items.len(), 2);
    assert_eq!(app.items[app.index].path, PathBuf::from("c.jpg"));
}

#[test]
fn not_favorites_filter_hides_favorites() {
    let mut app = app_with(&["a.jpg", "b.jpg", "c.jpg"]);
    app.favs.insert(PathBuf::from("b.jpg"));

    app.filter = Filter::NotFavorites;
    app.apply_filter(None);

    let names: Vec<PathBuf> = app.items.iter().map(|m| m.path.clone()).collect();
    assert_eq!(names, [PathBuf::from("a.jpg"), PathBuf::from("c.jpg")]);
}

#[test]
fn filter_that_matches_nothing_leaves_an_empty_list_at_index_zero() {
    let mut app = app_with(&["a.jpg", "b.jpg"]);
    app.index = 1;

    app.filter = Filter::Favorites; // there are no favorites
    app.apply_filter(None);

    assert!(app.items.is_empty());
    assert_eq!(app.index, 0);
}

#[test]
fn position_stays_near_the_same_spot_when_the_current_item_disappears() {
    let mut app = app_with(&["a.jpg", "b.jpg", "c.jpg", "d.jpg"]);
    app.favs.insert(PathBuf::from("a.jpg"));
    app.favs.insert(PathBuf::from("b.jpg"));
    app.favs.insert(PathBuf::from("c.jpg"));
    app.filter = Filter::Favorites;
    app.apply_filter(None);
    app.index = 2; // c.jpg

    // "Un-favorite" c.jpg: it leaves the Favorites view, and we should land on the nearest valid spot.
    app.favs.remove(&PathBuf::from("c.jpg"));
    app.apply_filter(Some(PathBuf::from("c.jpg")));

    assert_eq!(app.items.len(), 2);
    assert!(app.index < app.items.len());
}

/// Creates an empty, uniquely named folder under the system temp directory.
fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "media_viewer_app_test_{tag}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn current_name(app: &App) -> String {
    app.items[app.index]
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string()
}

#[test]
fn opening_a_file_shows_its_folder_and_selects_the_file() {
    let dir = temp_dir("openfile");
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        fs::write(dir.join(name), b"x").unwrap();
    }
    let mut app = App::new(None, egui::Context::default(), Settings::default());

    app.open_path(dir.join("b.jpg"));
    app.wait_scan();

    assert_eq!(app.items.len(), 3);
    assert_eq!(current_name(&app), "b.jpg");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_a_file_resets_a_filter_that_would_hide_it() {
    let dir = temp_dir("openfilter");
    fs::write(dir.join("a.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.filter = Filter::Favorites; // nothing is a favorite, so this would hide everything

    app.open_path(dir.join("a.jpg"));
    app.wait_scan();

    assert!(app.filter == Filter::All);
    assert_eq!(app.items.len(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_a_folder_starts_at_the_first_item() {
    let dir = temp_dir("openfolder");
    for name in ["a.jpg", "b.jpg"] {
        fs::write(dir.join(name), b"x").unwrap();
    }
    let mut app = App::new(None, egui::Context::default(), Settings::default());

    app.open_path(dir.clone());
    app.wait_scan();

    assert_eq!(app.items.len(), 2);
    assert_eq!(app.index, 0);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_an_unsupported_file_still_shows_its_folder() {
    let dir = temp_dir("openother");
    fs::write(dir.join("a.jpg"), b"x").unwrap();
    fs::write(dir.join("notes.txt"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());

    app.open_path(dir.join("notes.txt"));
    app.wait_scan();

    assert_eq!(app.items.len(), 1);
    assert_eq!(app.index, 0);
    assert!(app.status.contains("isn't a supported"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_a_missing_path_reports_an_error_and_does_not_crash() {
    let mut app = App::new(None, egui::Context::default(), Settings::default());

    app.open_path(PathBuf::from("/this/path/does/not/exist/photo.jpg"));

    assert!(app.items.is_empty());
    assert!(app.status.contains("not found"));
}

#[test]
fn changing_the_sort_keeps_the_current_photo_selected() {
    let mut app = app_with(&["a.jpg", "b.jpg", "c.jpg"]);
    app.index = 0; // looking at a.jpg

    app.sort = Sort::NameDesc;
    app.resort(Some(PathBuf::from("a.jpg")));

    let order: Vec<PathBuf> = app.items.iter().map(|m| m.path.clone()).collect();
    assert_eq!(
        order,
        [
            PathBuf::from("c.jpg"),
            PathBuf::from("b.jpg"),
            PathBuf::from("a.jpg")
        ]
    );
    assert_eq!(app.items[app.index].path, PathBuf::from("a.jpg"));
}

// ---- slideshow ----

fn app_with_kinds(files: &[(&str, Kind)]) -> App {
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.all = files
        .iter()
        .map(|(name, kind)| Media::new(PathBuf::from(name), *kind))
        .collect();
    app.apply_filter(None);
    app
}

#[test]
fn slideshow_advance_skips_videos_and_wraps_around() {
    let mut app = app_with_kinds(&[
        ("a.jpg", Kind::Image),
        ("b.mp4", Kind::Video),
        ("c.jpg", Kind::Image),
    ]);

    app.advance_slideshow();
    assert_eq!(app.index, 2); // skipped the video

    app.advance_slideshow();
    assert_eq!(app.index, 0); // wrapped around
}

#[test]
fn slideshow_does_not_start_when_there_are_only_videos() {
    let mut app = app_with_kinds(&[("a.mp4", Kind::Video), ("b.mov", Kind::Video)]);

    app.toggle_slideshow();

    assert!(!app.slideshow.running);
}

#[test]
fn starting_the_slideshow_on_a_video_jumps_to_the_next_photo() {
    let mut app = app_with_kinds(&[("a.mp4", Kind::Video), ("b.jpg", Kind::Image)]);

    app.toggle_slideshow();

    assert!(app.slideshow.running);
    assert_eq!(app.index, 1);
}

#[test]
fn toggling_the_slideshow_twice_stops_it() {
    let mut app = app_with_kinds(&[("a.jpg", Kind::Image), ("b.jpg", Kind::Image)]);

    app.toggle_slideshow();
    assert!(app.slideshow.running);
    app.toggle_slideshow();
    assert!(!app.slideshow.running);
}

// ---- undo delete ----

#[test]
fn restored_file_is_added_back_and_selected() {
    let dir = temp_dir("undo");
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        fs::write(dir.join(name), b"x").unwrap();
    }
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(dir.clone());
    app.wait_scan();

    // Pretend b.jpg was deleted (removed from the lists) and then restored on disk.
    app.all.retain(|m| m.path.file_name().unwrap() != "b.jpg");
    app.apply_filter(None);
    assert_eq!(app.items.len(), 2);

    app.reinsert(&app.folder.clone().unwrap().join("b.jpg"));

    assert_eq!(app.items.len(), 3);
    assert_eq!(current_name(&app), "b.jpg");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restoring_into_a_folder_that_is_not_open_changes_nothing() {
    let open_dir = temp_dir("undo_open");
    let other_dir = temp_dir("undo_other");
    fs::write(open_dir.join("a.jpg"), b"x").unwrap();
    fs::write(other_dir.join("z.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(open_dir.clone());
    app.wait_scan();

    app.reinsert(&other_dir.join("z.jpg"));

    assert_eq!(app.items.len(), 1);
    fs::remove_dir_all(&open_dir).unwrap();
    fs::remove_dir_all(&other_dir).unwrap();
}

#[test]
fn only_the_most_recent_deletions_are_remembered() {
    use crate::config::UNDO_LIMIT;
    use crate::recycle::{self, Deleted};

    let mut app = App::new(None, egui::Context::default(), Settings::default());
    for i in 0..(UNDO_LIMIT + 5) {
        app.remember_deleted(Deleted {
            path: PathBuf::from(format!("{i}.jpg")),
            deleted_at_secs: i as i64,
        });
    }

    if recycle::UNDO_SUPPORTED {
        assert_eq!(app.undo_stack.len(), UNDO_LIMIT);
        assert_eq!(
            app.undo_stack.last().unwrap().path,
            PathBuf::from(format!("{}.jpg", UNDO_LIMIT + 4))
        );
    } else {
        assert!(app.undo_stack.is_empty());
    }
}

// ---- subfolders ----

#[test]
fn same_named_files_in_different_folders_have_separate_favorites() {
    let root = PathBuf::from("root");
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.folder = Some(root.clone());
    app.all = vec![
        Media::new(root.join("a").join("img.jpg"), Kind::Image),
        Media::new(root.join("b").join("img.jpg"), Kind::Image),
    ];
    // Only the copy in folder "a" is a favorite.
    app.favs.insert(PathBuf::from("a").join("img.jpg"));

    app.filter = Filter::Favorites;
    app.apply_filter(None);

    assert_eq!(app.items.len(), 1);
    assert_eq!(app.items[0].path, root.join("a").join("img.jpg"));
    assert_eq!(
        app.fav_path(&app.items[0]).unwrap(),
        root.join("Favorites").join("a").join("img.jpg")
    );
}

#[test]
fn rescanning_keeps_the_current_file_selected() {
    let dir = temp_dir("rescan");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("a.jpg"), b"x").unwrap();
    fs::write(dir.join("sub").join("b.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(dir.clone());
    app.wait_scan();
    assert_eq!(app.items.len(), 1);

    app.include_subfolders = true;
    app.rescan(Some(dir.join("a.jpg")));
    app.wait_scan();

    assert_eq!(app.items.len(), 2);
    assert_eq!(current_name(&app), "a.jpg");
    fs::remove_dir_all(&dir).unwrap();
}

// ---- background scan ----

#[test]
fn the_old_folder_stays_on_screen_until_the_scan_finishes() {
    let first = temp_dir("scan_old");
    let second = temp_dir("scan_new");
    fs::write(first.join("a.jpg"), b"x").unwrap();
    fs::write(second.join("b.jpg"), b"x").unwrap();
    fs::write(second.join("c.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(first.clone());
    app.wait_scan();

    app.open_path(second.clone());
    assert_eq!(app.items.len(), 1); // still the first folder
    assert!(app.scan_progress().is_some());

    app.wait_scan();
    assert_eq!(app.items.len(), 2);
    assert!(app.scan_progress().is_none());
    fs::remove_dir_all(&first).unwrap();
    fs::remove_dir_all(&second).unwrap();
}

#[test]
fn opening_another_folder_replaces_a_scan_that_is_still_running() {
    let first = temp_dir("scan_replaced");
    let second = temp_dir("scan_winner");
    fs::write(first.join("a.jpg"), b"x").unwrap();
    fs::write(second.join("b.jpg"), b"x").unwrap();
    fs::write(second.join("c.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());

    app.open_path(first.clone());
    app.open_path(second.clone());
    app.wait_scan();

    assert_eq!(app.items.len(), 2);
    assert_eq!(current_name(&app), "b.jpg");
    assert!(app.scan_progress().is_none());
    fs::remove_dir_all(&first).unwrap();
    fs::remove_dir_all(&second).unwrap();
}

#[test]
fn cancelling_a_scan_keeps_what_was_on_screen() {
    let first = temp_dir("cancel_old");
    let second = temp_dir("cancel_new");
    fs::write(first.join("a.jpg"), b"x").unwrap();
    fs::write(second.join("b.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(first.clone());
    app.wait_scan();

    app.open_path(second.clone());
    app.cancel_scan();

    assert!(app.scan_progress().is_none());
    assert_eq!(app.items.len(), 1);
    assert_eq!(current_name(&app), "a.jpg");
    assert!(app.status.contains("cancelled"));
    fs::remove_dir_all(&first).unwrap();
    fs::remove_dir_all(&second).unwrap();
}

#[test]
fn polling_applies_the_result_once_the_scan_is_done() {
    let dir = temp_dir("scan_poll");
    fs::write(dir.join("a.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(dir.clone());

    for _ in 0..500 {
        app.poll_scan();
        if app.scan_progress().is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(app.scan_progress().is_none());
    assert_eq!(app.items.len(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_sort_change_during_the_scan_is_respected() {
    let dir = temp_dir("scan_sort");
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        fs::write(dir.join(name), b"x").unwrap();
    }
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(dir.clone());

    app.sort = Sort::NameDesc; // changed after the scan started
    app.wait_scan();

    assert_eq!(current_name(&app), "c.jpg"); // index 0 is the last name
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn toggling_subfolders_during_the_first_scan_rescans_the_right_folder() {
    let dir = temp_dir("scan_first_toggle");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("a.jpg"), b"x").unwrap();
    fs::write(dir.join("sub").join("b.jpg"), b"x").unwrap();
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.open_path(dir.clone()); // no folder is open yet, only a scan is running

    app.include_subfolders = true;
    app.rescan(None);
    app.wait_scan();

    assert_eq!(app.items.len(), 2);
    fs::remove_dir_all(&dir).unwrap();
}

// ---- thumbnail panel ----

#[test]
fn the_panel_starts_docked_and_t_cycles_between_docked_and_hidden() {
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    assert!(app.thumbs.mode == ThumbMode::Docked);

    app.toggle_thumbs();
    assert!(app.thumbs.mode == ThumbMode::Hidden);

    app.toggle_thumbs();
    assert!(app.thumbs.mode == ThumbMode::Docked);
}

#[test]
fn t_in_the_grid_goes_back_to_the_panel_and_opening_does_too() {
    let mut app = App::new(None, egui::Context::default(), Settings::default());

    app.thumbs.mode = ThumbMode::Grid;
    app.toggle_thumbs();
    assert!(app.thumbs.mode == ThumbMode::Docked);

    app.thumbs.mode = ThumbMode::Grid;
    app.open_from_grid();
    assert!(app.thumbs.mode == ThumbMode::Docked);
}

#[test]
fn the_photo_is_hidden_only_in_grid_mode_and_never_in_fullscreen() {
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    assert!(!app.photo_hidden());

    app.thumbs.mode = ThumbMode::Grid;
    assert!(app.photo_hidden());

    app.fullscreen = true;
    assert!(!app.photo_hidden());
}

#[test]
fn moving_the_selection_stops_at_the_first_and_last_item() {
    let names: Vec<String> = (0..10).map(|i| format!("{i}.jpg")).collect();
    let names: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let mut app = app_with(&names);

    app.move_selection(-3);
    assert_eq!(app.index, 0);
    app.move_selection(3);
    assert_eq!(app.index, 3);
    app.move_selection(100);
    assert_eq!(app.index, 9);
}

#[test]
fn changing_the_thumbnail_size_remembers_where_the_list_was() {
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.thumbs.anchor = 42;

    app.apply_thumb_size(2, 10.0);

    assert_eq!(app.thumbs.size, 2);
    assert_eq!(app.thumbs.restore_anchor, Some(42));
}

#[test]
fn choosing_the_size_that_is_already_active_changes_nothing() {
    let mut app = App::new(None, egui::Context::default(), Settings::default());
    app.thumbs.anchor = 42;

    app.apply_thumb_size(app.thumbs.size, 10.0);

    assert_eq!(app.thumbs.restore_anchor, None);
}

#[test]
fn photos_rotate_in_quarter_turns_and_wrap_around() {
    let mut app = app_with(&["a.jpg"]);
    let path = PathBuf::from("a.jpg");

    app.rotate_current(true);
    app.rotate_current(true);
    assert_eq!(app.rotations[&path], 2);
    app.rotate_current(false);
    assert_eq!(app.rotations[&path], 1);
    app.rotate_current(false);
    app.rotate_current(false);
    assert_eq!(app.rotations[&path], 3); // wrapped below zero
}

#[test]
fn videos_only_rotate_while_the_embedded_player_is_running() {
    let mut app = app_with_kinds(&[("a.mp4", Kind::Video)]);

    app.rotate_current(true);

    assert!(app.rotations.is_empty()); // no player here, so nothing to turn
}

#[test]
fn auto_advance_moves_on_only_after_adding_and_stops_at_the_end() {
    let dir = temp_dir("advance");
    let mut app = app_with(&[]);
    for name in ["a.jpg", "b.jpg"] {
        fs::write(dir.join(name), b"x").unwrap();
        app.all.push(Media::new(dir.join(name), Kind::Image));
    }
    app.folder = Some(dir.clone());
    app.apply_filter(None);
    app.auto_advance = true;

    app.toggle_favorite(); // add a
    assert_eq!(current_name(&app), "b.jpg");
    app.toggle_favorite(); // add b, the last one
    assert_eq!(current_name(&app), "b.jpg");

    app.index = 0;
    app.toggle_favorite(); // remove a
    assert_eq!(current_name(&app), "a.jpg");

    fs::remove_dir_all(&dir).unwrap();
}
