#!/usr/bin/env bash
# Builds the trimmed, static FFmpeg that V-O-U-Y VIDEO links into its executable.
#
#   scripts/build-ffmpeg.sh [linux|windows|macos][-arch] [output-dir]
#
# Sources come from GitHub mirrors and are pinned. "windows" (or "windows-x86_64") cross-compiles
# with mingw-w64 from Linux, or builds natively inside MSYS2. Nothing here needs root.
# VV_SRC keeps the sources somewhere else, JOBS limits the number of compiler processes.
set -euo pipefail

TARGET="${1:-}"
if [ -z "$TARGET" ]; then
  case "$(uname -s)" in
    Darwin) TARGET=macos ;;
    MINGW*|MSYS*) TARGET=windows ;;
    *) TARGET=linux ;;
  esac
fi
HERE="$(cd "$(dirname "$0")/.." && pwd)"
case "$TARGET" in *-*) VV_ARCH="${TARGET#*-}"; TARGET="${TARGET%%-*}" ;; esac
case "$TARGET" in linux|windows|macos) ;; *) echo "Unknown target $TARGET. Use linux, windows or macos." >&2; exit 2 ;; esac
ARCH="${VV_ARCH:-$(uname -m)}"
if [ "$TARGET" = windows ] && [ "$ARCH" != x86_64 ]; then echo "Windows builds are x86_64 only." >&2; exit 2; fi
OUT="${2:-$HERE/third_party/ffmpeg/$TARGET-$ARCH}"
SRC="${VV_SRC:-$HERE/third_party/src}"
JOBS="${JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)}"
mkdir -p "$OUT" "$SRC" "$SRC/logs"

FFMPEG_TAG=n8.0
X264_REV=c24e06c2e184345ceb33eb20a15d1024d9fd3497
OPUS_TAG=v1.5.2
VPX_TAG=v1.15.2
DAV1D_TAG=1.5.1
LAME_REV=1f5cc9487284d5950343aa5d4f70de433468070a
NV_TAG=n13.0.19.0

fetch() { # name url ref
  [ -d "$SRC/$1/.git" ] && return 0
  mkdir -p "$SRC/$1" && git -C "$SRC/$1" init -q
  git -C "$SRC/$1" remote add origin "$2"
  GIT_LFS_SKIP_SMUDGE=1 git -C "$SRC/$1" fetch -q --depth 1 origin "$3"
  git -C "$SRC/$1" checkout -q FETCH_HEAD
}
step() { # name command...   (skips work that already finished for this output directory)
  local name="$1"; shift
  [ -f "$OUT/.done-$name" ] && return 0
  echo "== $name ($TARGET-$ARCH)"
  if ! ( "$@" ) >"$SRC/logs/$TARGET-$ARCH-$name.log" 2>&1; then
    tail -30 "$SRC/logs/$TARGET-$ARCH-$name.log"; exit 1
  fi
  touch "$OUT/.done-$name"
}
workdir() { rm -rf "$SRC/build-$TARGET-$ARCH-$1"; mkdir -p "$SRC/build-$TARGET-$ARCH-$1"; cd "$SRC/build-$TARGET-$ARCH-$1"; }

CROSS=""; HOSTFLAG=""; CMAKE_EXTRA=(); VPX_TARGET=""; MESON_CROSS=(); FF_CC=()
if [ "$TARGET" = windows ] && [ "$(uname -s)" = Linux ]; then
  CROSS=x86_64-w64-mingw32-
  HOSTFLAG="--host=x86_64-w64-mingw32"
  VPX_TARGET="--target=x86_64-win64-gcc"
  # Debian and Ubuntu ship two thread models. The posix one matches winpthreads, which libvpx uses.
  for v in -posix ""; do if command -v "${CROSS}gcc$v" >/dev/null; then export CC="${CROSS}gcc$v" CXX="${CROSS}g++$v"; break; fi; done
  [ -n "${CC:-}" ] || { echo "Install mingw-w64 first (Debian, Ubuntu: apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64)." >&2; exit 1; }
  FF_CC=(--cc="$CC" --cxx="$CXX")
  CMAKE_EXTRA=(-DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=AMD64 -DCMAKE_C_COMPILER=$CC -DCMAKE_CXX_COMPILER=$CXX -DCMAKE_RC_COMPILER=${CROSS}windres)
  cat > "$SRC/mingw.txt" <<M
[binaries]
c = '$CC'
cpp = '$CXX'
ar = '${CROSS}ar'
strip = '${CROSS}strip'
windres = '${CROSS}windres'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
M
  MESON_CROSS=(--cross-file "$SRC/mingw.txt")
fi

