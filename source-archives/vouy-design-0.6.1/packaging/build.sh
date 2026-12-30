#!/usr/bin/env bash
# Builds vo.uy Design and its packages for the system it runs on.
# Usage: packaging/build.sh [tar] [run] [deb] [rpm] [appimage] [app] [dmg] [--install]
# Without a format it builds what suits the system.
# On Linux, cargo-zigbuild in PATH makes a program for the glibc in VOUY_DESIGN_GLIBC (2.31).
# Without it the program needs a glibc about as new as that of this system.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
case "$TARGET_DIR" in /*) ;; *) TARGET_DIR="$PWD/$TARGET_DIR" ;; esac
VERSION="$(grep -m1 '^version' "$ROOT/app/Cargo.toml" | cut -d'"' -f2)"
ID="uy.vo.design"
MAINTAINER="Woozlit <hello@vo.uy>"
HOST="$(uname -s)"
ARCH="$(uname -m)"
if [ "$ARCH" = "arm64" ]; then ARCH="aarch64"; fi

say() { printf '%s\n' "$*"; }
fail() { printf 'Error: %s\n' "$*" >&2; exit 1; }
has_dpkg() { command -v dpkg-deb >/dev/null && command -v dpkg-shlibdeps >/dev/null; }

INSTALL=no
FORMATS=()
for arg in "$@"; do
  case "$arg" in
    --install) INSTALL=yes ;;
    tar|run|deb|rpm|appimage|app|dmg) FORMATS+=("$arg") ;;
    *) fail "Unknown argument $arg" ;;
  esac
done
if [ ${#FORMATS[@]} -eq 0 ]; then
  case "$HOST" in
    Linux)
      FORMATS=(tar run)
      if has_dpkg; then FORMATS+=(deb); else say "No deb: dpkg-deb or dpkg-shlibdeps is missing"; fi
      if command -v rpmbuild >/dev/null; then FORMATS+=(rpm); else say "No rpm: rpmbuild is missing"; fi
      FORMATS+=(appimage)
      ;;
    Darwin) FORMATS=(app dmg) ;;
    *) fail "On Windows run packaging/windows/build.ps1" ;;
  esac
fi

command -v cargo >/dev/null || fail "Rust is missing. See https://rustup.rs"
command -v zig >/dev/null || fail "Zig 0.17.1 is missing. See https://ziglang.org/download"

STAGE="$(mktemp -d)"
trap 'rm -rf "${STAGE:?}"' EXIT
mkdir -p "$DIST"

say "Building vo.uy Design $VERSION for $HOST $ARCH"
TARGET_GLIBC=""
BUILD=(--release --locked -p vouy-design --target-dir "$TARGET_DIR")
if [ "$HOST" = Linux ] && command -v cargo-zigbuild >/dev/null; then
  TRIPLE="$ARCH-unknown-linux-gnu"
  TARGET_GLIBC="${VOUY_DESIGN_GLIBC:-2.31}"
  # The libraries of this system may ask for its newer glibc. They are not in the packages, so that does not matter.
  (cd "$ROOT" && cargo-zigbuild rustc "${BUILD[@]}" --target "$TRIPLE.$TARGET_GLIBC" -- -C link-arg=-Wl,--allow-shlib-undefined)
  BIN="$TARGET_DIR/$TRIPLE/release/vouy-design"
else
  if [ "$HOST" = Linux ]; then
    printf 'Warning: %s\n' "cargo-zigbuild is not in PATH. The program will only run on systems with a glibc as new as the one here." >&2
  fi
  (cd "$ROOT" && cargo build "${BUILD[@]}")
  BIN="$TARGET_DIR/release/vouy-design"
fi
APP="$DIST/vo.uy Design.app"
if [ "$HOST" = Darwin ]; then rm -rf "${APP:?}"; fi

licenses() {
  mkdir -p "$1"
  cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$1/"
  cp "$ROOT"/LICENSES/*.txt "$1/"
  cp "$ROOT"/app/assets/licenses/*.txt "$1/"
  cp "$ROOT/vendor/desigma/LICENSE-MIT" "$1/desigma-MIT.txt"
  cp "$ROOT/vendor/desigma/LICENSE-APACHE" "$1/desigma-Apache-2.0.txt"
  cp "$ROOT/vendor/gpui_renderer_wgpu/LICENSE-APACHE" "$1/gpui_renderer_wgpu-Apache-2.0.txt"
  cp "$ROOT/vendor/desigma/fonts/assets/inter/OFL.txt" "$1/inter-OFL.txt"
}

# What the Linux program asks of the system, read from the program itself.
requirements() {
  command -v objdump >/dev/null || fail "objdump is missing. It is in binutils"
  GLIBC="$({ objdump -T "$BIN" | grep -o 'GLIBC_[0-9.]*' | cut -d_ -f2; printf '%s\n' "$TARGET_GLIBC"; } | sort -V | tail -n1)"
  LIBS="$(objdump -p "$BIN" | awk '$1 == "NEEDED" { print $2 }' | grep -Ev '^(libc|libm|libdl|libpthread|librt|libutil|ld-linux.*)\.so' | sort)"
  NEEDS="$ARCH, glibc $GLIBC or newer, and a Vulkan or OpenGL driver"
  cat > "$STAGE/REQUIREMENTS" <<TEXT
vo.uy Design $VERSION for Linux $ARCH needs:

- glibc $GLIBC or newer. Systems with another C library, such as Alpine, can not run it.
- A Vulkan driver and its loader (libvulkan.so.1). Without them the app uses OpenGL through EGL. Mesa has both, also for computers without a graphics chip.
- An X11 or Wayland desktop. On Wayland also libwayland-client.so.0.
- For the open and save windows: xdg-desktop-portal with a backend for your desktop.
- These libraries, which most desktops have:
$(printf '%s\n' "$LIBS" | sed 's/^/    /')

The commands export, check and mcp need the libraries, but no desktop and no graphics driver.
TEXT
}

# The files of a Linux install below a prefix.
linux_tree() {
  local p="$1"
  install -Dm755 "$BIN" "$p/bin/vouy-design"
  install -Dm644 "$ROOT/packaging/linux/$ID.desktop" "$p/share/applications/$ID.desktop"
  install -Dm644 "$ROOT/packaging/linux/$ID.xml" "$p/share/mime/packages/$ID.xml"
  install -Dm644 "$ROOT/packaging/linux/$ID.metainfo.xml" "$p/share/metainfo/$ID.metainfo.xml"
  install -Dm644 "$ROOT/app/assets/icon/vouy-design-512.png" "$p/share/icons/hicolor/512x512/apps/vouy-design.png"
  install -Dm644 "$ROOT/app/assets/icon/vouy-design.svg" "$p/share/icons/hicolor/scalable/apps/vouy-design.svg"
  install -Dm644 "$ROOT/packaging/linux/vouy-design.1" "$p/share/man/man1/vouy-design.1"
  licenses "$p/share/doc/vouy-design"
  install -m644 "$STAGE/REQUIREMENTS" "$p/share/doc/vouy-design/REQUIREMENTS"
}

TAR_NAME="vouy-design-$VERSION-linux-$ARCH"

# The folder that the tar and the run file hold.
unpacked() {
  local d="$STAGE/$TAR_NAME"
  if [ -d "$d" ]; then return; fi
  linux_tree "$d"
  install -m755 "$ROOT/packaging/linux/install.sh" "$d/install.sh"
  install -m644 "$STAGE/REQUIREMENTS" "$d/REQUIREMENTS"
  tar -C "$STAGE" --owner=0 --group=0 --sort=name -cf - "$TAR_NAME" | gzip -9n > "$STAGE/files.tar.gz"
}

build_tar() {
  unpacked
  install -m644 "$STAGE/files.tar.gz" "$DIST/$TAR_NAME.tar.gz"
  say "$DIST/$TAR_NAME.tar.gz"
}

build_run() {
  unpacked
  local head="$ROOT/packaging/linux/run-header.sh" out="$DIST/$TAR_NAME.run"
  sed -e "s|@VERSION@|$VERSION|g" -e "s|@ARCH@|$ARCH|g" -e "s|@NAME@|$TAR_NAME|g" -e "s|@NEEDS@|$NEEDS|g" \
    -e "s|@SUM@|$(sha256sum "$STAGE/files.tar.gz" | cut -d' ' -f1)|" -e "s|@LINES@|$(($(wc -l < "$head") + 1))|" "$head" > "$STAGE/run"
  cat "$STAGE/files.tar.gz" >> "$STAGE/run"
  install -m755 "$STAGE/run" "$out"
  say "$out"
}

build_deb() {
  has_dpkg || fail "dpkg-deb or dpkg-shlibdeps is missing"
  local d="$STAGE/deb" doc="$STAGE/deb/usr/share/doc/vouy-design" arch depends
  arch="$(dpkg --print-architecture)"
  linux_tree "$d/usr"
  mkdir -p "$d/DEBIAN" "$STAGE/debian"
  rm "$doc/LICENSE"
  cp "$ROOT/packaging/linux/copyright" "$doc/copyright"
  gzip -9n "$d/usr/share/man/man1/vouy-design.1"
  printf 'vouy-design (%s) unstable; urgency=medium\n\n  * See CHANGELOG.md in the source.\n\n -- %s  %s\n' \
    "$VERSION" "$MAINTAINER" "$(git -C "$ROOT" log -1 --format=%aD 2>/dev/null || date -R)" | gzip -9n > "$doc/changelog.gz"
  printf 'Source: vouy-design\n\nPackage: vouy-design\nArchitecture: any\n' > "$STAGE/debian/control"
  depends="$(cd "$STAGE" && dpkg-shlibdeps -O "$d/usr/bin/vouy-design" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')"
  [ -n "$depends" ] || fail "dpkg-shlibdeps found no libraries"
  # The packages of this system would name its own glibc for libraries that are now a part of it.
  depends="$(sed -E "s/libc6 \(>= [^)]*\)/libc6 (>= $GLIBC)/" <<<"$depends")"
  # These are opened while the app runs, so the linker does not know about them.
  depends="$depends, libvulkan1, libwayland-client0"
  cat > "$d/DEBIAN/control" <<CONTROL
Package: vouy-design
Version: $VERSION
Architecture: $arch
Maintainer: $MAINTAINER
Installed-Size: $(du -sk "$d/usr" | cut -f1)
Depends: $depends
Recommends: xdg-desktop-portal, mesa-vulkan-drivers
Section: graphics
Priority: optional
Homepage: https://vo.uy
Description: Desktop visual design app
 Draw frames, shapes, paths and text on an open canvas, and export SVG,
 PNG, JPEG or PDF. Works alone or together with vo.uy.
CONTROL
  dpkg-deb --root-owner-group --build "$d" "$DIST/vouy-design_${VERSION}_$arch.deb" >/dev/null
  say "$DIST/vouy-design_${VERSION}_$arch.deb"
}

build_rpm() {
  command -v rpmbuild >/dev/null || fail "rpmbuild is missing"
  local top="$STAGE/rpm"
  linux_tree "$STAGE/rpmroot/usr"
  mkdir -p "$top"
  cat > "$top/vouy-design.spec" <<SPEC
Name: vouy-design
Version: $VERSION
Release: 1
Summary: Desktop visual design app
License: AGPL-3.0-or-later
URL: https://vo.uy
Vendor: Woozlit
Requires: libvulkan.so.1()(64bit), libwayland-client.so.0()(64bit)
Recommends: xdg-desktop-portal
# The program is stripped already, and its files are used as they are.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none

%description
Draw frames, shapes, paths and text on an open canvas, and export SVG,
PNG, JPEG or PDF. Works alone or together with vo.uy.

%install
cp -a "$STAGE/rpmroot/." "%{buildroot}/"

%files
/usr/bin/vouy-design
/usr/share/applications/$ID.desktop
/usr/share/mime/packages/$ID.xml
/usr/share/metainfo/$ID.metainfo.xml
/usr/share/icons/hicolor/512x512/apps/vouy-design.png
/usr/share/icons/hicolor/scalable/apps/vouy-design.svg
/usr/share/man/man1/vouy-design.1
/usr/share/doc/vouy-design
SPEC
  if ! rpmbuild -bb --quiet --target "$ARCH-linux" --define "_topdir $top" --define "_rpmdir $top/out" "$top/vouy-design.spec" > "$STAGE/rpm.log" 2>&1; then
    cat "$STAGE/rpm.log" >&2
    fail "rpmbuild failed"
  fi
  install -m644 "$top/out/$ARCH/vouy-design-$VERSION-1.$ARCH.rpm" "$DIST/"
  say "$DIST/vouy-design-$VERSION-1.$ARCH.rpm"
}

# Downloads a file once, and only accepts the one with the known checksum.
fetch() {
  local url="$1" sum="$2" out="$3"
  if [ ! -f "$out" ]; then
    say "Downloading $url"
    mkdir -p "$(dirname "$out")"
    curl -fsSL -o "$out.part" "$url"
    printf '%s  %s\n' "$sum" "$out.part" | sha256sum -c --quiet - || fail "$url is not the expected file"
    mv "$out.part" "$out"
  fi
}

build_appimage() {
  local d="$STAGE/AppDir" tool="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
  local from="https://github.com/AppImage" runtime="$TARGET_DIR/tools/runtime-$ARCH-20251108" tool_sum runtime_sum
  case "$ARCH" in
    x86_64)
      tool_sum=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
      runtime_sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
      ;;
    aarch64)
      tool_sum=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
      runtime_sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
      ;;
    *) fail "There is no AppImage for $ARCH" ;;
  esac
  if [ -z "$tool" ]; then
    tool="$TARGET_DIR/tools/appimagetool-$ARCH-1.9.1.AppImage"
    fetch "$from/appimagetool/releases/download/1.9.1/appimagetool-$ARCH.AppImage" "$tool_sum" "$tool"
    chmod +x "$tool"
  fi
  fetch "$from/type2-runtime/releases/download/20251108/runtime-$ARCH" "$runtime_sum" "$runtime"
  linux_tree "$d/usr"
  install -m644 "$ROOT/packaging/linux/appimage-runtime.txt" "$d/usr/share/doc/vouy-design/"
  cp "$ROOT/packaging/linux/$ID.desktop" "$d/"
  cp "$ROOT/app/assets/icon/vouy-design-512.png" "$d/vouy-design.png"
  ln -s vouy-design.png "$d/.DirIcon"
  ln -s usr/bin/vouy-design "$d/AppRun"
  if ! env ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" "$d" "$DIST/vouy-design-$ARCH.AppImage" >"$STAGE/appimage.log" 2>&1; then
    cat "$STAGE/appimage.log" >&2
    fail "appimagetool failed"
  fi
  say "$DIST/vouy-design-$ARCH.AppImage"
}

# Runs once, also when a disk image or an install needs the app too.
build_app() {
  if [ -d "$APP" ]; then return; fi
  local app="$STAGE/vo.uy Design.app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  install -m755 "$BIN" "$app/Contents/MacOS/vouy-design"
  cp "$ROOT/app/assets/icon/vouy-design.icns" "$app/Contents/Resources/"
  sed "s/@VERSION@/$VERSION/g" "$ROOT/packaging/macos/Info.plist" > "$app/Contents/Info.plist"
  licenses "$app/Contents/Resources/licenses"
  codesign --force --deep --sign "${CODESIGN_IDENTITY:--}" "$app"
  ditto "$app" "$APP"
  say "$APP"
}

build_dmg() {
  build_app
  mkdir -p "$STAGE/dmg"
  ditto "$APP" "$STAGE/dmg/vo.uy Design.app"
  ln -s /Applications "$STAGE/dmg/Applications"
  hdiutil create -volname "vo.uy Design" -srcfolder "$STAGE/dmg" -ov -format UDZO "$DIST/vouy-design-$VERSION-$ARCH.dmg" >/dev/null
  say "$DIST/vouy-design-$VERSION-$ARCH.dmg"
}

if [ "$HOST" = Linux ]; then
  requirements
  say "The program needs glibc $GLIBC or newer"
fi

if [ "$INSTALL" = yes ]; then
  if [ "$HOST" = Darwin ]; then
    build_app
    mkdir -p "$HOME/Applications"
    rm -rf "${HOME:?}/Applications/vo.uy Design.app"
    ditto "$APP" "$HOME/Applications/vo.uy Design.app"
    say "Installed to $HOME/Applications"
  else
    unpacked
    "$STAGE/$TAR_NAME/install.sh"
  fi
fi

for format in "${FORMATS[@]}"; do
  case "$HOST:$format" in
    Linux:tar|Linux:run|Linux:deb|Linux:rpm|Linux:appimage|Darwin:app|Darwin:dmg) "build_$format" ;;
    *) fail "$format can not be built on $HOST" ;;
  esac
done
