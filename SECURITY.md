# Security Policy

## Supported versions

Security fixes are provided for the latest release only. Please update to the newest version from the
[Releases](../../releases) page before reporting an issue.

## Reporting a vulnerability

Please **do not open a public issue** for security problems.

Report it privately using GitHub's private vulnerability reporting:
go to the **Security** tab of this repository and click **Report a vulnerability**.

Include, if you can:
- what you found and why it is a security problem
- steps or a sample file that reproduces it
- the app version and your operating system

You can expect an acknowledgement within about 7 days. This is a small, volunteer-run project, so fix
times vary, but valid reports are taken seriously and you will be credited in the release notes if you wish.

## What this app does (and doesn't) do

- It reads photos and videos from the folder you open, and writes media copies only to a `Favorites` subfolder inside it. It separately saves application settings in the user config folder.
- Deleting a file moves it to the Recycle Bin / Trash. The app never permanently deletes files.
- Rotation and zoom change only the on-screen view, never your files.
- It does not collect telemetry and does not intentionally make network connections. Videos are opened with FFmpeg restricted to local files, so a crafted video cannot make it fetch anything from the network.
- It saves your last folder, filter, sort order, slideshow interval, volume and window size in a small settings file in your user config folder. Nothing is sent anywhere.

## Verifying a download

Each release includes a `SHA256SUMS.txt` file. To check a download:

```bash
# Linux / macOS
sha256sum -c SHA256SUMS.txt --ignore-missing

# Windows (PowerShell): compare the output with the matching line in SHA256SUMS.txt
Get-FileHash .\media-viewer-v<version>-windows-x86_64.zip -Algorithm SHA256
```

Release files also carry a build attestation proving they were built by this repository's workflow.
With the [GitHub CLI](https://cli.github.com/) installed:

```bash
gh attestation verify <downloaded-file> --repo shua-shua-jo/media-viewer
```

## Known caveats

- Release builds are not code-signed yet, so Windows SmartScreen and macOS Gatekeeper may show a warning
  the first time you run the app.
- The app decodes image files using the existing third-party `image` library. Animated GIF frames and thumbnails are also decoded in background workers using that same library. This adds no network activity or dependencies. Keeping the app updated is the best protection against malformed-file bugs.
- The Windows and Linux downloads include FFmpeg (unmodified LGPL builds) to play videos. FFmpeg is a large C library that reads untrusted files, so malformed-video bugs are a realistic risk. Each release bundles the FFmpeg 9.1 release series selected by the build workflow, so keep the app updated. The macOS downloads do not include FFmpeg.