<h1 align="center">
  <img src="docs/banner.png" alt="Media Viewer" width="700">
</h1>

<p align="center">
  <a href="https://github.com/shua-shua-jo/media-viewer/actions/workflows/ci.yml"><img src="https://github.com/shua-shua-jo/media-viewer/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/shua-shua-jo/media-viewer/releases/latest"><img src="https://img.shields.io/github/v/release/shua-shua-jo/media-viewer" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/shua-shua-jo/media-viewer" alt="License: MIT"></a>
</p>

A fast, lightweight desktop app for browsing the photos and videos in a folder. Built in Rust with [egui](https://github.com/emilk/egui) / eframe.

Open a folder (or a single file), flip through your media, and mark favorites with a heart. Favorites are automatically copied into a `Favorites` subfolder, so your best shots are always collected in one place.

<p align="center">
  <img src="docs/screenshots/main-view.png" alt="Media Viewer showing a photo with the toolbar on top and the status bar at the bottom" width="800">
</p>

## Contents

- [Contents](#contents)
- [Features](#features)
- [Screenshots](#screenshots)
- [Install](#install)
  - [Verify your download](#verify-your-download)
- [Usage](#usage)
  - [Saved settings](#saved-settings)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Build from source](#build-from-source)
  - [Requirements](#requirements)
  - [Run](#run)
  - [Build a standalone app](#build-a-standalone-app)
  - [Optional: `.exe` file icon on Windows](#optional-exe-file-icon-on-windows)
- [Optional: embedded video playback](#optional-embedded-video-playback)
- [Project structure](#project-structure)
- [Configuration (build-time)](#configuration-build-time)
- [Known limitations](#known-limitations)
- [Security and changelog](#security-and-changelog)
- [Dependencies](#dependencies)
- [License](#license)

## Features

**Browsing**
- Opens any folder and shows the photos and videos directly inside it (sorted by name by default).
- Sort by name, date modified, or size, in either direction, from the toolbar. Name order is "natural": `img2.jpg` comes before `img10.jpg`.
- Photos: JPG, JPEG, PNG, GIF, WebP, BMP.
- Animated GIF, WebP, and APNG images play and loop. Press `Space` to pause or resume.
- Videos: MP4, MOV, MKV, AVI, WebM, M4V. Default builds open videos in your system's default player; builds made with the optional `video` feature play them inside the app with seek, volume, and loop controls ([details below](#optional-embedded-video-playback)).
- Browse the folder in a docked thumbnail panel or expand it into a full-window grid. Choose small, medium, or large thumbnails, then select an item to view it. JPEG files with a usable built-in EXIF preview show that small camera/phone preview immediately, then replace it with the full thumbnail. Builds with embedded video support show extracted video thumbnails; builds without it show a generic video icon.
- Previous / next buttons, arrow keys, and a number box to jump straight to any item.
- Background folder and thumbnail decoding keep the interface responsive. Thumbnail lists use separate cached low-resolution and sharper preview tiers.
- Remembers your last folder, filter, sort order, subfolder setting, slideshow interval, maximized state and window size between runs ([where it's saved](#saved-settings)).

**Opening files**
- Open a folder, or a single photo or video: its folder opens with that file selected.
- From the command line, **File → Open file**, or by dragging a file or folder onto the window.
- Tick **View → Include subfolders** to include media in nested folders. `Favorites` and hidden folders are skipped.
- Photos taken in portrait mode display upright (JPEG and WebP orientation data is applied).

**Favorites**
- Click the heart (or press `F`) to favorite. Hollow heart = not favorited, filled light red = favorited.
- A favorite is copied into a `Favorites` subfolder inside the folder you're browsing. Your original is never touched.
- Click the heart again to remove the favorite (the copy is deleted).
- Filter the view with **All**, **Favorites**, or **Not favorites**.
- Tick **View → Next after favoriting** to move to the next file after adding a favorite. It does not advance after removing a favorite or when the current file is already the last one. The preference is remembered between runs.

**Zoom**
- Mouse wheel (or trackpad pinch) zooms toward the cursor.
- Zoom slider and `+` / `-` buttons in the bottom bar.
- Drag to pan while zoomed in. Double-click the image, press `0`, or click **Fit** to reset.

**Rotate**
- Rotates the *view only*. The file on disk is never changed.
- Each photo remembers its rotation while the app is open.

**Fullscreen and Slideshow**
- Switch to fullscreen mode to enjoy photos without window borders or distractions. Toggle fullscreen from the **View** menu or with `F11`.
- Start a slideshow to automatically cycle through photos in the current folder or filtered view.
- Videos are automatically skipped during slideshows.
- Press `S` (or use **View → Start slideshow**) to start or stop the slideshow. Choose the interval under **View → Slideshow interval**.
- Press `Esc` to exit fullscreen mode.

**Delete**
- Sends the file to the Recycle Bin / Trash, so it can be recovered.
- A copy in `Favorites`, if there is one, is left alone.
- Undo with `Ctrl+Z` or the **Undo** button, for up to 5 deleted files (Windows and Linux only).

**Help**
- **File → Keybinds** (or `F1`) shows every keyboard shortcut.

**Performance**
- Images are decoded on background threads, and the next few photos are preloaded, so moving between photos feels instant. Thumbnail decoding uses one thread per available core, leaving one core for the window, with at least 2 and at most 6 threads.
- Only a small window of images is kept in memory at a time.

## Screenshots

The screenshots below show favorites, zoom, opening files, and optional embedded video playback. The thumbnail panel and full-window grid are not pictured yet.

<table>
  <tr>
    <td align="center">
      <img src="docs/screenshots/favorites.png" alt="A favorited photo with the filled heart and the Favorites filter selected" width="400"><br>
      <em>Favorite photos, then filter the view to show them</em>
    </td>
    <td align="center">
      <img src="docs/screenshots/zoom.png" alt="A photo zoomed in, with the zoom slider and percentage in the bottom bar" width="400"><br>
      <em>Zoom with the wheel or slider, then drag to pan</em>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/screenshots/open-file.png" alt="Dragging a photo onto the window to open it" width="400"><br>
      <em>Open a file, or drag it onto the window</em>
    </td>
    <td align="center">
      <img src="docs/screenshots/video.png" alt="A video playing inside the app with play and pause and a seek bar" width="400"><br>
      <em>Embedded video playback (optional build)</em>
    </td>
  </tr>
</table>

## Install

1. Download the file for your system from the [Releases](../../releases) page:

   | System | File |
   |---|---|
   | Windows | `media-viewer-v<version>-windows-x86_64.zip` |
   | Linux | `media-viewer-v<version>-linux-x86_64.tar.gz` |
   | macOS (Apple Silicon) | `media-viewer-v<version>-macos-arm64.tar.gz` |
   | macOS (Intel) | `media-viewer-v<version>-macos-x86_64.tar.gz` |

2. Unzip it and run `media-viewer` (`media-viewer.exe` on Windows).
3. *(Optional)* [Verify the download](#verify-your-download).

**Video playback in downloads.** Windows and Linux downloads play videos inside the app. macOS downloads open videos in the default player.

**Linux:** keep the downloaded `lib` folder next to `media-viewer` when moving or running the program.

**First-run warnings.** These downloads are not code-signed yet, so your system may warn you the first time you run the app.
- **Windows:** SmartScreen may say "Windows protected your PC". Click **More info**, then **Run anyway**.
- **macOS:** if the app is blocked, run `xattr -d com.apple.quarantine ./media-viewer` once, then open it.
- **Linux:** the file dialog requires GTK 3, which most desktop distributions provide. If the downloaded file won't start, run `chmod +x media-viewer`.

### Verify your download

Each release includes `SHA256SUMS.txt`. Compare your file's checksum with the matching line:

```powershell
# Windows (PowerShell)
Get-FileHash .\media-viewer-v<version>-windows-x86_64.zip -Algorithm SHA256
```
```bash
# Linux / macOS
sha256sum -c SHA256SUMS.txt --ignore-missing
```

Release files also carry a build attestation proving they were built by this repository's workflow. With the [GitHub CLI](https://cli.github.com/):

```bash
gh attestation verify <downloaded-file> --repo shua-shua-jo/media-viewer
```

## Usage

Start the app and use **File → Open folder** or **File → Open file**, drag a file or folder onto the window, or pass a path on the command line:

```text
media-viewer photo.jpg           # opens the photo's folder, starting at photo.jpg
media-viewer "D:\Photos"         # opens a folder
```

**Open with from Windows Explorer.** Right-click a photo, choose **Open with**, then **Choose another app**, and pick `media-viewer.exe`. Tick **Always use this app** to make it the default for that file type.

### Saved settings

With no path given, the app reopens the folder you used last time. It remembers your last folder, filter, sort order, subfolder setting, slideshow interval, video volume and mute, the **Next after favoriting** preference, maximized state and window size (not the window position) in a small text file:

| OS | File |
|---|---|
| Windows | `%APPDATA%\media-viewer\settings.txt` |
| macOS | `~/Library/Application Support/media-viewer/settings.txt` |
| Linux | `$XDG_CONFIG_HOME/media-viewer/settings.txt`, or `~/.config/media-viewer/settings.txt` when `XDG_CONFIG_HOME` is unset |

Delete the file to reset everything to the defaults. Nothing is sent anywhere.

## Keyboard shortcuts

| Key | Action |
|---|---|
| `←` / `→` | Previous / next |
| `Shift+←` / `Shift+→` | Seek backward / forward 5 seconds in the embedded video |
| `F` | Favorite / unfavorite |
| `R` / `L` | Rotate view right / left |
| `Delete` | Move to Recycle Bin / Trash |
| `+` / `-` | Zoom in / out |
| `0` | Reset zoom to fit |
| `Space` | Play / pause (videos in builds with video, and animated images) |
| `M` | Mute / unmute embedded video sound |
| `Shift+↑` / `Shift+↓` | Increase / decrease embedded video volume by 10% |
| `O` | Toggle embedded video loop |
| `F11` | Toggle fullscreen mode |
| `Esc` | Close the Keybinds window, leave the thumbnail grid, or exit fullscreen |
| `S` | Start / stop slideshow |
| `Ctrl+Z` | Undo delete (Windows and Linux) |
| `F1` | Show / hide the Keybinds window |
| `T` | Show / hide thumbnail panel |
| `↑` / `↓` | Move up / down in the thumbnails |
| `Enter` | Open the selected thumbnail (grid) |

Shortcuts are paused while you're typing in the number box.

## Build from source

### Requirements

- [Rust](https://www.rust-lang.org/tools/install) (install with `rustup`).
- An `assets/icon.png` file (square, 256×256 or larger). It's embedded into the program as the window icon, so the build fails without it.
- **Linux only:** a few system libraries. On Ubuntu/Debian:
  ```bash
  sudo apt install libclang-dev libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libasound2-dev
  ```
  Windows and macOS need nothing extra for a default build.
- **Video feature:** Building with `--features video` requires FFmpeg's development files. Set `FFMPEG_DIR` to the folder containing FFmpeg's `include`, `lib`, and `bin` directories. On Linux, also install `libasound2-dev` (included in the Ubuntu/Debian command above).

### Run

From the project folder:

```bash
cargo run --release
```

To open a folder or file right away:

```bash
cargo run --release -- "C:\Users\You\Pictures"
```

The first build takes a few minutes while dependencies compile. Later builds are much faster.

> Use `--release` for normal use. Debug builds are noticeably slower at decoding large photos.

### Build a standalone app

```bash
cargo build --release
```

The program is created at:

| OS | Path |
|---|---|
| Windows | `target\release\media-viewer.exe` |
| macOS / Linux | `target/release/media-viewer` |

A default build is a single file that runs on its own. You can copy it anywhere, pin it to the taskbar, or make a shortcut. A build with the `video` feature also needs matching FFmpeg shared libraries (DLLs on Windows or `.so` files on Linux); see below.

### Optional: `.exe` file icon on Windows

The window icon comes from `assets/icon.png`. The executable icon is configured in `build.rs` using `assets/favicon.ico`, via the `winresource` build dependency already in `Cargo.toml`. Replace `assets/favicon.ico` with a valid Windows `.ico` file if you want to change the executable icon, then rebuild.

## Optional: embedded video playback

The Windows and Linux downloads play videos inside the app, while macOS downloads open videos in your default player. You can also build a version with embedded playback, with decoded picture and sound. Embedded playback requires matching FFmpeg shared libraries and is not included in default source builds.

1. Install [LLVM](https://llvm.org/) (Windows: `winget install LLVM.LLVM`) and set `LIBCLANG_PATH` to its `bin` folder.
2. Get an FFmpeg **shared** build that includes the development files (headers and `.lib` files) and whose version matches the `ffmpeg-next` version in `Cargo.toml`. Set `FFMPEG_DIR` to the folder containing `include`, `lib` and `bin`.
3. Put FFmpeg's `bin` folder on your `PATH` so the program can find its DLLs when it runs.
4. Build and run:
   ```bash
   cargo run --release --features video
   ```

Embedded playback also includes audio, seeking, a volume slider, playback end/replay, and display-matrix or legacy metadata rotation where FFmpeg can determine it. Videos wider than 1920 pixels are scaled down while decoding.

## Project structure

```text
media-viewer/
├── Cargo.toml
├── CHANGELOG.md
├── LICENSE
├── SECURITY.md
├── THIRD_PARTY_NOTICES.md      bundled FFmpeg and third-party notices
├── deny.toml                 dependency audit settings (cargo-deny)
├── build.rs                  Windows executable icon resource setup
├── assets/
│   ├── icon.png              window icon (required)
│   └── favicon.ico           Windows executable icon used by build.rs
├── docs/
│   ├── banner.png            header image
│   └── screenshots/          images used in this README
├── .github/
│   ├── workflows/            CI, security audit and release automation
│   └── dependabot.yml
└── src/
    ├── main.rs               window and icon setup
    ├── config.rs             all tunable settings
    ├── media.rs              media types, folder scanning, sorting, favorites reading
    ├── loader.rs             background image decoding
    ├── preview.rs            instant JPEG thumbnails from built-in EXIF previews
    ├── widgets.rs            zoomable image area, heart and arrow buttons
    ├── settings.rs           remembered settings (loading, saving, file format)
    ├── recycle.rs            Recycle Bin: delete and restore
    ├── tests.rs              unit tests for scanning, sorting and filter rules
    ├── animation.rs          animated GIF player
    ├── thumbs.rs             thumbnails for the side panel and the grid
    ├── app/
    │   ├── mod.rs            app state, opening folders, filtering
    │   ├── preload.rs        texture cache and preloading
    │   ├── actions.rs        favorite, delete, rotate, zoom
    │   ├── shortcuts.rs      keyboard shortcuts
    │   ├── toolbar.rs        top toolbar
    │   ├── view.rs           per-frame UI, status bar, image area
    │   ├── video_view.rs     shows the current video (embedded player or fallback)
    │   ├── open.rs           opening a file or folder, drag and drop
    │   ├── subfolders.rs     rescanning with subfolders, relative paths
    │   ├── undo.rs           undo delete
    │   ├── persist.rs        saves settings while the app runs
    │   ├── tests.rs          unit tests for navigation, filtering and opening
    │   ├── fullscreen.rs     fullscreen window management and toggle actions
    │   ├── slideshow.rs      automatic photo navigation and slideshow controls
    │   ├── gif_view.rs       keeps an animated-GIF player running
    │   └── thumb_panel.rs    thumbnail side panel
    └── video/                optional embedded video player
        ├── mod.rs            picks the real player or the stand-in
        ├── player.rs         FFmpeg decoding and playback (feature `video`)
        ├── audio.rs          device playback, mute and volume (feature `video`)
        ├── orient.rs         display-matrix and metadata rotation (feature `video`)
        ├── pcm.rs            resampling and audio timing (feature `video`)
        ├── thumb.rs          video thumbnail extraction (feature `video`)
        └── stub.rs           stand-in used when built without the feature
```

To add a feature, create a new file in `src/app/`, declare it in `app/mod.rs`, and give it its own `impl App { ... }` block.

## Configuration (build-time)

Build-time settings live in `src/config.rs`. Change a value and rebuild. Your personal preferences (last folder, filter, sort order, subfolder choice, slideshow interval, volume, mute, next-after-favoriting choice, window size and maximized state) are saved separately; see [Saved settings](#saved-settings).

| Setting | Default | What it does |
|---|---|---|
| `FAV_DIR` | `"Favorites"` | Name of the favorites subfolder |
| `IMAGE_EXTS` | `["jpg", "jpeg", "png", "gif", "webp", "bmp"]` | Supported image file extensions |
| `VIDEO_EXTS` | `["mp4", "mov", "mkv", "avi", "webm", "m4v"]` | Supported video file extensions |
| `MAX_TEXTURE_SIDE` | `4096` | Images larger than this in either dimension are downscaled before upload to the GPU |
| `PRELOAD_AHEAD` / `PRELOAD_BEHIND` | `2` / `1` | How many neighbors are decoded in advance |
| `WORKERS` | `2` | Background decoder threads |
| `MIN_ZOOM` / `MAX_ZOOM` | `0.2` / `8.0` | Zoom range (relative to fit-to-window) |
| `ZOOM_STEP` | `1.25` | Multiplier used by zoom buttons and the `+` / `-` keys |
| `SCROLL_ZOOM_SPEED` | `0.002` | Mouse wheel zoom speed |
| `HEART_RED` | `rgb(255, 120, 140)` | Light red color used for a favorited heart |
| `MIN_WINDOW_WIDTH` / `MIN_WINDOW_HEIGHT` | `600.0` / `400.0` | Smallest window size in points |
| `VIDEO_MAX_WIDTH` | `1920` | Videos wider than this are scaled down while decoding |
| `VIDEO_AUTOPLAY` | `true` | Start playing as soon as a video opens |
| `VIDEO_QUEUE_LEN` | `3` | Decoded frames kept waiting in memory |
| `SLIDESHOW_CHOICES` | `[2, 3, 5, 10, 30]` | Available slideshow intervals, in seconds |
| `SLIDESHOW_DEFAULT_SECS` | `3` | Default slideshow interval, in seconds |
| `UNDO_LIMIT` | `5` | Maximum number of deleted files that can be undone |
| `MAX_SCAN_DEPTH` / `MAX_SCAN_FILES` | `12` / `100000` | Maximum subfolder depth and number of files listed |
| `SCAN_STATUS_REFRESH_MS` | `100` | How often the background scan progress updates, in milliseconds |
| `GIF_QUEUE_LEN` | `3` | Decoded GIF frames kept waiting in memory |
| `THUMB_MAX_WORKERS` | `6` | Maximum thumbnail decoder threads; the app uses cores - 1, with at least 2 |
| `THUMB_MAX_SIDE` | `256` | Maximum width or height of a thumbnail (pixels) |
| `THUMB_CACHE_MAX` | `300` | Maximum number of thumbnails to keep in memory (least recently used are evicted first) |
| `THUMB_UPLOADS_PER_FRAME` | `12` | Maximum number of thumbnails uploaded to the GPU per frame |
| `THUMB_SHARP_MAX_SIDE` | `640` | Maximum width or height of sharper thumbnails loaded after scrolling pauses (pixels) |
| `THUMB_SHARP_CACHE_MAX` | `24` | Maximum number of sharper thumbnails to keep in memory |
| `THUMB_SHARP_DELAY_SECS` | `0.35` | How long scrolling or resizing must pause before sharper thumbnails load (seconds) |
| `THUMB_PANEL_WIDTH` | `272.0` | Fixed width of the docked thumbnail panel, in points |
| `LOADER_SUN_SECS` / `LOADER_MOUNTAIN_SECS` | `2.0` / `1.1` | Duration of the animated loading-landscape effects |
| `LOADER_FRAME_MS` | `33` | Loading-animation repaint interval, roughly 30 FPS |
| `BUSY_DOTS` / `BUSY_SECS_PER_TURN` | `8` / `1.0` | Busy indicator dot count and rotation speed |
| `AUDIO_QUEUE_CHUNKS` | `32` | Decoded audio chunks waiting for the sound device in embedded playback |
| `AUDIO_RESYNC_SECS` | `0.05` | Maximum tolerated picture/sound drift before resynchronizing |
| `AUDIO_DEFAULT_VOLUME` | `1.0` | Starting embedded-video volume |
| `AUDIO_SYNC_OFFSET_SECS` | `0.0` | Picture/sound sync offset; positive shows the picture later |
| `AUDIO_START_WAIT_SECS` | `2.0` | Seconds to wait for the sound device before playing without sound |
| `VIDEO_VOLUME_SLIDER_LENGTH` | `90.0` | Floating embedded-video volume control width, in points |
| `VIDEO_VOLUME_HOVER_MARGIN` | `10.0` | Pointer margin around the speaker and floating volume panel before it closes |
| `VIDEO_SEEK_STEP_SECS` | `5.0` | Seconds jumped by Shift+Left / Shift+Right in an embedded video |
| `VIDEO_VOLUME_STEP` | `0.1` | Volume change from Shift+Up / Shift+Down |
| `VIDEO_THUMB_SEEK_FRACTION` | `0.1` | Where a video thumbnail frame is sought from (fraction of duration) |
| `VIDEO_THUMB_MAX_PACKETS` | `600` | Maximum packets read while looking for a decodable thumbnail frame |

Each preloaded photo uses roughly width × height × 4 bytes of memory (about 48 MB for a 12-megapixel photo). Lower the preload numbers if memory matters more than speed.

## Known limitations

- Videos open in your default player unless the app was built with the optional `video` feature.
- Embedded-video support depends on the FFmpeg codecs and shared libraries available on the build machine.
- Video thumbnails require a build with the optional `video` feature; other builds show a generic video icon.
- A built-in JPEG EXIF preview is used only when a usable preview is within the first 256 KB of the file; otherwise the app falls back to normal full thumbnail decoding.
- The full-window thumbnail grid pauses full-size loading and playback behind it.
- Photos are decoded at up to `MAX_TEXTURE_SIDE` pixels, so very deep zoom on large photos can look soft.
- Favorites added or removed outside the app aren't noticed until you reopen the folder.
- Subfolders are shown only when you tick **View → Include subfolders** (up to 100,000 files, 12 levels deep).
- Favorites are tracked per opened folder: a favorite made while browsing a subfolder directly lives in that subfolder's own `Favorites` folder.
- Each file opened from Windows Explorer starts a new window.
- "Date" sorting uses the file's last-modified time, not the date a photo was taken.
- The window size is remembered, but not its position.
- Slideshows display photos only; video files are skipped.
- Delete is supported through the system Recycle Bin / Trash mechanism, while undo is available on Windows and Linux only.
- Embedded-video playback can use extra CPU and memory while decoding, and videos wider than 1920 pixels are scaled down.

## Security and changelog

- See [SECURITY.md](SECURITY.md) for how to report a vulnerability and what the app does and doesn't do.
- See [CHANGELOG.md](CHANGELOG.md) for what changed in each release.
- See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for bundled FFmpeg licensing and source information.

## Dependencies

[eframe / egui](https://github.com/emilk/egui) (GUI), [image](https://crates.io/crates/image) (decoding), [rfd](https://crates.io/crates/rfd) (file and folder pickers), [trash](https://crates.io/crates/trash) (Recycle Bin), [open](https://crates.io/crates/open) (launch videos in the default player), [ffmpeg-next](https://crates.io/crates/ffmpeg-next) (optional, video playback). See `Cargo.toml` for versions.

## License

Released under the [MIT License](LICENSE).

Third-party libraries used by this project are distributed under their own licenses; see `Cargo.toml` for the list of dependencies.