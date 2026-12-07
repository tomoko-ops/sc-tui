# Maintainer: tomoko-ops
pkgname=sc-tui
pkgver=0.1.0
pkgrel=1
pkgdesc="Lightweight SoundCloud TUI player in Rust with 3D rotating HD album art and live spectrum visualizer"
arch=('x86_64')
url="https://github.com/tomoko-ops/sc-tui"
license=('MIT')
depends=('mpv' 'yt-dlp')
makedepends=('cargo')
optdepends=(
  'alacritty: terminal emulator used by sc-tui.desktop'
  'pipewire-pulse: real-time audio spectrum visualizer via parec'
  'niri: global volume hotkeys and window focus via Noctalia/MPRIS2'
  'playerctl: optional per-player global volume target'
)
options=('!lto')

build() {
  cd "$startdir"
  export CARGO_TARGET_DIR="$srcdir/target"
  cargo build --release
}

package() {
  install -Dm755 "$srcdir/target/release/$pkgname" "$pkgdir/usr/bin/$pkgname"
  install -Dm644 "$startdir/sc-tui.desktop" "$pkgdir/usr/share/applications/sc-tui.desktop"
}
