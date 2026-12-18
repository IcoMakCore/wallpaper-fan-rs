# Wallpaper Fan

Fast, standalone animated wallpaper picker for Linux (**Wayland** and **X11**). Works independently of your window manager or desktop environment.

[![Latest Release](https://img.shields.io/github/v/release/IcoMakCore/wallpaper-fan-rs?include_prereleases&label=download)](https://github.com/IcoMakCore/wallpaper-fan-rs/releases)

![Demo of Wallpaper Fan switching between Carousel, Deck and Fan layouts](docs/demo.gif)

| Carousel | Swatch Deck | Fan |
|:---:|:---:|:---:|
| [![Carousel](docs/carousel.jpg)](docs/carousel.jpg) | [![Deck](docs/deck.jpg)](docs/deck.jpg) | [![Fan](docs/fan.jpg)](docs/fan.jpg) |

---

## Beta 4

[Download the Linux x86-64 executable](https://github.com/IcoMakCore/wallpaper-fan-rs/releases/download/v0.1.0-beta.4/wallpaper-fan-rs) or [view release notes and checksums](https://github.com/IcoMakCore/wallpaper-fan-rs/releases/tag/v0.1.0-beta.4).

The picker now stops redrawing when idle. On Wayland, driver initialization overlaps library scanning and appearance queries. Local colours and thumbnails share an uncropped, reduced-resolution decode. Local palettes are rebuilt once in a separate cache and can differ slightly from earlier versions. Noctalia still derives its colours from the original file.

JPEG decoding uses scaled DCT where supported. Large non-interlaced PNG files are reduced row by row. The decoder pool uses a 96 MiB scheduling budget based on estimated costs. This is not a process RAM cap. A single large job can run alone, and progressive JPEG, WebP or interlaced PNG images may need more memory. Images above 128 megapixels and JPEG files over 128 MiB are rejected. The picker may flag truncated files that previous versions accepted.

## Install (Prebuilt Binary)

1. Download **`wallpaper-fan-rs`** from the [Releases](https://github.com/IcoMakCore/wallpaper-fan-rs/releases) page.
2. Make it executable and install it to `~/.local/bin`:
   ```sh
   chmod +x wallpaper-fan-rs
   install -Dm755 wallpaper-fan-rs ~/.local/bin/wallpaper-fan-rs
   ```
3. Make sure `~/.local/bin` is in your `PATH`, then launch it:
   ```sh
   wallpaper-fan-rs toggle
   ```
4. Click the **gear icon** (top right) to choose your wallpaper folder. Press **Enter** or click the centre card to apply a wallpaper.

> Want an application menu entry? Download the `.tar.gz` archive from Releases, extract it, and run `./install.sh --prebuilt`.

---

## Build from Source

1. Install the build dependencies:
   - **Arch / CachyOS**:
     ```sh
     sudo pacman -S --needed base-devel cmake nasm git pkgconf wayland libglvnd libxkbcommon cairo fontconfig
     ```
   - **Ubuntu / Debian**:
     ```sh
     sudo apt install build-essential git cmake nasm pkg-config libwayland-dev libegl-dev libxkbcommon-dev libcairo2-dev libfontconfig1-dev
     ```
   - **Fedora**:
     ```sh
     sudo dnf install gcc cmake nasm git pkgconf-pkg-config wayland-devel libglvnd-devel libxkbcommon-devel cairo-devel fontconfig-devel
     ```
2. Install Rust and Cargo from [rustup.rs](https://rustup.rs) if not already installed.
3. Clone, build and install:
   ```sh
   git clone https://github.com/IcoMakCore/wallpaper-fan-rs.git
   cd wallpaper-fan-rs
   ./install.sh
   ```
4. Run:
   ```sh
   wallpaper-fan-rs toggle
   ```

---

## Compatibility

- **Display servers**: Wayland (`wlr-layer-shell` overlay with automatic `xdg-shell` fullscreen fallback for GNOME/Mutter) and X11.
- **Wallpaper backends (auto-detected)**: `awww`, `swww`, `hyprpaper`, `swaybg`, `wbg`, Sway, KDE Plasma, GNOME, XFCE, Cinnamon, MATE, `feh`, `xwallpaper`, `nitrogen`, `hsetroot`, Noctalia — or any custom command with `{}` in Settings.
- **Image formats**: JPG, JPEG, PNG, WebP (bundled libjpeg-turbo, streaming PNG downsampling and Rust image decoders).

---

## Controls

| Input | Action |
|---|---|
| Arrows / Scroll / Drag | Browse wallpapers |
| `Enter` / Click centre | Apply selected wallpaper |
| `D` | Switch layout (Carousel / Deck / Fan) |
| `Space` | Peek wallpaper without cards |
| `F` / `Tab` | Toggle favourite / switch view |
| `S` / `R` | Change sort / random wallpaper |
| `F5` | Rescan folder |
| `Esc` | Close settings or exit |

---

## Shortcut & CLI

Bind this command to any shortcut in your window manager or desktop environment:

```sh
wallpaper-fan-rs toggle
```

Other commands: `preview` (dry run without changing wallpaper), `close`, `current`, `prepare` (prebuild cache).

---

## Uninstall

```sh
rm -f ~/.local/bin/wallpaper-fan-rs ~/.local/share/applications/wallpaper-fan-rs.desktop
```

Settings (`~/.config/wallpaper-fan-rs`) and cache (`~/.cache/wallpaper-fan-rs`) can be deleted manually if no longer needed.

---

## License

[GPL-3.0-only](LICENSE). Layouts adapted from [dhrruvsharma/shell](https://github.com/dhrruvsharma/shell) and [qs-wallpaperpicker](https://github.com/dhrruvsharma/qs-wallpaperpicker); Wayland glue adapted from Smithay Client Toolkit ([NOTICE](NOTICE), [LICENSE-SCTK](LICENSE-SCTK)).
