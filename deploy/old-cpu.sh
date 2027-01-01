#!/bin/sh
# Runs the small ffmpeg and Gemello on a processor without AVX, as that of
# many a NAS: a compiler may aim at more recent ones without a word.
#
#   deploy/old-cpu.sh <ffmpeg> <gemello>
#
# QEMU_USER: qemu-x86_64, installed from the packages when not given.
set -eu
FFMPEG=$1
GEMELLO=$2
CLIP=$(dirname "$0")/../crates/gemello-core/tests/data/clip.mp4
if [ -z "${QEMU_USER:-}" ]; then
	sudo apt-get install -y --no-install-recommends qemu-user-static >/dev/null
	QEMU_USER=qemu-x86_64-static
fi
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT

"$QEMU_USER" -cpu Westmere "$FFMPEG" -v error -fd 0 -i fd: -frames:v 1 \
	-f image2pipe -c:v mjpeg - <"$CLIP" >"$T/frame.jpg"
[ -s "$T/frame.jpg" ]
echo "ffmpeg: ok"

# An agent opens its index (SQLite), makes its keys, reads a folder.
mkdir "$T/files"
cp "$CLIP" "$T/files/"
HOME="$T" timeout 20 "$QEMU_USER" -cpu Westmere "$GEMELLO" agent --bind 127.0.0.1:17499 \
	--index "$T/index.db" --root "$T/files" --name old --no-discovery >"$T/log" 2>&1 && s=0 || s=$?
# 124: still there at the end.
[ "$s" = 124 ] && grep -q 'Pairing code' "$T/log" || { cat "$T/log"; echo "gemello: $s"; exit 1; }
echo "gemello: ok"
