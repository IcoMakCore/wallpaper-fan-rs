use crate::{
    app::App,
    gpu::{Gpu, Tex, rgb},
    layout::*,
    library::*,
    ui,
};
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};
pub struct Renderer {
    generation: usize,
    pub gpu: Gpu,
    pool: Pool,
    loading: HashSet<Key>,
    textures: HashMap<Key, Tex>,
    labels: HashMap<usize, (Tex, bool, bool)>,
    tools: Option<Tex>,
    hub: Option<(Tex, Tex)>,
    bar: Option<(Tex, f32)>,
    panel: Option<Tex>,
    back: Option<usize>,
    prev: Option<usize>,
    fade: Instant,
    pub loaded: bool,
    pub preview: bool,
    design: Design,
    ids: Vec<usize>,
}
impl Renderer {
    pub fn new(gpu: Gpu, a: &App, pool: Pool, loading: HashSet<Key>) -> Self {
        Self {
            generation: a.generation,
            gpu,
            pool,
            loading,
            textures: HashMap::new(),
            labels: HashMap::new(),
            tools: None,
            hub: None,
            bar: None,
            panel: None,
            back: None,
            prev: None,
            fade: Instant::now(),
            loaded: false,
            preview: false,
            design: a.design,
            ids: vec![],
        }
    }
    pub fn busy(&self, a: &App) -> bool {
        !self.loading.is_empty() || a.animated(self.fade) < 0.54
    }
    pub fn update(&mut self, a: &mut App) -> bool {
        let mut redraw = false;
        if self.generation != a.generation {
            self.generation = a.generation;
            self.pool = Pool::new(a.w as i32, a.h as i32, &[]);
            self.loading.clear();
            self.ids.clear();
            self.prev = None;
            self.back = None;
            for (_, (t, _, _)) in self.labels.drain() {
                self.gpu.free(t)
            }
            for (_, t) in self.textures.drain() {
                if t != self.gpu.white {
                    self.gpu.free(t)
                }
            }
        }
        let cur = a.list.get(a.index).copied();
        let elapsed = a.moved.elapsed().as_secs_f32();
        let limit = if a.design == Design::Fan { 9 } else { 7 };
        let ids = &a.list[a.index.saturating_sub(limit)..(a.index + limit + 1).min(a.list.len())];
        if self.ids != ids || self.design != a.design {
            self.pool.discard(ids, cur, &mut self.loading);
            self.ids = ids.to_vec();
            self.loaded = false;
            self.labels.retain(|i, (t, _, _)| {
                if self.design != a.design || !ids.contains(i) {
                    self.gpu.free(*t);
                    false
                } else {
                    true
                }
            });
            self.design = a.design;
        }
        if a.animated(self.fade) > 0.52 {
            self.prev = None
        }
        self.textures.retain(|&(id, full), t| {
            let keep = if full {
                [self.back, self.prev, cur].contains(&Some(id))
            } else {
                ids.contains(&id)
                    || a.glimpse == Some(id)
                    || a.cards.iter().any(|c| a.list.get(c.i) == Some(&id))
            };
            if !keep && *t != self.gpu.white {
                self.gpu.free(*t)
            }
            keep
        });
        let mut jobs = vec![];
        let mut want = |key: Key| {
            if !a.items[key.0].state.invalid()
                && !self.textures.contains_key(&key)
                && self.loading.insert(key)
            {
                jobs.push((key, a.items[key.0].clone()))
            }
        };
        for d in (0..=limit).rev() {
            for j in [a.index.checked_sub(d), Some(a.index + d)]
                .into_iter()
                .flatten()
            {
                if let Some(&id) = a.list.get(j) {
                    want((id, false))
                }
            }
        }
        if let Some(i) = cur
            && (elapsed >= 0.11 || self.back.is_none() || a.choosing.is_some())
        {
            want((i, true))
        }
        if let Some(id) = a.glimpse
            && a.glimpse_at.elapsed().as_millis() > 70
        {
            want((id, false))
        }
        if !jobs.is_empty() {
            self.pool.push(jobs)
        }
        let mut failed = Vec::new();
        for _ in 0..5 {
            let Ok((key, data)) = self.pool.results.try_recv() else {
                break;
            };
            self.loading.remove(&key);
            if key.1 && Some(key.0) != cur
                || !key.1 && !ids.contains(&key.0) && a.glimpse != Some(key.0)
            {
                continue;
            }
            if a.items[key.0].state.invalid() {
                continue;
            }
            let tex = match data {
                Ok(p) => self.gpu.tex(&p),
                Err(e) => {
                    eprintln!("Image error {e}");
                    failed.push(key.0);
                    continue;
                }
            };
            self.textures.insert(key, tex);
            redraw = true;
        }
        if let Some(id) = cur
            && a.items[id].state.invalid()
        {
            self.prev = None;
            self.back = None;
        }
        if let Some(id) = cur
            && !a.items[id].state.invalid()
            && self.back != cur
            && self.textures.contains_key(&(id, true))
        {
            self.prev = self.back;
            self.back = cur;
            self.fade = Instant::now();
            self.preview = true;
            redraw = true;
        }
        if cur.is_none() {
            self.prev = None;
            self.back = None
        }
        if !ids.is_empty()
            && ids.iter().all(|&id| {
                self.textures
                    .get(&(id, false))
                    .is_some_and(|&t| t != self.gpu.white)
            })
        {
            self.loaded = true
        }
        for id in failed {
            a.failed(id, "Preview unavailable · unreadable image or cache error");
        }
        for id in a.changed_labels.drain(..) {
            if let Some((t, _, _)) = self.labels.remove(&id) {
                self.gpu.free(t);
            }
        }
        if a.dirty || a.menu.dirty {
            a.menu.dirty = false;
            if let Some(old) = self.panel.take() {
                self.gpu.free(old);
            }
            if a.settings {
                self.panel = Some(self.gpu.tex(&ui::panel(a)));
            }
            redraw = true;
        }
        if a.dirty {
            if let Some((t, _)) = self.bar.take() {
                self.gpu.free(t)
            }
            if let Some(t) = self.tools.take() {
                self.gpu.free(t)
            }
            if let Some((t, ticks)) = self.hub.take() {
                self.gpu.free(ticks);
                self.gpu.free(t)
            }
            let (p, b) = ui::header(a);
            a.buttons = b;
            if a.item().is_some() {
                self.tools = Some(self.gpu.tex(&ui::actions(a)));
                if a.design == Design::Fan {
                    self.hub = Some((
                        self.gpu.tex(&ui::hub(a)),
                        self.gpu.tex(&ui::ticks(a.item().unwrap().ink)),
                    ))
                }
            }
            self.bar = Some((self.gpu.tex(&p), p.h as f32));
            self.labels.retain(|&id, (t, fav, active)| {
                let valid = *active == (a.active == Some(id))
                    && *fav == a.favorites.contains(&a.items[id].path);
                if !valid {
                    self.gpu.free(*t);
                }
                valid
            });
            a.dirty = false;
            redraw = true;
        }
        redraw
    }
    pub fn draw(&mut self, a: &mut App, close: f32) -> (f32, f32) {
        let g = &self.gpu;
        let (w, h) = (a.w, a.h);
        let u = a.u();
        let t = a.animated(a.start);
        let shown = out(t / 0.38) * close;
        let deal = if a.design == Design::Fan || a.holding() {
            a.deal()
        } else {
            a.deal()
                * a.closing
                    .map_or(1., |x| 1. - unit(a.animated(x) / 0.22).powi(3))
        };
        let peek = a.peek();
        let pick = if a.style == "grow" {
            a.choosing
                .filter(|_| a.item().is_some_and(|i| !i.state.pending()))
                .map_or(0., |i| a.animated(i))
        } else {
            0.
        };
        let rise = if a.design == Design::Fan { 0.16 } else { 0.1 };
        let choice = if a.design == Design::Deck {
            smooth(pick - 2.17)
        } else if pick <= 0.62 {
            out(pick / 0.62) * rise
        } else {
            rise + (1. - rise) * smooth((pick - 0.62) / 0.95)
        };
        let hush = out(pick / 0.42);
        let pos = a.pos();
        let scene = Scene {
            w,
            h,
            pos,
            current: a.index,
            deal,
            peek,
            choice,
            design: a.design,
            hub: a.hub,
            hover: a.hover,
            hover_amount: out(a.animated(a.hover_since) / 0.16),
        };
        a.cards = scene.cards(a.list.len());
        // The last frame is the undecorated picture, including the area behind the hub.
        if a.holding()
            && let Some(id) = a.list.get(a.index)
            && let Some(&tex) = self
                .textures
                .get(&(*id, true))
                .or_else(|| self.textures.get(&(*id, false)))
        {
            // Fade into the live desktop, without folding the Fan or fading to black.
            g.clear(0.);
            g.draw(
                tex,
                None,
                [
                    [w / 2., h / 2., w, h],
                    [0., 0., 0., close],
                    [0., 0., 0., 5.],
                    [0.; 4],
                    [0.; 4],
                ],
            );
            return (0., 0.);
        }
        let fade = a.animated(self.fade);
        g.clear(0.55 * shown * (1. - hush));
        for (id, alpha, scale) in [
            (self.prev, 1., 1.),
            (
                self.back,
                out(fade / 0.30),
                1. + 0.035 * (1. - out(fade / 0.52)),
            ),
        ] {
            if let Some(id) = id
                && let Some(&tex) = self.textures.get(&(id, true))
            {
                g.draw(
                    tex,
                    None,
                    [
                        [w / 2., h / 2., w * scale, h * scale],
                        [0., 0., 0., alpha * shown],
                        [0., 0., 0., 5.],
                        [0.; 4],
                        [0.; 4],
                    ],
                );
            }
        }
        let shade = |ring: f32| {
            g.draw(
                g.white,
                None,
                [
                    [w / 2., h / 2., w, h],
                    [0., 0., 0., shown],
                    [
                        0.,
                        (1. - 0.85 * peek) * (1. - hush),
                        ring * (1. - peek) * (1. - hush),
                        2.,
                    ],
                    [0.; 4],
                    [0.; 4],
                ],
            )
        };
        if a.design != Design::Fan {
            shade(if a.design == Design::Carousel {
                0.3
            } else {
                0.
            })
        }
        if a.design == Design::Deck && pick > 0. {
            let lift = out(pick / 1.25);
            for c in &mut a.cards {
                if c.i == a.index {
                    let mid = (h * 0.5 / (DECK_H * u)).clamp(1.4, 2.4);
                    c.rect[1] += (h / 2. - c.rect[1]) * lift;
                    c.rect[2] += (212. * u * mid - c.rect[2]) * lift * (1. - choice);
                    c.rect[3] += (DECK_H * u * mid - c.rect[3]) * lift * (1. - choice);
                    c.depth = -1.;
                } else {
                    c.rect[1] += unit(pick / 0.56).powi(3) * 640. * u
                }
            }
        }
        for c in &a.cards {
            if c.opacity < 0.003 || c.rect[1] - c.rect[3] > h {
                continue;
            }
            let id = a.list[c.i];
            let item = &a.items[id];
            if item.state.invalid() && a.design != Design::Fan {
                let [r, green, b] = rgb(item.bg);
                g.draw(
                    g.white,
                    None,
                    [
                        c.rect,
                        [c.rot, c.tilt, 0., shown * c.opacity],
                        [12. * u, 0., 0., 6.],
                        [r, green, b, 1.],
                        [0.; 4],
                    ],
                );
                let t = self
                    .labels
                    .entry(id)
                    .or_insert_with(|| {
                        (
                            g.tex(&ui::broken(item, a.design == Design::Deck)),
                            false,
                            false,
                        )
                    })
                    .0;
                g.draw(
                    t,
                    None,
                    [
                        c.rect,
                        [c.rot, c.tilt, 0., shown * c.opacity],
                        [0., 0., 0., 1.],
                        [0.; 4],
                        [0.; 4],
                    ],
                );
                continue;
            }
            if item.state.invalid() {
                continue;
            }
            let mut tex = self.textures.get(&(id, false)).copied().unwrap_or(g.white);
            if c.i == a.index
                && self.back == Some(id)
                && (c.zoom > 0.04
                    || a.design == Design::Fan
                    || (a.design == Design::Carousel && c.rect[2] > 768.))
            {
                tex = self.textures[&(id, true)]
            }
            let fan = a.design == Design::Fan;
            let label = if fan {
                None
            } else {
                Some(
                    self.labels
                        .entry(id)
                        .or_insert_with(|| {
                            let fav = a.favorites.contains(&item.path);
                            let active = a.active == Some(id);
                            (
                                g.tex(&ui::label(item, fav, active, a.design == Design::Deck)),
                                fav,
                                active,
                            )
                        })
                        .0,
                )
            };
            let mut col = rgb(item.accent);
            if !fan {
                for v in &mut col {
                    *v = 0.95 * (1. - c.front) + *v * c.front
                }
            }
            let op = shown * c.opacity;
            let scale = match a.design {
                Design::Carousel => c.rect[2] / (520. * u),
                Design::Deck => c.rect[2] / (212. * u),
                Design::Fan => 1.,
            };
            let r = if fan {
                0.
            } else {
                16. * u * scale * (1. - c.zoom)
            };
            let kind = if fan {
                3.
            } else if a.design == Design::Deck {
                4.
            } else {
                0.
            };
            g.draw(
                tex,
                label,
                [
                    c.rect,
                    [c.rot, c.tilt, if fan { 0. } else { 58. * u * scale }, op],
                    [r, c.dim, (1. + 1.4 * c.front) * u * scale, kind],
                    [col[0], col[1], col[2], 1. - unit(c.zoom * 4.)],
                    if fan {
                        c.fan
                    } else {
                        [
                            c.front,
                            if c.i == a.index {
                                unit((pick - 1.25) / 0.82) * 1.7
                            } else {
                                0.
                            },
                            0.,
                            0.,
                        ]
                    },
                ],
            );
        }
        if a.design == Design::Fan {
            shade(0.)
        }
        if let Some(tex) = self.tools {
            let (x, y) = ui::action_pos(a);
            let (tw, th) = if a.design == Design::Fan {
                (440. * u, 110. * u)
            } else {
                (220. * u, 40. * u)
            };
            let alpha = unit(deal * 1.6 - 0.6) * (1. - peek) * (1. - hush);
            g.draw(
                tex,
                None,
                [
                    [
                        x + tw / 2.,
                        y + 40. * u - th / 2. + (1. - deal) * 40. * u,
                        tw,
                        th,
                    ],
                    [0., 0., 0., alpha],
                    [0., 0., 0., 1.],
                    [0.; 4],
                    [0.; 4],
                ],
            );
            if let Some((body, ticks)) = self.hub {
                let (hx, hy) = (a.hub[0] * w, a.hub[1] * h);
                for (texture, angle) in [(ticks, (-12. * pos).to_radians()), (body, 0.)] {
                    g.draw(
                        texture,
                        None,
                        [
                            [hx, hy, 118. * u, 118. * u],
                            [angle, 0., 0., alpha],
                            [0., 0., 0., 1.],
                            [0.; 4],
                            [0.; 4],
                        ],
                    );
                }
                let aim = (h / 2. - hy).atan2(hx - w / 2.);
                let [red, green, blue] = rgb(a.item().unwrap().accent);
                g.draw(
                    g.white,
                    None,
                    [
                        [
                            hx - aim.cos() * 47. * u,
                            hy + aim.sin() * 47. * u,
                            9. * u,
                            9. * u,
                        ],
                        [std::f32::consts::FRAC_PI_4, 0., 0., alpha],
                        [0., 0., 0., 6.],
                        [red, green, blue, 1.],
                        [0.; 4],
                    ],
                );
            }
        }
        if let Some(id) = a.glimpse
            && let Some(&t) = self.textures.get(&(id, false))
            && let Some(j) = a.list.iter().position(|&n| n == id)
        {
            let x = a.pad() + (w - 2. * a.pad()) * ((j as f32 + 0.5) / a.list.len() as f32);
            let edge = (128. * u).min(w / 2.);
            g.draw(
                t,
                None,
                [
                    [x.clamp(edge, w - edge), 183. * u, 240. * u, 135. * u],
                    [0., 0., 0., shown],
                    [9. * u, 0., 0., 5.],
                    [0.; 4],
                    [0.; 4],
                ],
            );
        }
        let bar_offset = -(1. - shown) * 18. * u - peek.max(hush) * 24. * u;
        let opacity = shown * (1. - peek) * (1. - hush);
        if let Some((bar, bh)) = self.bar {
            g.draw(
                bar,
                None,
                [
                    [w / 2., bh / 2. + bar_offset, w, bh],
                    [0., 0., 0., opacity],
                    [0., 0., 0., 1.],
                    [0.; 4],
                    [0.; 4],
                ],
            );
            if !a.settings
                && let Some(item) = a.item()
            {
                let pad = a.pad();
                let seg = (w - 2. * pad) / a.list.len() as f32;
                let x = pad + (pos + 0.5) * seg;
                let span = if a.design == Design::Fan { 9.5 } else { 7.5 } * seg;
                let left = (x - span).max(pad);
                let right = (x + span).min(w - pad);
                let y = 87. * u + bar_offset;
                for (cx, width, radius, stroke, color, alpha) in [
                    (
                        (left + right) / 2.,
                        right - left,
                        5. * u,
                        1.3 * u,
                        item.ink,
                        0.55,
                    ),
                    (x, seg.clamp(3. * u, 6. * u), 1.5 * u, 0., item.accent, 1.),
                ] {
                    if width <= 0. {
                        continue;
                    }
                    let [red, green, blue] = rgb(color);
                    g.draw(
                        g.white,
                        None,
                        [
                            [cx, y, width, 20. * u],
                            [0., 0., 0., opacity * alpha],
                            [radius.min(width / 2.), stroke, 0., 6.],
                            [red, green, blue, 1.],
                            [0.; 4],
                        ],
                    );
                }
            }
        }
        if let Some(panel) = self.panel {
            let (x, y) = crate::menu::Menu::origin(a);
            let (pw, ph) = (
                (crate::menu::WIDTH as f32 * u).round(),
                (crate::menu::HEIGHT as f32 * u).round(),
            );
            g.draw(
                panel,
                None,
                [
                    [
                        (x as f32 * u).round() + pw / 2.,
                        (y as f32 * u).round() + ph / 2.,
                        pw,
                        ph,
                    ],
                    [0., 0., 0., shown],
                    [0., 0., 0., 1.],
                    [0.; 4],
                    [0.; 4],
                ],
            );
        }
        (bar_offset, opacity)
    }
}
