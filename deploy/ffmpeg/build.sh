#!/bin/sh
# Builds the small ffmpeg that Gemello carries on Linux (LGPL 2.1 or later):
# only what it takes to read a frame of a video or the start of a sound, from
# an open file (`fd:`) to a pipe. No network, no other file, no device.
#
#   deploy/ffmpeg/build.sh <output file> [working folder]
#
# Needs: a C compiler for musl (musl-tools), make, xz, and nasm on x86_64.
set -eu
VERSION=9.0.3
SHA256=ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da
OUT=$(realpath -m "$1")
WORK=$(realpath -m "${2:-$(mktemp -d)}")
mkdir -p "$WORK" "$(dirname "$OUT")"
cd "$WORK"

TAR=ffmpeg-$VERSION.tar.xz
[ -f "$TAR" ] || curl -sSfL --retry 3 -o "$TAR" "https://ffmpeg.org/releases/$TAR"
echo "$SHA256  $TAR" | sha256sum -c - >/dev/null
rm -rf src
mkdir src
tar -xJf "$TAR" -C src --strip-components=1
cd src

# Broken files are the rule in old archives: everything stays checked.
DECODERS=h264,hevc,mpeg4,msmpeg4v1,msmpeg4v2,msmpeg4v3,mpeg1video,mpeg2video,mjpeg,h263,h263i,h263p,flv,vp6,vp6a,vp6f,vp8,vp9,wmv1,wmv2,wmv3,vc1,theora,dvvideo,prores,cinepak,svq1,svq3,indeo3,indeo5,msvideo1,rawvideo
DECODERS=$DECODERS,aac,aac_latm,mp1,mp2,mp3,ac3,eac3,dca,truehd,mlp,flac,alac,ape,wavpack,vorbis,opus,wmav1,wmav2,wmapro,wmalossless,amrnb,amrwb,adpcm_ms,adpcm_ima_wav,adpcm_ima_qt
DECODERS=$DECODERS,pcm_s16le,pcm_s16be,pcm_u8,pcm_s8,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f32be,pcm_f64le,pcm_alaw,pcm_mulaw,pcm_bluray,pcm_dvd
DEMUXERS=mov,matroska,avi,mpegts,mpegps,mpegvideo,m4v,h264,hevc,flv,asf,dv,mxf,ogg,wav,w64,mp3,aac,ac3,eac3,flac,aiff,ape,wv,amr,caf,dts
PARSERS=h264,hevc,mpeg4video,mpegvideo,mpegaudio,mjpeg,h263,vp8,vp9,vc1,aac,aac_latm,ac3,dca,mlp,flac,opus,vorbis,dvd_nav

# For any processor, whatever the compiler aims at by default: ffmpeg chooses
# its faster code when it runs.
case $(uname -m) in
x86_64) EXTRA_CFLAGS="-march=x86-64 -mtune=generic ${EXTRA_CFLAGS:-}" ;;
esac

./configure \
	--cc="${CC:-musl-gcc}" --extra-cflags="-static ${EXTRA_CFLAGS:-}" --extra-ldflags="-static -Wl,--gc-sections -Wl,-z,relro,-z,now" \
	--enable-static --disable-shared --disable-debug --disable-doc --disable-autodetect \
	--disable-everything --disable-network --disable-avdevice --disable-ffplay --disable-ffprobe --enable-small \
	${EXTRA_CONFIGURE:-} \
	--enable-protocol=fd,pipe --enable-bsf=extract_extradata \
	--enable-decoder=$DECODERS --enable-demuxer=$DEMUXERS --enable-parser=$PARSERS \
	--enable-encoder=mjpeg,rawvideo,pcm_s16le --enable-muxer=image2pipe,rawvideo,pcm_s16le \
	--enable-filter=scale,format,null,transpose,hflip,vflip,rotate,aformat,anull,aresample,atrim,trim \
	>configure.log 2>&1 || { tail -20 configure.log ffbuild/config.log; exit 1; }
# Nothing under the GPL, nothing that may not be given away.
grep -q '^License: LGPL version 2.1 or later' configure.log
make -j"$(nproc)" ffmpeg >make.log 2>&1 || { tail -30 make.log; exit 1; }
strip -s -o "$OUT" ffmpeg
ls -l "$OUT"
