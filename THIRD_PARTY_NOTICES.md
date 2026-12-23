# Third-party notices

## FFmpeg (video playback in the Windows and Linux downloads)

The Windows and Linux downloads of Media Viewer include FFmpeg libraries (libavcodec, libavformat,
libavutil, libswresample and libswscale) so that videos can play inside the app.

- FFmpeg is copyright the FFmpeg developers and is licensed under the GNU Lesser General Public
  License (LGPL). The license text for the exact build that is included is in
  `licenses/FFmpeg-LICENSE.txt`.
- The libraries are unmodified, prebuilt "LGPL, shared" builds from
  <https://github.com/BtbN/FFmpeg-Builds>. The exact FFmpeg version is in
  `licenses/FFmpeg-VERSION.txt`.
- They are separate shared libraries (`.dll` files next to the program on Windows, `.so` files in the
  `lib` folder on Linux), not compiled into Media Viewer. You can replace them with your own build of
  FFmpeg of the same major version.
- FFmpeg's source code is available from <https://ffmpeg.org/download.html>. The build scripts and
  source revisions used for these builds are at <https://github.com/BtbN/FFmpeg-Builds>. If you have
  trouble finding the source for a particular release, open an issue at
  <https://github.com/shua-shua-jo/media-viewer/issues> and we will help you get it.
- FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project.

The macOS downloads do not include FFmpeg: videos there open in your default video player.