fetch ffmpeg https://github.com/FFmpeg/FFmpeg "refs/tags/$FFMPEG_TAG"
fetch x264 https://github.com/mirror/x264 "$X264_REV"
fetch opus https://github.com/xiph/opus "refs/tags/$OPUS_TAG"
fetch vpx https://github.com/webmproject/libvpx "refs/tags/$VPX_TAG"
fetch dav1d https://github.com/videolan/dav1d "refs/tags/$DAV1D_TAG"
fetch lame https://github.com/lameproject/lame "$LAME_REV"
[ "$TARGET" = macos ] || fetch nvheaders https://github.com/FFmpeg/nv-codec-headers "refs/tags/$NV_TAG"

b_x264() { workdir x264; "$SRC/x264/configure" --prefix="$OUT" --enable-static --enable-pic --disable-cli \
  --bit-depth=all --disable-opencl ${CROSS:+--cross-prefix=$CROSS} $HOSTFLAG; make -j"$JOBS"; make install; }
b_opus() { workdir opus; cmake "$SRC/opus" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$OUT" -DCMAKE_INSTALL_LIBDIR=lib \
  -DBUILD_SHARED_LIBS=OFF -DOPUS_BUILD_TESTING=OFF -DOPUS_BUILD_PROGRAMS=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
  -DOPUS_FORTIFY_SOURCE=OFF -DOPUS_STACK_PROTECTOR=OFF ${CMAKE_EXTRA[@]+"${CMAKE_EXTRA[@]}"}; cmake --build . -j"$JOBS"; cmake --install .; }
b_vpx() { workdir vpx; CROSS="$CROSS" "$SRC/vpx/configure" --prefix="$OUT" $VPX_TARGET --disable-examples --disable-tools --disable-docs \
  --disable-unit-tests --disable-vp8 --disable-vp9-decoder --enable-vp9-highbitdepth --enable-pic --enable-static --disable-shared \
  --enable-runtime-cpu-detect; make -j"$JOBS"; make install; }
b_dav1d() { workdir dav1d; meson setup . "$SRC/dav1d" ${MESON_CROSS[@]+"${MESON_CROSS[@]}"} --prefix="$OUT" --libdir=lib --buildtype=release \
  --default-library=static -Denable_tools=false -Denable_tests=false -Db_staticpic=true; ninja -j"$JOBS"; ninja install; }
b_lame() { workdir lame; "$SRC/lame/configure" --prefix="$OUT" --enable-static --disable-shared --disable-frontend --with-pic \
  --disable-decoder $HOSTFLAG; make -j"$JOBS"; make install; }
b_nvheaders() { make -C "$SRC/nvheaders" PREFIX="$OUT" install; }

step x264 b_x264
step opus b_opus
step vpx b_vpx
step dav1d b_dav1d
step lame b_lame
[ "$TARGET" = macos ] || step nvheaders b_nvheaders

DEMUX=mov,matroska,avi,mpegts,mpegps,flv,asf,mxf,ogg,wav,aiff,flac,mp3,aac,ac3,eac3,gif,image2,image2pipe,apng,webm_dash_manifest,rawvideo,w64,caf,dv,h264,hevc,m4v,mpegvideo,obu,ivf,amr,r3d,concat,yuv4mpegpipe,srt,ass,webvtt,png_pipe,jpeg_pipe,webp_pipe,tiff_pipe,bmp_pipe,exr_pipe,psd_pipe,dpx_pipe,svg_pipe,hdr_pipe,nut
MUX=mp4,mov,matroska,webm,avi,mpegts,mxf,mxf_opatom,gif,apng,image2,wav,w64,flac,mp3,ogg,opus,ipod,adts,aiff,null,nut
DEC=h264,hevc,vp8,vp9,av1,libdav1d,mpeg1video,mpeg2video,mpeg4,msmpeg4v1,msmpeg4v2,msmpeg4v3,wmv1,wmv2,wmv3,vc1,h263,flv,theora,prores,prores_raw,dnxhd,cfhd,mjpeg,mjpegb,png,apng,webp,gif,tiff,bmp,exr,dpx,psd,targa,jpeg2000,hdr,ffv1,huffyuv,ffvhuff,utvideo,qtrle,rawvideo,v210,v210x,v410,r210,r10k,dvvideo,cinepak,svq1,svq3,rpza,aac,aac_latm,ac3,eac3,dca,truehd,mlp,mp1,mp2,mp3,mp3float,opus,vorbis,flac,alac,wavpack,wmav1,wmav2,wmapro,wmavoice,ape,tta,amrnb,amrwb,pcm_*,adpcm_*,ass,srt,subrip,webvtt,mov_text
ENC=libx264,libvpx_vp9,prores_ks,dnxhd,mjpeg,png,apng,gif,tiff,ffv1,rawvideo,v210,libopus,libmp3lame,aac,flac,alac,pcm_s16le,pcm_s24le,pcm_s32le,pcm_f32le,pcm_s16be,pcm_s24be,mov_text,srt,webvtt
[ "$TARGET" = macos ] || ENC=$ENC,h264_nvenc,hevc_nvenc,av1_nvenc
PLAT=()
case "$TARGET" in
  windows)
    ENC=$ENC,h264_mf,hevc_mf,av1_mf
    HWA=""; for c in h264 hevc vp9 av1 mpeg2 vc1 wmv3; do HWA=$HWA,${c}_d3d11va,${c}_d3d11va2,${c}_dxva2; done
    PLAT=(--target-os=mingw32 --arch=x86_64 --enable-mediafoundation --enable-d3d11va --enable-dxva2 --enable-hwaccel="${HWA#,}" --enable-w32threads
      --disable-pthreads ${CROSS:+--cross-prefix=$CROSS --enable-cross-compile} ${FF_CC[@]+"${FF_CC[@]}"}) ;;
  macos) ENC=$ENC,h264_videotoolbox,hevc_videotoolbox,prores_videotoolbox; PLAT=(--enable-videotoolbox --enable-audiotoolbox --arch="$ARCH") ;;
  *) PLAT=(--enable-pthreads) ;;
