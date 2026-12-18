#!/usr/bin/env bash
# Run from the repository root in an x86-64 Linux environment (WSL).
set -euo pipefail
project="$PWD"
cache="$project/.build/compact"
mkdir -p "$cache/libs"
temp=$(mktemp -d /tmp/bloom-mingw.XXXXXXXX)
trap 'rm -rf -- "$temp"' EXIT

# Use system build tools, or an isolated toolchain on a minimal Ubuntu WSL install.
HOSTCC=gcc
if ! command -v x86_64-w64-mingw32-gcc >/dev/null; then
  . /etc/os-release
  if [[ "$ID" != ubuntu || "$(uname -m)" != x86_64 ]]; then
    echo "Install MinGW-w64 (x86_64 POSIX), gcc, make, pkg-config, nasm and zstd." >&2
    exit 1
  fi
  cd "$cache"
  mkdir -p apt/lists/partial apt/archives/partial
  echo "deb https://archive.ubuntu.com/ubuntu $VERSION_CODENAME main universe" > apt/bloom.list
  apt_options=(
    -o Dir::Etc::sourcelist="$cache/apt/bloom.list" -o Dir::Etc::sourceparts=-
    -o Dir::State::lists="$cache/apt/lists" -o Dir::Cache::archives="$cache/apt/archives"
    -o Acquire::Languages=none -o Acquire::Retries=1 -o Acquire::ForceIPv4=true
    -o APT::Sandbox::User="$(id -un)" -o Debug::NoLocking=true
  )
  if ! compgen -G "apt/lists/*_${VERSION_CODENAME}_InRelease" >/dev/null; then
    apt-get "${apt_options[@]}" update
  fi
  apt-get "${apt_options[@]}" -y --no-install-recommends --download-only install \
    gcc-mingw-w64-x86-64-posix make pkgconf nasm zstd gcc libc6-dev
  mkdir "$temp/sys"
  for p in apt/archives/*.deb; do dpkg-deb -x "$p" "$temp/sys"; done
  export PATH="$temp/sys/usr/bin:$PATH"
  export LD_LIBRARY_PATH="$temp/sys/usr/lib/x86_64-linux-gnu"
  ln -sf x86_64-w64-mingw32-gcc-posix "$temp/sys/usr/bin/x86_64-w64-mingw32-gcc"
  ln -sf pkgconf "$temp/sys/usr/bin/pkg-config"
  HOSTCC="gcc --sysroot=$temp/sys -static"
fi

cd "$cache/libs"
manifest="$project/scripts/ffmpeg.sha256"
while read -r hash name; do
  if [[ -f "$name" ]] && echo "$hash  $name" | sha256sum --status -c -; then continue; fi
  if [[ "$name" == ffmpeg-* ]]; then
    mirrors=(https://ffmpeg.org/releases)
  else
    mirrors=(https://mirror.msys2.org/mingw/mingw64 https://repo.msys2.org/mingw/mingw64
             https://mirror.yandex.ru/mirrors/msys2/mingw/mingw64)
  fi
  for base in "${mirrors[@]}"; do
    if wget -nv --timeout=30 --tries=2 "$base/$name" -O "$name.part" &&
       echo "$hash  $name.part" | sha256sum --status -c -; then
      mv "$name.part" "$name"
      break
    fi
  done
done < "$manifest"
sha256sum -c "$manifest"

mkdir "$temp/ext"
while read -r _ name; do
  if [[ "$name" == *.pkg.tar.zst ]]; then tar -xf "$name" -C "$temp/ext" mingw64; fi
done < "$manifest"
prefix="$temp/ext/mingw64"
# MSYS2 x264 references ftime64, exported as _ftime64 by the MinGW runtime.
x86_64-w64-mingw32-objcopy --redefine-sym ftime64=_ftime64 "$prefix/lib/libx264.a"
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
export PKG_CONFIG_PATH=
sed -i "s|^prefix=.*|prefix=$prefix|" "$prefix"/lib/pkgconfig/*.pc
tar -xJf ffmpeg-9.1.tar.xz -C "$temp"
cd "$temp/ffmpeg-9.1"
./configure --target-os=mingw32 \
  --arch=x86_64 \
  --cross-prefix=x86_64-w64-mingw32- \
  --enable-cross-compile \
  --host-cc="$HOSTCC" \
  --enable-static \
  --disable-shared \
  --disable-everything \
  --disable-autodetect \
  --disable-debug \
  --disable-doc \
  --disable-ffplay \
  --disable-network \
  --disable-iconv \
  --enable-gpl \
  --enable-version3 \
  --enable-w32threads \
  --enable-zlib \
  --enable-libx264 \
  --enable-libvpx \
  --enable-libmp3lame \
  --enable-libopus \
  --enable-libvorbis \
  --enable-libdav1d \
  --enable-ffmpeg \
  --enable-ffprobe \
  --enable-protocol=file,pipe \
  --enable-indev=lavfi \
  --enable-muxer=mp3,wav,flac,ipod,adts,ogg,opus,mp4,matroska,mov,webm,avi,asf \
  --enable-demuxer=mp3,wav,flac,mov,aac,ogg,matroska,avi,asf \
  --enable-parser=aac,aac_latm,ac3,av1,dca,flac,h263,h264,hevc,mjpeg,mpeg4video,mpegaudio,mpegvideo,opus,vorbis,vp8,vp9,vc1 \
  --enable-encoder=aac,flac,pcm_s16le,pcm_s24le,pcm_s32le,libmp3lame,libopus,libvorbis,libx264,libvpx_vp9,mpeg4,wmv2,wmav2 \
  --enable-decoder=aac,aac_latm,ac3,eac3,dca,truehd,alac,flac,mp1float,mp2float,mp3float,opus,vorbis,wmav1,wmav2,wmapro,wmalossless,pcm_*,adpcm_ima_wav,adpcm_ms,h264,hevc,libdav1d,vp8,vp9,mpeg1video,mpeg2video,mpeg4,h263,h263p,mjpeg,png,bmp,prores,dvvideo,rawvideo,msmpeg4v1,msmpeg4v2,msmpeg4v3,wmv1,wmv2,wmv3,vc1,wrapped_avframe \
  --enable-filter=scale,pad,format,aformat,aresample,anull,null,transpose,hflip,vflip,rotate,crop,trim,atrim,fps,setsar,setpts,asetpts,volume,sine,testsrc,testsrc2,color \
  --enable-bsf=aac_adtstoasc,extract_extradata,h264_mp4toannexb,hevc_mp4toannexb,vp9_superframe,vp9_superframe_split \
  --pkg-config=pkg-config \
  --pkg-config-flags=--static \
  --extra-cflags="-I$prefix/include -ffunction-sections -fdata-sections" \
  --extra-ldflags="-L$prefix/lib -static -static-libgcc -Wl,--gc-sections" \
  --extra-libs="-lmpg123 -lpthread -lshlwapi -lbcrypt" \
  >"$cache/configure.log" 2>&1 || { tail -30 "$cache/configure.log"; exit 1; }

make -j6 ffmpeg.exe ffprobe.exe >"$cache/make.log" 2>&1 || { tail -30 "$cache/make.log"; exit 1; }
mkdir -p "$cache/result/bin"
for exe in ffmpeg.exe ffprobe.exe; do
  x86_64-w64-mingw32-strip "$exe"
  cp "$exe" "$cache/result/bin/"
done
cp COPYING.GPLv3 "$cache/result/LICENSE"
cp -r "$prefix/share/licenses" "$cache/result/"
cd "$cache/result"
sha256sum bin/ffmpeg.exe bin/ffprobe.exe > SHA256SUMS
(cd "$project" && sha256sum scripts/build-ffmpeg.sh scripts/ffmpeg.sha256) > recipe.sha256
