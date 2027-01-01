# Third-party software

## FFmpeg

On Linux (and so on a QNAP NAS), the `gemello` program carries a small build of
[FFmpeg](https://ffmpeg.org), a separate program it runs to read pictures of
videos and the start of sounds. It is only used where no complete ffmpeg is
installed.

- FFmpeg is © the FFmpeg developers, under the
  [GNU Lesser General Public License, version 2.1](deploy/ffmpeg/COPYING.LGPLv2.1)
  or later. It is not covered by Gemello's own licence. FFmpeg is a trademark of
  Fabrice Bellard.
- It is built without changes and without any GPL or non-free part, by
  [`deploy/ffmpeg/build.sh`](deploy/ffmpeg/build.sh), which gives its version and options.
- Its exact source is attached to every
  [release](https://github.com/jeanpylone/gemello/releases) (`ffmpeg-*.tar.xz`).
- To use another one, install a complete ffmpeg, which goes first, or build
  Gemello with `GEMELLO_FFMPEG=/path/to/ffmpeg`.

Some formats may be covered by patents in some countries.
