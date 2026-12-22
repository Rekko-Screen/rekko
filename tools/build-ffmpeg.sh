#!/usr/bin/env bash
# Builds the small FFmpeg that Rekko uses on Linux and macOS to encode and read
# recordings (Windows uses Media Foundation instead). Only the parts Rekko needs
# are built, statically, into one program that ships next to Rekko as
# rekko-ffmpeg.
#
#   tools/build-ffmpeg.sh <rust target triple> <output file>
#   tools/build-ffmpeg.sh --sources <folder>   (only download the sources used)
#
# Linux: H.264 with x264 and HEVC with x265 (both GPL, so this FFmpeg is GPL),
#        MP3 with LAME, the camera with Video4Linux.
# macOS: H.264 and HEVC with VideoToolbox (the Mac's own encoder, on its media
#        engine), AAC with AudioToolbox, MP3 with LAME, the camera with
#        AVFoundation. No GPL parts: LGPL.
#
# REKKO_SOURCES may name a folder that already holds the source archives
# (ffmpeg.tar.xz, x264.tar.gz, x265.tar.gz, lame.tar.gz); the others are
# downloaded. FFMPEG_VERSION may pick another FFmpeg release.
set -euo pipefail

# An absolute path, also for one that doesn't exist yet (macOS's realpath has no -m).
abspath() { case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s\n' "$PWD/$1" ;; esac; }

SCRIPT="$(abspath "$0")"
TARGET="$1"
OUT="$(abspath "$2")"
SOURCES_ONLY=
[ "$TARGET" = --sources ] && SOURCES_ONLY="$OUT"
FFMPEG_VERSION="${FFMPEG_VERSION:-7.1.1}"
X264_COMMIT=31e19f92f00c7003fa115047ce50978bc98c3a0d
X265_VERSION=4.1
LAME_VERSION=3.100

ROOT="$(mktemp -d)"
PREFIX="$ROOT/prefix"
JOBS="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"
mkdir -p "$PREFIX"
cd "$ROOT"

# fetch <name> <url>: the archive from REKKO_SOURCES when it's there.
fetch() {
  if [ -n "$SOURCES_ONLY" ]; then
    return 0
  elif [ -n "${REKKO_SOURCES:-}" ] && [ -f "$REKKO_SOURCES/$1" ]; then
    cp "$REKKO_SOURCES/$1" "$1"
  else
    curl -fsSL --retry 5 --retry-delay 5 "$2" -o "$1"
  fi
}
# unpack <archive> <folder>: into a folder of that name, whatever the archive calls it.
unpack() {
  mkdir -p "$2"
  tar xf "$1" -C "$2" --strip-components=1
}

# --sources: the exact archives every build uses (FFmpeg's licence asks that
# its source goes with the program), then stop.
if [ -n "$SOURCES_ONLY" ]; then
  mkdir -p "$SOURCES_ONLY"
  get() { curl -fsSL --retry 5 --retry-delay 5 "$2" -o "$SOURCES_ONLY/$1"; }
  get "ffmpeg-$FFMPEG_VERSION.tar.xz" "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz"
  get "x264-$X264_COMMIT.tar.gz" "https://code.videolan.org/videolan/x264/-/archive/$X264_COMMIT/x264-$X264_COMMIT.tar.gz"
  get "x265_$X265_VERSION.tar.gz" "https://bitbucket.org/multicoreware/x265_git/downloads/x265_$X265_VERSION.tar.gz"
  get "lame-$LAME_VERSION.tar.gz" "https://downloads.sourceforge.net/project/lame/lame/$LAME_VERSION/lame-$LAME_VERSION.tar.gz"
  cp "$SCRIPT" "$SOURCES_ONLY/build-ffmpeg.sh"
  ls -l "$SOURCES_ONLY"
  exit 0
fi

common=(
  --disable-everything --disable-autodetect --disable-doc --disable-debug --disable-network
  --disable-ffplay --disable-ffprobe --enable-static --disable-shared
  --enable-swscale --enable-swresample --enable-zlib
  --enable-protocol=file,pipe,fd
  --enable-demuxer=rawvideo,pcm_s16le,pcm_f32le,mov,matroska,wav,mp3,aac,flac,asf,ogg
  --enable-muxer=mp4,ipod,mov,matroska,webm,wav,mp3,flac,asf,adts,null,rawvideo,pcm_s16le
  --enable-encoder=aac,pcm_s16le,flac,wmv2,wmav2,rawvideo,libmp3lame
  --enable-decoder=h264,hevc,aac,mp3,mp3float,flac,pcm_s16le,pcm_f32le,wmv1,wmv2,wmv3,vc1,wmav1,wmav2,rawvideo,vp8,vp9,mpeg4,opus,vorbis,alac,mjpeg
  --enable-parser=h264,hevc,aac,mpegaudio,flac,vp8,vp9,mpeg4video,opus,vorbis
  --enable-bsf=h264_mp4toannexb,hevc_mp4toannexb,aac_adtstoasc,extract_extradata
  --enable-filter=scale,format,aresample,aformat,anull,null,copy,volume,pad,fps,amix,apad,atrim,trim,setpts,asetpts,testsrc2
  --enable-indev=lavfi
  --enable-libmp3lame
)

lame() {
  # LAME, the MP3 encoder. Its configure scripts predate Apple silicon, so the
  # build and host are named for it.
  fetch lame.tar.gz "https://downloads.sourceforge.net/project/lame/lame/$LAME_VERSION/lame-$LAME_VERSION.tar.gz"
  unpack lame.tar.gz lame
  (cd lame && ./configure --prefix="$PREFIX" --enable-static --disable-shared \
    --disable-frontend --disable-decoder --with-pic "$@" && make -j"$JOBS" && make install)
}

case "$TARGET" in
  *-linux-*)
    fetch x264.tar.gz "https://code.videolan.org/videolan/x264/-/archive/$X264_COMMIT/x264-$X264_COMMIT.tar.gz"
    unpack x264.tar.gz x264
    (cd x264 && ./configure --prefix="$PREFIX" --enable-static --enable-pic --disable-cli \
      --disable-opencl --disable-lavf --disable-swscale --disable-ffms --disable-gpac --disable-lsmash \
      && make -j"$JOBS" && make install)

    fetch x265.tar.gz "https://bitbucket.org/multicoreware/x265_git/downloads/x265_$X265_VERSION.tar.gz"
    unpack x265.tar.gz x265
    build_x265() {
      rm -rf x265/out
      cmake -S x265/source -B x265/out -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$PREFIX" \
        -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DENABLE_PIC=ON \
        -DENABLE_LIBNUMA=OFF "$@" && cmake --build x265/out -j"$JOBS" && cmake --install x265/out
    }
    # Its hand-written assembly makes it several times faster. An older
    # compiler that doesn't know SVE2 (ARM) builds the rest of it, and one
    # that can't build any of it still gets a working, slower x265.
    build_x265 || build_x265 -DENABLE_SVE2=OFF || build_x265 -DENABLE_ASSEMBLY=OFF

    lame
    # The camera (Video4Linux), for the camera bubble.
    extra=(--enable-gpl --enable-libx264 --enable-libx265 --enable-encoder=libx264,libx265 --enable-indev=v4l2
      --pkg-config-flags=--static --extra-cflags="-I$PREFIX/include" --extra-ldflags="-L$PREFIX/lib -static-libgcc"
      --extra-libs="-lpthread -lm -ldl -lstdc++")
    ;;
  aarch64-apple-darwin|x86_64-apple-darwin)
    arch="${TARGET%%-*}"
    clang_arch="$arch"
    [ "$arch" = aarch64 ] && clang_arch=arm64
    export MACOSX_DEPLOYMENT_TARGET=11.0
    CC="clang -arch $clang_arch" CFLAGS="-O2 -mmacosx-version-min=11.0" \
      lame --host="$arch-apple-darwin" --build="$(uname -m | sed s/arm64/aarch64/)-apple-darwin"
    # The camera (AVFoundation), for the camera bubble.
    extra=(--enable-videotoolbox --enable-audiotoolbox
      --enable-avfoundation --enable-coremedia --enable-corevideo --enable-corefoundation --enable-indev=avfoundation
      --enable-encoder=h264_videotoolbox,hevc_videotoolbox,aac_at
      --enable-cross-compile --arch="$clang_arch" --target-os=darwin --cc="clang -arch $clang_arch"
      --extra-cflags="-mmacosx-version-min=11.0 -I$PREFIX/include"
      --extra-ldflags="-mmacosx-version-min=11.0 -arch $clang_arch -L$PREFIX/lib"
      --disable-x86asm)
    ;;
  *) echo "unsupported target $TARGET" >&2; exit 1 ;;
esac

fetch ffmpeg.tar.xz "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz"
unpack ffmpeg.tar.xz ffmpeg
cd ffmpeg
PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig" ./configure --prefix="$PREFIX" "${common[@]}" "${extra[@]}" \
  || { tail -50 ffbuild/config.log; exit 1; }
make -j"$JOBS"
mkdir -p "$(dirname "$OUT")"
cp ffmpeg "$OUT"
strip "$OUT" 2>/dev/null || true
"$OUT" -hide_banner -encoders | grep -E 'libx26|videotoolbox|mp3|aac' || true
# The camera input must be there (the camera bubble needs it).
"$OUT" -hide_banner -devices | grep -E 'v4l2|avfoundation'
ls -l "$OUT"
