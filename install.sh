#!/bin/sh
# Per-user installer. No root privileges or automatic package changes.
set -eu
cd "$(dirname "$0")"
name=wallpaper-fan-rs
bin=$HOME/.local/bin
apps=${XDG_DATA_HOME:-"$HOME/.local/share"}/applications
case "$bin" in
    *[!A-Za-z0-9_./-]*) echo "Unsupported home path for desktop launcher. Use cargo install --path . --locked" >&2; exit 1 ;;
esac
case "${1:-}" in
    "")
        command -v cargo >/dev/null || { echo "Install Rust and Cargo first." >&2; exit 1; }
        CARGO_TARGET_DIR="$PWD/target" cargo build --release --locked
        src=target/release/$name ;;
    --prebuilt) src=bin/$name ;;
    *) echo "Usage: ./install.sh [--prebuilt]" >&2; exit 2 ;;
esac
[ -x "$src" ] || { echo "Missing binary. Run ./install.sh from the source archive." >&2; exit 1; }
"$src" --version || { echo "Check runtime libraries or build from source." >&2; exit 1; }
mkdir -p "$bin" "$apps"
tmp=$(mktemp "$bin/.$name.XXXXXX")
trap 'rm -f "$tmp" "${entry:-}"' EXIT
entry=$(mktemp "$apps/.$name.XXXXXX")
install -m755 "$src" "$tmp"
sed "s|^Exec=.*|Exec=$bin/$name toggle|" "packaging/$name.desktop" > "$entry"
chmod 644 "$entry"
mv -fT "$tmp" "$bin/$name"
mv -fT "$entry" "$apps/$name.desktop"
printf 'Installed. Try: %s/%s preview\n' "$bin" "$name"