esac
NV=(--enable-ffnvcodec --enable-nvenc); [ "$TARGET" = macos ] && NV=()

b_ffmpeg() {
  workdir ffmpeg
  PKG_CONFIG_LIBDIR="$OUT/lib/pkgconfig" "$SRC/ffmpeg/configure" --prefix="$OUT" --pkg-config=pkg-config --pkg-config-flags=--static \
    --enable-gpl --enable-version3 --enable-static --disable-shared --enable-pic --disable-programs --disable-doc --disable-debug \
    --disable-autodetect --disable-network --disable-everything --disable-avdevice --enable-zlib \
    --enable-libx264 --enable-libopus --enable-libvpx --enable-libdav1d --enable-libmp3lame ${NV[@]+"${NV[@]}"} \
    --extra-cflags="-I$OUT/include" --extra-ldflags="-L$OUT/lib" --extra-libs="-lm" \
    --enable-demuxer="$DEMUX" --enable-muxer="$MUX" --enable-decoder="$DEC" --enable-encoder="$ENC" \
    --enable-parsers --enable-bsfs --enable-protocol=file,pipe,concat,data \
    --enable-filter=yadif,bwdif,scale,format,aformat,aresample,buffer,buffersink,abuffer,abuffersink,null,anull \
    "${PLAT[@]}" || { tail -40 ffbuild/config.log; exit 1; }
  make -j"$JOBS"; make install
}
if [ "$TARGET" = windows ] && [ -n "$CROSS" ] && [ ! -f "$OUT/lib/libz.a" ]; then
  fetch zlib https://github.com/madler/zlib refs/tags/v1.3.1
  b_zlib() { cd "$SRC/zlib"; make -f win32/Makefile.gcc clean || true; make -f win32/Makefile.gcc PREFIX=$CROSS CC="$CC" -j"$JOBS" libz.a; cp libz.a "$OUT/lib/"; cp zlib.h zconf.h "$OUT/include/"; }
  step zlib b_zlib
fi
step ffmpeg b_ffmpeg

# scripts/licenses.sh puts these into every package.
b_licenses() {
  mkdir -p "$OUT/licenses"; cd "$SRC"
  cp ffmpeg/COPYING.GPLv3 "$OUT/licenses/FFmpeg-GPL-3.txt"
  cp x264/COPYING "$OUT/licenses/x264-GPL-2.txt"
  cp lame/COPYING "$OUT/licenses/LAME-LGPL-2.txt"
  cp opus/COPYING "$OUT/licenses/Opus-BSD.txt"
  cp dav1d/COPYING "$OUT/licenses/dav1d-BSD.txt"
  cat vpx/LICENSE vpx/PATENTS > "$OUT/licenses/libvpx-BSD.txt"
  [ "$TARGET" = macos ] || sed -n '2,/\*\//{s/^ \*\/*//;s/^ //;p;}' nvheaders/include/ffnvcodec/nvEncodeAPI.h > "$OUT/licenses/nv-codec-headers-MIT.txt"
  if [ "$TARGET" = windows ] && [ -f zlib/LICENSE ]; then cp zlib/LICENSE "$OUT/licenses/zlib.txt"; fi
}
step licenses b_licenses
echo "FFmpeg for $TARGET-$ARCH is in $OUT"
du -ch "$OUT"/lib/*.a | tail -12
