# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added
- The **View → Next after favoriting** option moves to the next file after adding a favorite. It does not advance after removing a favorite or when the current file is already the last one, and the preference is remembered between runs.

## [1.6.1] - 2027-01-01

### Added
- JPEG thumbnails can show the small preview stored inside a camera or phone's EXIF data immediately while the full thumbnail decodes in the background. The preview is turned upright and cropped to the photo's shape when the file contains enough information.

### Changed
- Thumbnail decoding now uses one background thread per available core, leaving one core for the window, with at least 2 and at most 6 threads.
- The thumbnail cache now keeps up to 300 entries and uploads up to 12 thumbnails per frame, improving scrolling through large folders.
- Video thumbnail decoding now skips the loop filter and uses fast bilinear scaling, reducing thumbnail decode time.

## [1.6.0] - 2026-12-29

### Added
- Video thumbnail builds extract and display a picture in the thumbnail panel and full-window grid for supported video files. Builds without embedded video playback continue to show the generic video icon.
- Video thumbnail decoding recognizes supported video extensions case-insensitively and applies display-matrix or legacy metadata rotation when available.
- Shift+Left / Shift+Right seek backward / forward 5 seconds in the embedded video.
- Shift+Up / Shift+Down raise / lower embedded video volume by 10%.
- `O` toggles embedded video looping; the loop button also switches it on or off.

### Fixed
- Updated zbus (Linux) to fix RUSTSEC-2026-0724.

## [1.5.0] - 2026-12-23

### Added
- `L` / `R` also rotate videos in the embedded player (view only; the file is never changed).
- Volume and mute are remembered between runs.
- A build-time sound sync offset (`AUDIO_SYNC_OFFSET_SECS` in `config.rs`) for headphones that hide their delay.
- Windows and Linux downloads now play videos (with sound) inside the app. macOS downloads still open videos in your default player.

### Changed
- The sound card is opened at the video's own sample rate when it supports it, avoiding resampling.
- The video player's play/pause button is now an icon, and the volume control opens when you hover the speaker; clicking the speaker mutes and unmutes.
- Videos are opened with FFmpeg limited to local files.

## [1.4.0] - 2026-12-16

### Added
- Animated WebP and APNG files now play, like GIFs.
- The slideshow interval is remembered between runs.
- Folders, including subfolders, are scanned in the background. The status bar shows a live "Scanning… N files" count with a Cancel button, so large folders and network drives no longer freeze the window.
- An animated landscape loader while photos load or folders scan.
- Video builds: sound in the embedded player, with a volume control and Mute (`M`).

### Changed
- Updated to egui 0.38.

### Fixed
- Video builds: portrait phone videos no longer play sideways.

## [1.3.0] - 2026-12-05

### Added
- Animated GIFs now play (looping). Press `Space` to pause and resume.
- **Keybinds** window listing all keyboard shortcuts (File menu or `F1`).
- Thumbnail panel on the left of the photo, with a Small / Medium / Large size menu and a button that hides it (`T`). An expand button turns it into a full-window grid; double-click or `Enter` opens a photo and returns to the panel. Thumbnails are decoded on demand and kept in a small cache, so large folders stay fast and light.
- `↑` / `↓` move through the thumbnails by row.

### Changed
- Toolbar reorganized to be less crowded: the **File** menu holds the open commands and Keybinds, the **View** menu holds subfolders, fullscreen, the slideshow and the thumbnail panel, and the filter and sort order are dropdowns that always show their current choice.

## [1.2.0] - 2026-11-27

### Added
- Sort options: name, date modified or size, in either direction. Name order is "natural" (`img2.jpg` before `img10.jpg`) and groups files by folder.
- Remembers your last folder, filter, sort order, subfolder choice and window size between runs.
- Fullscreen mode (`F11`, leave with `Esc`) and a slideshow (`S`) with a selectable interval. The slideshow shows photos only.
- Undo delete (`Ctrl+Z` or the **Undo delete** button) restores recently deleted files from the Recycle Bin. Windows and Linux only.
- Optional **Subfolders** mode shows photos and videos from subfolders too. Favorites of files in subfolders keep their subfolder inside `Favorites`.

### Changed
- Favorites are matched by path relative to the opened folder instead of by file name alone, so same-named files in different folders no longer share a favorite. Existing favorites keep working.

## [1.1.0] - 2026-11-23

### Added
- Open a single file: from the command line (`media-viewer photo.jpg`), with the new **Open file** button, or by dragging a file or folder onto the window. The file's folder opens with that file selected.
- Optional embedded video playback (build with `--features video`): play, pause, replay, and a seek bar. Picture only for now (no audio). The downloads on the Releases page are built without it and still open videos in your default player.
- Space bar pauses and resumes embedded video.

## [1.0.1] - 2026-11-22

### Fixed
- Photos taken in portrait mode (and other camera orientations) are now displayed upright.

### Security
- Updated `url` to 2.5.9 (RUSTSEC-2026-0592).

## [1.0.0] - 2026-11-06

First stable release.

### Added
- Browse the photos and videos in a folder, with previous/next buttons, arrow keys, and a jump-to-number box.
- Favorites: a heart button (or `F`) copies the file into a `Favorites` subfolder; click again to remove it.
- All / Favorites / Not favorites filter.
- Zoom with the mouse wheel, pinch, slider, and buttons; drag to pan; double-click or `0` to reset.
- View-only rotation (the file on disk is never changed).
- Delete to the Recycle Bin / Trash.
- Background decoding and preloading of neighboring photos for instant navigation.
- Videos open in the system's default player.
- Release downloads for Windows, Linux, and macOS (Apple Silicon and Intel), with SHA-256 checksums and build attestations.

### Security
- Dependencies are audited for known vulnerabilities and licenses on every change and weekly.
- The app contains no `unsafe` code and does not intentionally make network connections.

[Unreleased] https://github.com/shua-shua-jo/media-viewer/compare/v1.6.1...HEAD
[1.6.1]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.6.1
[1.6.0]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.6.0
[1.5.0]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.5.0
[1.4.0]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.4.0
[1.3.0]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.3.0
[1.2.0]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.2.0
[1.1.0]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.1.0
[1.0.1]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.0.1
[1.0.0]: https://github.com/shua-shua-jo/media-viewer/releases/tag/v1.0.0