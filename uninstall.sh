#!/bin/sh
set -eu
name=wallpaper-fan-rs
[ "$#" -eq 0 ] || { echo "Usage: ./uninstall.sh" >&2; exit 2; }
rm -f -- "$HOME/.local/bin/$name" "${XDG_DATA_HOME:-"$HOME/.local/share"}/applications/$name.desktop"
echo "Removed the per-user executable and launcher. Settings, favourites, cache and wallpapers are unchanged."
