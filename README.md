# Wallpaper Fan Rust

Browse a folder of still images in a **carousel, swatch deck or fan** and apply a wallpaper without leaving your Wayland session. Built in Rust for Linux, with optional Noctalia colour matching.

[**Download Beta 2 for Linux x86-64 (1.8 MB)**](https://github.com/IcoMakCore/wallpaper-fan-rs/releases/download/v0.1.0-beta.2/wallpaper-fan-rs) · [Release notes](https://github.com/IcoMakCore/wallpaper-fan-rs/releases/tag/v0.1.0-beta.2) · [Installation](#install) · [Controls](#controls) · [How it works](#how-it-works) · [Troubleshooting](#troubleshooting)

![Recording of the picker browsing landscape wallpapers and switching between all three layouts](docs/demo.gif)

| Carousel | Deck of swatches | Fan from a hub |
|:---:|:---:|:---:|
| [![Carousel with a sunset selected](docs/carousel.jpg)](docs/carousel.jpg) | [![Deck displaying colour samples](docs/deck.jpg)](docs/deck.jpg) | [![Fan with the pivot on the right](docs/fan.jpg)](docs/fan.jpg) |

Click a screenshot for full resolution. These captures use original demo landscapes and local colours. The installer does not add wallpapers to your collection.

## Compatibility

**Beta 2** targets Linux on Wayland with **wlr-layer-shell**, EGL and OpenGL ES 3. Tested interactively on Niri with Noctalia 5 on CachyOS x86-64. Sway and labwc passed headless rendering and interaction tests. Actual wallpaper changes on those two compositors still need testing. There is no X11, GNOME Shell, Windows or macOS backend.

Runtime libraries include Wayland client and Wayland EGL, libxkbcommon, Cairo, Fontconfig, GLib and GdkPixbuf with JPEG support. Install the codecs for your files. Some GdkPixbuf builds use glycin and need bubblewrap. Optional tools include libvips for thumbnails and wl-clipboard for the settings fields.

## Install

### Quick start for Linux x86-64

[Download the executable](https://github.com/IcoMakCore/wallpaper-fan-rs/releases/download/v0.1.0-beta.2/wallpaper-fan-rs) and open a terminal in the download folder. No extraction or Rust toolchain is needed.

```sh
chmod +x wallpaper-fan-rs
./wallpaper-fan-rs preview
```

Press Esc to exit the preview. Run `./wallpaper-fan-rs toggle` to apply wallpapers. To keep it on your PATH, use `install -Dm755 wallpaper-fan-rs "$HOME/.local/bin/wallpaper-fan-rs"`. This also upgrades an existing per-user install. To remove the standalone download, delete the file.

The binary is dynamically linked and built on CachyOS. If the loader reports incompatible library versions, use the source build below. The [release page](https://github.com/IcoMakCore/wallpaper-fan-rs/releases/tag/v0.1.0-beta.2) includes checksums, third-party notices and an optional archive with a desktop launcher. To verify a download, save SHA256SUMS beside it and run `sha256sum --ignore-missing -c SHA256SUMS`. Check that your file reports OK.

### Optional application menu launcher

```sh
tar -xzf wallpaper-fan-rs-0.1.0-beta.2-linux-x86_64.tar.gz
cd wallpaper-fan-rs-0.1.0-beta.2-linux-x86_64
./install.sh --prebuilt
```

### Build from source

Install recent stable Rust with Cargo, a C toolchain, pkg-config and the development files for the runtime libraries. On Arch-based systems with a Rust toolchain already installed, the usual packages are

```sh
sudo pacman -S --needed base-devel git pkgconf wayland libglvnd libxkbcommon cairo fontconfig glib2 gdk-pixbuf2
```

```sh
git clone --branch v0.1.0-beta.2 --depth 1 https://github.com/IcoMakCore/wallpaper-fan-rs.git
cd wallpaper-fan-rs
./install.sh
~/.local/bin/wallpaper-fan-rs preview
```

Both installers replace the per-user executable in `~/.local/bin` and the matching launcher in `$XDG_DATA_HOME/applications` (default `~/.local/share/applications`). They leave compositor settings, packages and keyboard shortcuts alone. Keep the extracted folder for uninstallation.

## First run

1. Use **preview** to explore. Selection is simulated and preference changes are temporary. Thumbnail and palette caches can still be written.
2. Close with Esc. Launch **Wallpaper Fan Rust** from your application menu or run `~/.local/bin/wallpaper-fan-rs toggle` to save changes.
3. Open the gear and select a folder containing JPG, JPEG, PNG or WebP files. Only the selected directory is scanned. Video and animated playback are unsupported.
4. **With Noctalia**, leave the default command `noctalia msg wallpaper-set {}`. For a single zoom and fade, turn off the wallpaper transition in Noctalia if desired.
5. **Without Noctalia**, set **Wallpaper command** to a working program on your system, for example `/home/alex/bin/set-wallpaper {}`. Replace the example with your own executable. It must accept the path, apply the image and exit successfully. Start any required wallpaper service separately.

The command takes exactly one standalone `{}` argument. Quoting is supported. The picker passes the file as a single argument without shell expansion, pipes or redirection. Only use commands you trust.

### Optional Niri key binding

If `~/.local/bin` is on your session PATH, add this line **inside** the existing `binds` block in your Niri configuration. Choose a free shortcut.

```kdl
Mod+Shift+W { spawn "wallpaper-fan-rs" "toggle"; }
```

## Controls

| Key or gesture | Action |
|---|---|
| Arrows, wheel, drag | Browse wallpapers |
| Home, End, Page Up, Page Down | Jump through the collection |
| Enter or click the centre card | Apply the selected image |
| Space | Preview without cards |
| D | Cycle through the three layouts |
| F / Tab | Toggle favourite / switch collection |
| S / R | Change sorting / pick a random image |
| F5 | Rescan the folder and retry |
| Esc | Leave settings or close the picker |

Drag the fan hub along an edge to move it. Use the colour strip to jump to a different image. Settings include separate animation and fade speeds from 0.5× to 2×. **Grow in** zooms into the selected wallpaper and fades once the command succeeds. **Transition** leaves the effect to your command. **Stay open** keeps the picker visible after selection.

## Display scaling

Beta 2 uses the Wayland fractional scale and viewporter protocols when available, with integer buffer scaling as a fallback. The picker draws at the output pixel resolution, converts pointer events back into that coordinate system and resizes its EGL surface when the display changes. Smaller screens use larger controls than in Beta 1. A low-resolution source image can still look soft when enlarged.

## How it works

The picker draws a Wayland overlay using OpenGL ES and Cairo. Background workers prioritise the selected image and nearby cards. Thumbnails are cropped to 768 × 432. The selected image gets a larger preview. A damaged image is blocked when detected, and broken thumbnails are rebuilt.

With a running Noctalia session, the picker queries the colour scheme and asks `noctalia theme` for preview colours. Without Noctalia it samples the dominant colour locally and builds a dark palette for the picker only. The two palette caches are separate. Applying a system-wide theme depends on your configured command.

A second toggle talks to the open window over a session socket. Closing the picker ends the process. There is no resident picker daemon. Your wallpaper service runs independently.

| Command or path | Purpose |
|---|---|
| `wallpaper-fan-rs prepare` | Check and populate the cache without opening the overlay |
| `wallpaper-fan-rs close` | Close the regular picker |
| `wallpaper-fan-rs current` | Print the active wallpaper if Noctalia reports one |
| `FAN_DIR="$HOME/Pictures" wallpaper-fan-rs preview` | Try a different directory |
| `~/.config/wallpaper-fan-rs/` | Settings and absolute favourite paths |
| `~/.cache/wallpaper-fan-rs/` | Derived images and palettes, override with `FAN_CACHE_DIR` |

## Troubleshooting

- **No images** — check the folder in Settings, file permissions and installed decoders. Press F5 after replacing damaged files.
- **Selection fails** — run your wallpaper program manually with a real filename. Check that the service is running and the executable is on the session PATH. Press F5 after starting Noctalia.
- **Missing layer-shell** — use a supported Wayland compositor. A different wallpaper command cannot add the missing overlay protocol.
- **Stale cache** — close the picker, then delete only the cache directory listed above. It will be regenerated on demand.
- **Reporting a bug** — [open an issue](https://github.com/IcoMakCore/wallpaper-fan-rs/issues) with your distro, compositor, GPU, version, selected layout and steps to reproduce. Remove personal paths and private wallpaper names from logs.

## Uninstall

For a standalone executable, close it and delete the downloaded or installed file. For a scripted installation, close the picker and run `./uninstall.sh` from the extracted archive or source tree. It removes the per-user executable and launcher. Settings, favourites, caches and original images are preserved. Remove any key binding you added yourself.

## Development and credits

Run `cargo test --release --locked` and `cargo clippy --locked --all-targets -- -D warnings`. After a release build, run `python benchmarks/standalone.py` with ImageMagick installed. For a private compositor test, use `python benchmarks/headless.py sway --standalone` or replace `sway` with `labwc`.

Licensed under [GPL-3.0-only](LICENSE). Layouts and animation equations are adapted from [dhrruvsharma/shell](https://github.com/dhrruvsharma/shell) and [qs-wallpaperpicker](https://github.com/dhrruvsharma/qs-wallpaperpicker). Wayland glue is adapted from Smithay Client Toolkit. See [NOTICE](NOTICE) and [LICENSE-SCTK](LICENSE-SCTK).
