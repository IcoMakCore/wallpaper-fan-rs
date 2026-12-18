use crate::{
    app::App,
    gpu::rgb,
    layout::Design,
    library::{Item, Pixels},
};
use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface};
use std::f64::consts::FRAC_PI_2 as Q;
#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcConfigAppFontAddFile(config: *mut libc::c_void, file: *const u8) -> i32;
}
static ICONS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
pub fn fonts() {
    ICONS.get_or_init(|| unsafe {
        FcConfigAppFontAddFile(
            std::ptr::null_mut(),
            c"/usr/share/noctalia/assets/fonts/noctalia-tabler.ttf"
                .as_ptr()
                .cast(),
        ) != 0
    });
}
fn paint(w: i32, h: i32, f: impl FnOnce(&Context)) -> Pixels {
    let mut s = ImageSurface::create(Format::ARgb32, w, h).unwrap();
    {
        let c = Context::new(&s).unwrap();
        f(&c);
    }
    let data = s.data().unwrap().to_vec();
    Pixels { w, h, data }
}
fn color(c: &Context, n: u32, a: f64) {
    let [r, g, b] = rgb(n);
    c.set_source_rgba(r as _, g as _, b as _, a)
}
fn boxy(c: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    c.new_sub_path();
    for (i, (a, b)) in [
        (x + w - r, y + r),
        (x + w - r, y + h - r),
        (x + r, y + h - r),
        (x + r, y + r),
    ]
    .iter()
    .enumerate()
    {
        c.arc(*a, *b, r, (i as f64 - 1.) * Q, i as f64 * Q)
    }
    c.close_path();
    c.fill().unwrap()
}
fn text(c: &Context, x: f64, y: f64, size: f64, s: &str, bold: bool) {
    let s = if ICONS.get().copied().unwrap_or(false) {
        s
    } else {
        match s {
            "\u{eabe}" => "☆",
            "\u{f67c}" => "★",
            "\u{ea5e}" => "!",
            "\u{eb55}" => "×",
            "\u{eb20}" => "⚙",
            "\u{eaad}" | "\u{eb0a}" => "▤",
            "\u{ea9a}" => "◉",
            "\u{ef18}" => "A",
            "\u{eb01}" => "●",
            "\u{ea70}" => "◷",
            "\u{ea61}" => "›",
            "\u{f659}" => "▥",
            "\u{ea5d}" => "◔",
            "\u{ec13}" | "\u{f510}" => "▧",
            "\u{ef56}" | "\u{f91c}" => "↑",
            "\u{eb15}" => "↺",
            "\u{ea24}" => "↗",
            "\u{f38e}" => "◎",
            "\u{ed60}" => "◆",
            _ => s,
        }
    };
    c.select_font_face(
        if s.starts_with(|ch: char| ch as u32 >= 0xe000 && ch as u32 <= 0xffff) {
            "noctalia-tabler-icons"
        } else {
            "sans-serif"
        },
        FontSlant::Normal,
        if bold {
            FontWeight::Bold
        } else {
            FontWeight::Normal
        },
    );
    c.set_font_size(size);
    c.move_to(x, y);
    let _ = c.show_text(s);
}
fn fit(c: &Context, name: &str, size: f64, width: f64) -> String {
    c.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Bold);
    c.set_font_size(size);
    let mut title = name.to_owned();
    if c.text_extents(name).unwrap().x_advance() > width {
        let max = width - c.text_extents("…").unwrap().x_advance();
        while !title.is_empty() && c.text_extents(&title).unwrap().x_advance() > max {
            title.pop();
        }
        title.push('…');
    }
    title
}
pub fn broken(i: &Item, deck: bool) -> Pixels {
    let (w, h) = if deck { (424, 600) } else { (624, 351) };
    paint(w, h, |c| {
        let (x, y) = (w as f64 / 2., h as f64 / 2.);
        color(c, i.error_color, 1.);
        c.arc(x, y - 38., 29., 0., 4. * Q);
        c.set_line_width(4.);
        c.stroke().unwrap();
        text(c, x - 6., y - 25., 36., "!", true);
        for (label, offset, size) in [
            ("Preview unavailable", 24., 22.),
            (i.name.as_str(), 58., 17.),
        ] {
            let s = fit(c, label, size, w as f64 - 38.);
            let len = c.text_extents(&s).unwrap().x_advance();
            color(c, i.ink, 1.);
            text(c, x - len / 2., y + offset, size, &s, true);
        }
    })
}
pub fn label(i: &Item, fav: bool, active: bool, deck: bool) -> Pixels {
    paint(
        if deck { 424 } else { 624 },
        if deck { 600 } else { 351 },
        |c| {
            if deck {
                c.scale(2., 2.);
                color(c, i.bg, 1.);
                boxy(c, 0., 0., 212., 316., 0.);
                c.set_operator(cairo::Operator::Clear);
                boxy(c, 9., 9., 194., 121., 10.);
                c.set_operator(cairo::Operator::Over);
                c.save().unwrap();
                c.new_sub_path();
                c.arc(16., 145., 7., 2. * Q, 3. * Q);
                c.arc(196., 145., 7., 3. * Q, 4. * Q);
                c.arc(196., 241., 7., 0., Q);
                c.arc(16., 241., 7., Q, 2. * Q);
                c.close_path();
                c.clip();
                for (j, &col) in i.swatches.iter().enumerate() {
                    let y = 138. + 22. * j as f64;
                    color(c, col, 1.);
                    boxy(c, 9., y, 194., 22., 0.);
                    color(c, i.swatch_ink[j], 1.);
                    text(
                        c,
                        17.,
                        y + 14.,
                        8.5,
                        ["PRIMARY", "SECONDARY", "TERTIARY", "CONTAINER", "SURFACE"][j],
                        true,
                    );
                    text(c, 148., y + 14., 9.5, &format!("#{col:06X}"), false);
                }
                c.restore().unwrap();
            }
            let name = std::path::Path::new(&i.name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let title = fit(
                c,
                &name,
                if deck { 13. } else { 20.4 },
                if deck { 188. } else { 580. },
            );
            color(c, if deck { i.ink } else { 0xffffff }, 1.);
            text(
                c,
                if deck { 12. } else { 22. },
                if deck { 270. } else { 306. },
                if deck { 13. } else { 20.4 },
                &title,
                true,
            );
            color(c, if deck { i.ink } else { 0xffffff }, 0.76);
            text(
                c,
                if deck { 12. } else { 22. },
                if deck { 286. } else { 330. },
                if deck { 10. } else { 13.2 },
                &i.meta,
                false,
            );
            if fav {
                text(
                    c,
                    if deck { 155. } else { 552. },
                    39.,
                    20.,
                    "\u{eabe}",
                    false,
                )
            }
            if active && deck {
                color(c, i.accent, 1.);
                boxy(c, 16., 104., 68., 19., 9.5);
                color(c, i.on_accent, 1.);
                text(c, 22., 117., 12., "\u{ea5e}", false);
                text(c, 37., 117., 10., "current", true);
            } else if active {
                color(c, i.accent, 1.);
                boxy(c, 585., 16., 18., 18., 9.);
                color(c, i.on_accent, 1.);
                text(c, 587., 32., 15., "\u{ea5e}", false)
            }
        },
    )
}
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Retry,
    Mode(usize),
    Sort(usize),
    Settings,

    Design,
    Set,
    Peek,
    Close,

    Favorite,
}
pub struct Button(pub f64, pub f64, pub f64, pub f64, pub Action);
impl Button {
    pub fn hit(&self, x: f64, y: f64) -> bool {
        x >= self.0 && x <= self.0 + self.2 && y >= self.1 && y <= self.1 + self.3
    }
}
pub fn header(a: &App) -> (Pixels, Vec<Button>) {
    let mut buttons = vec![];
    let u = a.u() as f64;
    let width = a.w as f64 / u;
    let pad = a.pad() as f64 / u;
    let p = paint(a.w as i32, (160. * u).ceil() as i32, |c| {
        c.scale(u, u);
        let (bg, fg, accent) = a
            .item()
            .map(|i| (i.bg, i.ink, i.accent))
            .unwrap_or((0x202530, 0xffffff, 0xb6dafc));
        let right = width - pad;
        color(c, bg, 0.80);
        boxy(c, pad, 10., width - 2. * pad, 46., 7.);
        color(c, accent, 1.);
        text(c, pad + 15., 41., 21., "\u{ef56}", false);
        color(c, fg, 1.);
        text(c, pad + 46., 31., 15., "Wallpapers", true);
        text(
            c,
            pad + 46.,
            46.,
            12.,
            &format!(
                "{} of {}  ·  by {}",
                (a.index + 1).min(a.list.len()),
                a.list.len(),
                ["name", "colour", "newest"][a.sort]
            ),
            false,
        );
        color(c, fg, 0.2);
        boxy(c, right - 156., 23., 1., 20., 0.);
        let remaining = a.items.iter().filter(|i| i.state.pending()).count();
        if remaining > 0 && width > 1230. {
            let done = a.items.len() - remaining;
            let x = right - 534.;
            let arc = |len: f64| {
                c.set_line_width(1.7);
                c.arc(x, 33., 6., -Q, 4. * Q * len - Q);
                c.stroke().unwrap();
            };
            color(c, fg, 0.18);
            arc(1.);
            color(c, accent, 1.);
            arc(done as f64 / a.items.len() as f64);
            color(c, fg, 0.82);
            text(
                c,
                x + 15.,
                37.,
                12.,
                &format!("{done} / {}", a.items.len()),
                false,
            );
        }
        let mut button =
            |x: f64, y: f64, w: f64, icon: &str, label: &str, on: bool, act: Action| {
                buttons.push(Button(x, y, w, 34., act));
                color(c, if on { accent } else { fg }, if on { 1. } else { 0.87 });
                if !icon.is_empty() {
                    text(c, x + 8., y + 23., 17., icon, false)
                }
                if !label.is_empty() {
                    text(
                        c,
                        x + if icon.is_empty() { 10. } else { 30. },
                        y + 22.,
                        13.,
                        label,
                        false,
                    )
                }
                if on {
                    boxy(c, x + 9., y + 32., w - 18., 2., 1.)
                }
            };
        let count = a
            .items
            .iter()
            .filter(|i| a.favorites.contains(&i.path))
            .count();
        let fav = format!("Favourites  {count}");
        let mut x = (width / 2. - 103.).min(right - 774.).max(pad + 184.);
        for (j, (icon, label, size)) in
            [("\u{eb0a}", "Local", 79.), ("\u{eabe}", fav.as_str(), 128.)]
                .into_iter()
                .enumerate()
        {
            button(x, 16., size, icon, label, a.mode == j, Action::Mode(j));
            x += size;
        }
        let end = right - 146.;
        {
            let mut x = end - 280.;
            for (j, (icon, s, len)) in [
                ("\u{ef18}", "Name", 84.),
                ("\u{eb01}", "Colour", 88.),
                ("\u{ea70}", "Newest", 98.),
            ]
            .into_iter()
            .enumerate()
            {
                button(x, 16., len, icon, s, a.sort == j, Action::Sort(j));
                x += len
            }
        }
        for (j, (icon, act)) in [
            ("\u{eb20}", Action::Settings),
            (
                match a.design {
                    Design::Carousel => "\u{f659}",
                    Design::Deck => "\u{ec13}",
                    Design::Fan => "\u{ea5d}",
                },
                Action::Design,
            ),
            ("\u{ea9a}", Action::Peek),
            ("\u{eb55}", Action::Close),
        ]
        .into_iter()
        .enumerate()
        {
            button(
                end + 34. * j as f64,
                16.,
                34.,
                icon,
                "",
                j == 0 && a.settings,
                act,
            )
        }
        let seg = (width - 2. * pad) / a.list.len().max(1) as f64;
        for (j, &id) in a.list.iter().enumerate() {
            let item = &a.items[id];
            let x = pad + seg * j as f64;
            color(
                c,
                if item.state.invalid() {
                    item.error_color
                } else {
                    item.color
                },
                1.,
            );
            boxy(c, x, 83., seg + 0.6, 8., 0.);
            if a.favorites.contains(&item.path) {
                color(c, item.error_color, 1.);
                boxy(c, x + seg / 2. - 1., 76., 2., 4., 1.)
            }
            if a.active == Some(id) {
                color(c, fg, 1.);
                boxy(c, x + seg / 2. - 2., 96., 4., 4., 2.)
            }
        }
        let hint = if let Some(i) = a.item()
            && let crate::palette::State::Invalid(why) = i.state
        {
            format!(
                "{why} · {} · {}",
                i.name.chars().take(55).collect::<String>(),
                "F5 retry  ·  Arrows skip"
            )
        } else if !a.message.is_empty() {
            a.message.clone()
        } else if a
            .item()
            .is_some_and(|i| i.state == crate::palette::State::Unavailable)
        {
            "Check noctalia theme support · F5 retry".to_string()
        } else if a.item().is_some_and(|i| i.state.pending()) {
            "Checking wallpaper and matching colors…".into()
        } else if let Some(warning) = a.colors.profile.warning {
            warning.to_owned()
        } else if a.list.is_empty() {
            "No wallpapers here   ·   Tab switch view   ·   Esc close".to_string()
        } else {
            "Arrows or wheel browse  ·  Enter set  ·  F favourite  ·  S sort  ·  R random  ·  Space peek  ·  D layout  ·  Tab favourites  ·  Esc close".to_string()
        };
        let hint = hint.chars().take(155).collect::<String>();
        c.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Normal);
        c.set_font_size(12.);
        let len = c.text_extents(&hint).unwrap().width();
        let invalid = a
            .item()
            .is_some_and(|i| i.state.invalid() || i.state == crate::palette::State::Unavailable);
        color(c, bg, if invalid { 0.98 } else { 0.60 });
        boxy(c, (width - len) / 2. - 14., 114., len + 28., 28., 7.);
        if let Some(i) = a.item().filter(|i| i.state.invalid()) {
            color(c, i.error_color, 1.);
        } else {
            color(c, fg, 0.78);
        }
        text(c, (width - len) / 2., 132., 12., &hint, false);
    });
    (p, buttons)
}
pub fn action_pos(a: &App) -> (f32, f32) {
    let u = a.u();
    match a.design {
        Design::Carousel => (
            a.w / 2. - 110. * u,
            0.47 * a.h + 520. * u * a.h / a.w * 0.54 + 26. * u,
        ),
        Design::Deck => (
            a.w / 2. - 110. * u,
            a.h - (322. + crate::layout::DECK_H * 0.61) * u,
        ),
        Design::Fan => (48. * u, a.h - 84. * u),
    }
}
pub fn actions(a: &mut App) -> Pixels {
    let (x, y) = action_pos(a);
    let u = a.u();
    let (x, y) = ((x / u) as f64, (y / u) as f64);
    a.buttons.push(Button(x, y, 40., 40., Action::Favorite));
    let invalid = a
        .item()
        .is_some_and(|i| i.state.invalid() || i.state == crate::palette::State::Unavailable);
    if !invalid {
        a.buttons.push(Button(x + 48., y, 172., 40., Action::Set));
    } else {
        a.buttons.push(Button(x + 48., y, 172., 40., Action::Retry));
    }
    let fan = a.design == Design::Fan;
    paint(
        if fan { 880 } else { 440 },
        if fan { 220 } else { 80 },
        |c| {
            c.scale(2., 2.);
            let item = a.item().unwrap();
            if fan {
                let name = std::path::Path::new(&item.name)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy();
                color(c, 0xffffff, 1.);
                text(c, 0., 26., 26., &fit(c, &name, 26., 436.), true);
                color(c, 0xffffff, 0.8);
                text(c, 0., 47., 12., &item.meta, false);
                c.translate(0., 70.);
            }
            let active = a.active == Some(a.list[a.index]);
            {
                color(c, item.bg, 0.86);
                boxy(c, 0., 0., 40., 40., 20.);
                color(c, item.ink, 1.);
                if a.favorites.contains(&item.path) {
                    color(c, item.error_color, 1.);
                    text(c, 10., 27., 21., "\u{f67c}", false);
                } else {
                    text(c, 9., 31., 22., "\u{eabe}", false);
                }
            }
            if invalid {
                color(c, item.bg, 0.98);
                boxy(c, 48., 0., 172., 40., 20.);
                color(c, item.error_color, 1.);
                text(c, 82., 25., 14., "Retry check  F5", true);
                return;
            }
            color(c, if active { item.bg } else { item.accent }, 0.95);
            boxy(c, 48., 0., 172., 40., 20.);
            color(c, if active { item.ink } else { item.on_accent }, 1.);
            if active {
                color(c, item.accent, 1.);
                boxy(c, 62., 12., 16., 16., 8.);
                color(c, item.on_accent, 1.);
                text(c, 64., 26., 12., "\u{ea5e}", false);
                color(c, item.ink, 1.);
            }
            text(
                c,
                if active { 84. } else { 63. },
                25.,
                14.,
                if active {
                    "On your desktop"
                } else {
                    "Set wallpaper   ↵"
                },
                false,
            )
        },
    )
}
pub fn ticks(ink: u32) -> Pixels {
    paint(236, 236, |c| {
        c.scale(2., 2.);
        c.translate(59., 59.);
        for k in 0..60 {
            let major = k % 5 == 0;
            color(c, ink, if major { 0.7 } else { 0.35 });
            c.set_line_width(if major { 1.6 } else { 1. });
            c.move_to(0., -50.);
            c.line_to(0., if major { -57. } else { -54. });
            c.stroke().unwrap();
            c.rotate(std::f64::consts::TAU / 60.);
        }
    })
}
pub fn hub(a: &App) -> Pixels {
    paint(236, 236, |c| {
        c.scale(2., 2.);
        let item = a.item().unwrap();
        color(c, item.bg, 0.9);
        boxy(c, 13., 13., 92., 92., 46.);
        color(c, item.accent, 0.55);
        c.arc(59., 59., 45.4, 0., 4. * Q);
        c.set_line_width(1.2);
        c.stroke().unwrap();
        let centered = |s: &str, y: f64, size: f64, col, alpha| {
            color(c, col, alpha);
            c.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Bold);
            c.set_font_size(size);
            text(
                c,
                59. - c.text_extents(s).unwrap().x_advance() / 2.,
                y,
                size,
                s,
                true,
            );
        };
        centered(&format!("{:02}", a.index + 1), 57., 28., item.ink, 1.);
        centered(
            ["ALL WALLPAPERS", "FAVOURITES"][a.mode],
            71.,
            7.,
            item.ink,
            0.75,
        );
        centered(&format!("/ {}", a.list.len()), 83., 9., item.accent, 1.);
    })
}

// Menu controls are registered in panel-local coordinates as they are drawn.
pub fn panel(a: &mut App) -> Pixels {
    use crate::menu::{Control::*, DESIGNS, HEIGHT, ROWS, SPEEDS, STYLES, WIDTH};
    let u = a.u() as f64;
    let (bg, fg, accent, on_accent, error) = a
        .item()
        .map(|i| (i.bg, i.ink, i.accent, i.on_accent, i.error_color))
        .unwrap_or((0x1b1920, 0xebe4ee, 0xe6b4ff, 0x422153, 0xffb4ab));
    let m = &mut a.menu;
    m.hits.clear();
    let mut hits = vec![];
    let pixels = paint(
        (WIDTH * u).round() as i32,
        (HEIGHT * u).round() as i32,
        |c| {
            c.scale(u, u);
            let label = |x, y, size, s: &str, bold, alpha| {
                color(c, fg, alpha);
                text(c, x, y, size, s, bold);
            };
            let icon = |x, y, s: &str, col| {
                color(c, col, 1.);
                text(c, x, y, 17., s, false);
            };
            let button = |id, x, y, w, h, active| {
                let focused = m.focus == Some(id);
                if active {
                    color(c, accent, 1.)
                } else if focused {
                    color(c, accent, 0.16)
                } else if m.hover == Some(id) {
                    color(c, fg, 0.13)
                } else {
                    color(c, fg, 0.055)
                }
                boxy(c, x, y, w, h, 9.);
            };
            let help = |y, s: &str, is_error| {
                let caption = fit(c, s, 12., 416.);
                color(
                    c,
                    if is_error { error } else { fg },
                    if is_error { 1. } else { 0.81 },
                );
                text(c, 20., y, 12., &caption, false);
            };
            color(c, fg, 0.15);
            boxy(c, 0., 0., WIDTH, HEIGHT, 19.);
            color(c, bg, 0.985);
            boxy(c, 1., 1., WIDTH - 2., HEIGHT - 2., 18.);
            color(c, fg, 0.035);
            boxy(c, 1., 1., WIDTH - 2., HEIGHT - 2., 18.);
            let browsing = m.browser.is_some();
            icon(
                20.,
                44.,
                if browsing { "\u{eaad}" } else { "\u{eb20}" },
                accent,
            );
            label(
                50.,
                41.,
                17.,
                if browsing {
                    "Choose wallpaper folder"
                } else {
                    "Picker settings"
                },
                true,
                1.,
            );
            hits.push((Close, [408., 17., 34., 34.]));
            if m.hover == Some(Close) || m.focus == Some(Close) {
                button(Close, 408., 17., 34., 34., false);
            }
            icon(417., 42., "\u{eb55}", fg);
            if let Some(dir) = &m.browser {
                hits.push((Parent, [20., 64., 40., 38.]));
                button(Parent, 20., 64., 40., 38., false);
                icon(31., 91., "\u{f91c}", accent);
                label(
                    71.,
                    88.,
                    13.,
                    &fit(c, &dir.to_string_lossy(), 13., 362.),
                    true,
                    1.,
                );
                for (j, p) in m.dirs.iter().skip(m.offset).take(ROWS).enumerate() {
                    let y = 116. + j as f64 * 38.;
                    hits.push((Row(j), [20., y, 420., 36.]));
                    if m.hover == Some(Row(j)) || m.focus == Some(Row(j)) {
                        button(Row(j), 20., y, 420., 36., false);
                    }
                    icon(29., y + 26., "\u{eaad}", accent);
                    label(
                        57.,
                        y + 23.,
                        13.,
                        &fit(
                            c,
                            &p.file_name().unwrap_or_default().to_string_lossy(),
                            13.,
                            338.,
                        ),
                        false,
                        1.,
                    );
                    icon(414., y + 26., "\u{ea61}", fg);
                }
                if !m.error.is_empty() {
                    help(438., &m.error, true);
                } else if m.dirs.is_empty() {
                    help(147., "No subfolders here. You can use this folder.", false);
                } else {
                    help(
                        438.,
                        &format!(
                            "Folders {}–{} of {}",
                            m.offset + 1,
                            (m.offset + ROWS).min(m.dirs.len()),
                            m.dirs.len()
                        ),
                        false,
                    );
                }
                hits.push((Cancel, [20., 450., 130., 38.]));
                hits.push((Use, [273., 450., 167., 38.]));
                button(Cancel, 20., 450., 130., 38., false);
                label(63., 474., 13., "Cancel", true, 1.);
                button(Use, 273., 450., 167., 38., true);
                color(c, on_accent, 1.);
                text(c, 307., 474., 13., "Use this folder", true);
                return;
            }
            for (id, tool, y, title, content, hint, glyph) in [
                (
                    Folder,
                    Browse,
                    93.,
                    "WALLPAPER FOLDER",
                    a.dir.to_string_lossy().to_string(),
                    format!("{} wallpapers here. Enter saves the path.", a.items.len()),
                    "\u{eaad}",
                ),
                (
                    CommandField,
                    Reset,
                    201.,
                    "WALLPAPER COMMAND",
                    a.command.clone(),
                    if a.command == crate::menu::DEFAULT_COMMAND {
                        match a.detected_backend {
                            Some(name) => {
                                format!("Auto-detected: {name}. Or enter a command with {{}}.")
                            }
                            None => "Auto-detect (no tool found). Enter a command with {}.".into(),
                        }
                    } else {
                        "Use {} for the file. Reset restores auto-detect.".into()
                    },
                    "\u{eb15}",
                ),
            ] {
                let focused = m.focus == Some(id);
                label(20., y - 11., 12., title, true, 0.86);
                hits.push((id, [20., y, 372., 40.]));
                hits.push((tool, [400., y, 40., 40.]));
                color(
                    c,
                    if focused { accent } else { fg },
                    if focused {
                        1.
                    } else if m.hover == Some(id) {
                        0.42
                    } else {
                        0.13
                    },
                );
                boxy(c, 20., y, 372., 40., 12.);
                color(c, bg, 1.);
                boxy(c, 21., y + 1., 370., 38., 11.);
                color(c, fg, 0.085);
                boxy(c, 21., y + 1., 370., 38., 11.);
                c.save().unwrap();
                c.rectangle(32., y + 4., 348., 32.);
                c.clip();
                let value = if focused { m.input.as_str() } else { &content };
                c.select_font_face(
                    if id == CommandField {
                        "monospace"
                    } else {
                        "sans-serif"
                    },
                    FontSlant::Normal,
                    FontWeight::Normal,
                );
                c.set_font_size(13.);
                let cursor = if focused {
                    c.text_extents(&value[..m.cursor]).unwrap().x_advance()
                } else {
                    0.
                };
                let len = c.text_extents(value).unwrap().x_advance();
                let x = 33.
                    - if focused {
                        (cursor - 343.).max(0.)
                    } else {
                        (len - 344.).max(0.)
                    };
                if focused {
                    m.text_origin = x;
                    color(c, accent, if m.selected { 0.37 } else { 1. });
                    if m.selected {
                        boxy(c, x, y + 11., len, 18., 1.)
                    } else {
                        boxy(c, x + cursor, y + 10., 1.4, 20., 0.)
                    }
                }
                color(c, fg, 1.);
                c.move_to(x, y + 25.);
                let _ = c.show_text(value);
                c.restore().unwrap();
                button(tool, 400., y, 40., 40., false);
                icon(411., y + 28., glyph, fg);
                if focused && !m.error.is_empty() {
                    help(y + 59., &m.error, true)
                } else if focused && m.input != content {
                    help(y + 59., "Enter to save  ·  Esc to discard", false)
                } else {
                    help(y + 59., &hint, false)
                }
            }
            for (row, y, title, names, glyphs) in [
                (
                    0,
                    309.,
                    "LOOK",
                    ["Deck of swatches", "Fan from a hub", "Carousel"],
                    ["\u{f510}", "\u{ea5d}", "\u{f659}"],
                ),
                (
                    1,
                    417.,
                    "SETTING A WALLPAPER",
                    ["Grow in", "Transition", "Stay open"],
                    ["\u{ea24}", "\u{f38e}", "\u{ed60}"],
                ),
            ] {
                label(20., y - 11., 12., title, true, 0.86);
                color(c, fg, 0.08);
                boxy(c, 20., y, 420., 40., 12.);
                for j in 0..3 {
                    let id = if row == 0 { Look(j) } else { After(j) };
                    let active = if row == 0 {
                        a.design == DESIGNS[j]
                    } else {
                        a.style == STYLES[j]
                    };
                    let x = 23. + 138. * j as f64;
                    hits.push((id, [x, y + 2., 138., 36.]));
                    if active || m.hover == Some(id) || m.focus == Some(id) {
                        button(id, x + 1., y + 4., 136., 32., active);
                    }
                    let col = if active { on_accent } else { fg };
                    c.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Bold);
                    c.set_font_size(11.5);
                    let len = c.text_extents(names[j]).unwrap().x_advance();
                    let start = x + 69. - (len + 20.) / 2.;
                    color(c, col, 1.);
                    text(c, start, y + 27., 15., glyphs[j], false);
                    text(c, start + 20., y + 24., 11.5, names[j], true);
                }
                let note = if row == 0 {
                    match a.design {
                        Design::Deck => "Colour swatches below each wallpaper in a curved deck.",
                        Design::Fan => "Drag the hub along the edge to reposition the fan.",
                        Design::Carousel => {
                            "Whole wallpapers on a ring in 3D, the one in front flat in the middle."
                        }
                    }
                } else {
                    match a.style.as_str() {
                        "stay" => "Apply the wallpaper and keep the picker open.",
                        "transition" => {
                            "Let the wallpaper command handle the transition, then close."
                        }
                        _ => "The chosen one grows into the wallpaper, then the picker closes.",
                    }
                };
                if row == 1 && !a.message.is_empty() {
                    help(y + 60., &a.message, true)
                } else {
                    help(y + 60., note, false)
                }
            }
            for (y, title, selected, control) in [
                (
                    529.,
                    "ANIMATION SPEED",
                    a.speed,
                    Speed as fn(usize) -> crate::menu::Control,
                ),
                (615., "FADE SPEED", a.fade_speed, FadeSpeed),
            ] {
                label(20., y - 14., 12., title, true, 0.86);
                color(c, fg, 0.08);
                boxy(c, 20., y, 420., 40., 12.);
                for (j, speed) in SPEEDS.iter().enumerate() {
                    let id = control(j);
                    let x = 23. + j as f64 * 82.8;
                    let active = *speed == selected;
                    hits.push((id, [x, y + 2., 82.8, 36.]));
                    if active || m.hover == Some(id) || m.focus == Some(id) {
                        button(id, x + 1., y + 4., 80.8, 32., active);
                    }
                    let name = format!("{speed}×");
                    c.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Bold);
                    c.set_font_size(12.);
                    let len = c.text_extents(&name).unwrap().x_advance();
                    color(c, if active { on_accent } else { fg }, 1.);
                    text(c, x + (82.8 - len) / 2., y + 24., 12., &name, true);
                }
            }
        },
    );
    m.hits = hits;
    m.dirty = false;
    pixels
}

pub fn cursor_at(value: &str, x: f64, mono: bool, u: f64) -> usize {
    let s = ImageSurface::create(Format::ARgb32, 1, 1).unwrap();
    let c = Context::new(&s).unwrap();
    c.scale(u, u);
    c.select_font_face(
        if mono { "monospace" } else { "sans-serif" },
        FontSlant::Normal,
        FontWeight::Normal,
    );
    c.set_font_size(13.);
    let chars: Vec<_> = value
        .char_indices()
        .map(|(i, _)| i)
        .chain([value.len()])
        .collect();
    let at = |i: usize| c.text_extents(&value[..i]).unwrap().x_advance();
    let right = chars.partition_point(|&i| at(i) < x).min(chars.len() - 1);
    let left = right.saturating_sub(1);
    if x - at(chars[left]) < at(chars[right]) - x {
        chars[left]
    } else {
        chars[right]
    }
}
