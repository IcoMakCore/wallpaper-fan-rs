use crate::{
    layout::*,
    library::*,
    palette::{Profile, Queue, State},
    ui::{Action, Button},
};
use serde_json::{Value, json};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym as K};
use std::{collections::HashSet, path::PathBuf, sync::mpsc, time::Instant};

fn save_favorites(paths: &HashSet<PathBuf>) -> anyhow::Result<()> {
    let paths = serde_json::to_value(paths)?;
    save("favorites.json", &json!({"favorites":paths}))
}

pub struct App {
    pub generation: usize,
    pub colors: Queue,
    pub changed_labels: Vec<usize>,
    pub drag_hub: bool,
    last_click: Option<(usize, Instant)>,
    pub items: Vec<Item>,
    pub list: Vec<usize>,
    pub favorites: HashSet<PathBuf>,
    pub active: Option<usize>,
    pub index: usize,
    pub mode: usize,
    pub sort: usize,
    pub design: Design,
    pub style: String,
    pub speed: f32,
    pub fade_speed: f32,
    speed_changed: Option<Instant>,
    pub settings: bool,
    pub menu: crate::menu::Menu,
    pub command: String,
    pub detected_backend: Option<&'static str>,
    pub ctrl: bool,
    pub hub: [f32; 2],
    pub w: f32,
    pub h: f32,
    pub message: String,
    pub buttons: Vec<Button>,
    pub cards: Vec<Card>,
    pub hover: Option<usize>,
    pub hover_since: Instant,
    pub glimpse: Option<usize>,
    pub glimpse_at: Instant,
    pub start: Instant,
    pub layout_changed: Option<Instant>,
    pub moved: Instant,
    pub closing: Option<Instant>,
    pub choosing: Option<Instant>,
    pub dirty: bool,
    pub dry_run: bool,
    pub dir: PathBuf,
    from: f32,
    peek: bool,
    peek_at: Instant,
    peek_from: f32,
    pub(crate) drag: Option<(f32, f32, f32, bool)>,
    wheel: f64,
    applying: Option<mpsc::Receiver<anyhow::Result<()>>>,
    applied: bool,
}
impl App {
    pub fn new(
        items: Vec<Item>,
        cfg: Value,
        dir: PathBuf,
        current: Option<PathBuf>,
        dry_run: bool,
        profile: Profile,
    ) -> Self {
        let now = Instant::now();
        let active = items.iter().position(|i| current.as_ref() == Some(&i.path));
        let mut favorites: HashSet<PathBuf> =
            serde_json::from_value(settings("favorites.json")["favorites"].clone())
                .unwrap_or_default();
        let mut message = String::new();
        if favorites.iter().any(|p| p.is_relative()) {
            let folder = cfg["wallpaperDir"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(expand_dir)
                .unwrap_or_else(|| dir.clone());
            if let Ok(base) = std::path::absolute(folder) {
                favorites = favorites.into_iter().map(|p| base.join(p)).collect();
                if !dry_run && let Err(e) = save_favorites(&favorites) {
                    message = format!("Cannot migrate favourites · {e}");
                }
            }
        }
        let design = match cfg["wallpaperPickerDesign"].as_str() {
            Some("deck") => Design::Deck,
            Some("fan") => Design::Fan,
            _ => Design::Carousel,
        };
        let index = active.unwrap_or(0);
        let preset = |key: &str| {
            cfg[key]
                .as_f64()
                .map(|n| n as f32)
                .filter(|v| crate::menu::SPEEDS.contains(v))
        };
        let speed = preset("animationSpeed").unwrap_or(1.);
        Self {
            generation: 0,
            colors: Queue::new(profile),
            changed_labels: vec![],
            drag_hub: false,
            last_click: None,
            index,
            active,
            favorites,
            list: (0..items.len()).collect(),
            items,
            mode: 0,
            sort: 0,
            design,
            speed,
            fade_speed: preset("fadeSpeed").unwrap_or(speed),
            speed_changed: None,
            style: cfg["wallpaperSetStyle"].as_str().unwrap_or("grow").into(),
            settings: false,
            menu: Default::default(),
            ctrl: false,
            command: cfg["wallpaperCommand"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(crate::menu::DEFAULT_COMMAND)
                .into(),
            detected_backend: None,
            hub: [
                cfg["wallpaperFanHubX"].as_f64().unwrap_or(0.97) as f32,
                cfg["wallpaperFanHubY"].as_f64().unwrap_or(0.42) as f32,
            ],
            w: 0.,
            h: 0.,
            message,
            buttons: vec![],
            cards: vec![],
            hover: None,
            hover_since: now,
            glimpse: None,
            glimpse_at: now,
            start: now,
            layout_changed: None,
            moved: now,
            closing: None,
            choosing: None,
            dirty: true,
            dry_run,
            dir,
            from: index as f32,
            peek: false,
            peek_at: now,
            peek_from: 0.,
            drag: None,
            wheel: 0.,
            applying: None,
            applied: false,
        }
    }
    pub fn u(&self) -> f32 {
        ui_scale(self.w, self.h)
    }
    pub fn pad(&self) -> f32 {
        100f32.min(self.w * 0.04)
    }
    pub fn item(&self) -> Option<&Item> {
        self.list.get(self.index).map(|&j| &self.items[j])
    }
    // Finish old motion when a preset changes, so a slower rate cannot replay the entrance.
    pub fn animated(&self, since: Instant) -> f32 {
        if self.speed_changed.is_some_and(|at| since < at) {
            return 10.;
        }
        since.elapsed().as_secs_f32() * self.speed
    }
    pub fn set_speed(&mut self, speed: f32) {
        if self.speed != speed {
            self.speed = speed;
            self.speed_changed = Some(Instant::now());
            self.dirty = true;
        }
    }
    pub fn grow_duration(&self) -> f32 {
        if self.design == Design::Deck {
            3.17
        } else {
            1.57
        }
    }
    pub fn holding(&self) -> bool {
        self.style == "grow"
            && self.applied
            && self
                .choosing
                .is_some_and(|at| self.animated(at) >= self.grow_duration())
    }
    pub fn pos(&self) -> f32 {
        self.from + (self.index as f32 - self.from) * out(self.animated(self.moved) / 0.38)
    }
    pub fn peek(&self) -> f32 {
        self.peek_from
            + ((self.peek as u8 as f32) - self.peek_from) * out(self.animated(self.peek_at) / 0.30)
    }
    pub(crate) fn set_peek(&mut self, v: bool) {
        self.peek_from = self.peek();
        self.peek = v;
        self.peek_at = Instant::now()
    }
    pub fn target(&mut self, j: isize) {
        if self.list.is_empty() || self.choosing.is_some() {
            return;
        }
        let t = j.clamp(0, self.list.len() as isize - 1) as usize;
        let p = self.pos();
        self.from = if (p - t as f32).abs() > 9. {
            t as f32 + (p - t as f32).signum() * 3.
        } else {
            p
        };
        if self.item().is_some_and(|i| i.state.invalid()) {
            self.message.clear()
        }
        self.index = t;
        self.moved = Instant::now();
        self.dirty = true;
        self.hover = None;
    }
    pub fn step(&mut self, d: isize) {
        self.target(self.index as isize + d)
    }
    // Match the QML close animation. A completed selection fades as a single image.
    pub fn close_duration(&self) -> f32 {
        (if self.holding() { 0.340 } else { 0.240 }) / self.fade_speed
    }
    pub fn close_opacity(&self) -> f32 {
        self.closing.map_or(1., |at| {
            1. - unit(at.elapsed().as_secs_f32() / self.close_duration()).powi(3)
        })
    }
    pub fn close(&mut self) {
        if self.closing.is_none() {
            self.closing = Some(Instant::now())
        }
    }
    pub fn rebuild(&mut self) {
        let old = self.list.get(self.index).copied();
        self.list = (0..self.items.len())
            .filter(|&j| self.mode == 0 || self.favorites.contains(&self.items[j].path))
            .collect();
        match self.sort {
            1 => self.list.sort_by_key(|&j| self.items[j].hue()),
            2 => self
                .list
                .sort_by_key(|&j| std::cmp::Reverse(self.items[j].modified)),
            _ => {}
        }
        self.index = self
            .list
            .iter()
            .position(|&i| Some(i) == old)
            .or_else(|| self.list.iter().position(|&i| Some(i) == self.active))
            .unwrap_or(0);
        self.from = self.index as f32;
        self.moved = Instant::now();
        self.dirty = true;
        self.hover = None;
        self.glimpse = None;
        self.last_click = None;
        self.cards.clear()
    }
    pub(crate) fn persist(&mut self) {
        if self.dry_run {
            return;
        }
        let v = json!({"animationSpeed":self.speed,"fadeSpeed":self.fade_speed,"wallpaperDir":self.dir,"wallpaperPickerDesign":self.design.name(),"wallpaperCommand":self.command,"wallpaperSetStyle":self.style,"wallpaperFanHubX":self.hub[0],"wallpaperFanHubY":self.hub[1]});
        if let Err(e) = save("settings.json", &v) {
            self.message = e.to_string()
        }
    }
    pub(crate) fn set_design(&mut self, design: Design) {
        if self.design == design {
            return;
        }
        self.design = design;
        // Only the cards repeat their entrance. The window clock must keep running.
        self.layout_changed = Some(Instant::now());
        self.hover = None;
        self.drag = None;
        self.dirty = true;
        self.persist();
    }
    pub fn deal(&self) -> f32 {
        match self.layout_changed {
            Some(at) => out(self.animated(at) / 0.38),
            None => out(self.animated(self.start) / 0.76),
        }
    }
    pub fn action(&mut self, act: Action) {
        if self.choosing.is_some() {
            return;
        }
        self.dirty = true;
        if !matches!(act, Action::Set) {
            self.message.clear();
        }
        match act {
            Action::Retry => self.reload(),
            Action::Mode(m) => {
                self.mode = m;
                self.rebuild();
            }
            Action::Sort(n) => {
                self.sort = n;
                self.rebuild()
            }
            Action::Favorite => {
                if let Some(i) = self.item() {
                    let name = i.path.clone();
                    if !self.favorites.remove(&name) {
                        self.favorites.insert(name);
                    }
                    if !self.dry_run
                        && let Err(e) = save_favorites(&self.favorites)
                    {
                        self.message = e.to_string()
                    }
                    self.rebuild()
                }
            }
            Action::Design => self.set_design(self.design.next()),
            Action::Set => self.choose(),
            Action::Peek => self.set_peek(!self.peek),
            Action::Close => self.close(),
            Action::Settings => self.toggle_menu(),
        }
    }
    pub fn reload(&mut self) {
        if self.choosing.is_some() {
            return;
        }
        let profile = Profile::detect();
        self.detected_backend =
            crate::backend::detect_with_noctalia(!profile.local).map(|b| b.name());
        match scan(&self.dir, &profile) {
            Ok(mut items) => {
                let old = self.item().map(|i| i.path.clone());
                if let Some(i) = items.iter_mut().find(|i| Some(&i.path) == old.as_ref()) {
                    i.state = State::Pending;
                }
                let active = self
                    .active
                    .and_then(|id| self.items.get(id))
                    .map(|i| i.path.clone());
                self.active = items.iter().position(|i| Some(&i.path) == active.as_ref());
                self.list = items
                    .iter()
                    .position(|i| Some(&i.path) == old.as_ref())
                    .into_iter()
                    .collect();
                self.index = 0;
                self.items = items;
                self.generation += 1;
                self.colors = Queue::new(profile);
                self.changed_labels.clear();
                self.message.clear();
                self.rebuild();
            }
            Err(e) => {
                self.message = e.to_string();
                self.dirty = true;
            }
        }
    }
    pub fn failed(&mut self, id: usize, why: &'static str) {
        if !self.items[id].state.invalid() {
            self.items[id].state = State::Invalid(why);
        }
        self.changed_labels.push(id);
        if self.list.get(self.index) == Some(&id) && self.applying.is_none() {
            self.choosing = None;
            self.message.clear();
            self.set_peek(false);
        }
        self.dirty = true;
    }
    fn choose(&mut self) {
        if self.item().is_none() {
            return;
        }
        if self
            .item()
            .is_some_and(|i| i.state.invalid() || i.state == State::Unavailable)
        {
            self.set_peek(false);
            self.dirty = true;
            return;
        }
        if self.choosing.is_none() {
            self.choosing = Some(Instant::now());
            self.applied = false;
            self.settings = false;
            self.dirty = true;
            self.set_peek(false)
        }
    }
    pub fn tick(&mut self) {
        if self.choosing.is_none() && self.colors.refresh(&mut self.items) {
            self.changed_labels.extend(0..self.items.len());
            self.dirty = true;
            if self.sort == 1 {
                self.rebuild();
            }
        }
        let mut resort = false;
        for id in self.colors.update(&mut self.items, &self.list, self.index) {
            if let State::Invalid(why) = self.items[id].state {
                self.failed(id, why);
            } else {
                self.changed_labels.push(id);
            }
            if self.choosing.is_some()
                && self.list.get(self.index) == Some(&id)
                && self.items[id].state == State::Ready
            {
                self.choosing = Some(Instant::now());
            }
            if self.dry_run && self.list.get(self.index) == Some(&id) {
                eprintln!(
                    "palette {:?} #{:06x}",
                    self.items[id].state, self.items[id].accent
                );
            }
            self.dirty = true;
            resort = self.sort == 1 && self.colors.running == 0;
        }
        if resort && self.choosing.is_none() {
            self.rebuild();
        }
        if let Some(start) = self.choosing {
            if let Some(item) = self.item() {
                if item.state.pending() {
                    return;
                }
                if item.state.invalid() || item.state == State::Unavailable {
                    self.choosing = None;
                    self.dirty = true;
                    return;
                }
            }
            let t = self.animated(start);
            let grow = self.style == "grow";
            let deck = self.design == Design::Deck;
            if self.dry_run {
                self.applied = true
            }
            if !self.applied
                && self.applying.is_none()
                && (!grow
                    || if !self.colors.profile.local
                        && (self.command == crate::menu::DEFAULT_COMMAND
                            || self.command == "noctalia msg wallpaper-set {}")
                    {
                        self.animated(self.start) >= 0.38
                    } else {
                        t >= if deck { 1.25 } else { 0.62 }
                    })
            {
                let Some(item) = self.item().cloned() else {
                    self.choosing = None;
                    return;
                };
                let (tx, rx) = mpsc::channel();
                self.applying = Some(rx);
                let command = self.command.clone();
                std::thread::spawn(move || {
                    let result = crate::menu::apply(item, &command);
                    let _ = tx.send(result);
                });
            }
            if let Some(rx) = &self.applying
                && let Ok(r) = rx.try_recv()
            {
                self.applying = None;
                self.dirty = true;
                if let Err(e) = r {
                    self.message = e.to_string();
                    self.choosing = None;
                    return;
                }
                self.active = self.list.get(self.index).copied();
                self.applied = true;
            }
            // Fade on the same tick as the end of the zoom once the command succeeds.
            if self.applied && (!grow || t >= self.grow_duration()) {
                if self.style == "stay" {
                    self.choosing = None
                } else {
                    self.close()
                }
            }
        }
    }
    pub fn key(&mut self, e: KeyEvent) {
        let k = e.keysym;
        if self.choosing.is_some() {
            if k == K::Escape {
                self.close()
            }
            return;
        }
        if self.settings {
            self.menu_key(e);
            return;
        }
        match k {
            K::Escape => {
                if self.peek {
                    self.set_peek(false)
                } else {
                    self.close()
                }
            }
            K::F5 => self.reload(),
            K::Left | K::Up => self.step(-1),
            K::Right | K::Down => self.step(1),
            K::Home => self.target(0),
            K::End => self.target(self.list.len() as isize - 1),
            K::Page_Up => self.step(if self.design == Design::Fan { -9 } else { -7 }),
            K::Page_Down => self.step(if self.design == Design::Fan { 9 } else { 7 }),
            K::Return | K::KP_Enter => self.choose(),
            K::space => self.set_peek(!self.peek),
            K::f | K::F => self.action(Action::Favorite),
            K::s | K::S => self.action(Action::Sort((self.sort + 1) % 3)),
            K::r | K::R => self.target(
                (self.start.elapsed().as_nanos() as usize % self.list.len().max(1)) as isize,
            ),
            K::d | K::D => self.action(Action::Design),
            K::Tab | K::ISO_Left_Tab => self.action(Action::Mode(1 - self.mode)),
            _ => {}
        }
    }
    pub fn release(&mut self, k: K) {
        if k == K::space && self.peek_at.elapsed().as_millis() >= 240 {
            self.set_peek(false)
        }
    }
    pub fn wheel(&mut self, d: f64) {
        if self.settings {
            self.menu_wheel(d);
            return;
        }
        self.wheel += d;
        if self.wheel.abs() >= 1. {
            let n = self.wheel.trunc();
            self.wheel -= n;
            self.step(n as isize)
        }
    }
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.cards.iter().rev().find(|c| c.hit(x, y)).map(|c| c.i)
    }
    pub fn pointer(&mut self, x: f32, y: f32, event: u8) {
        if self.choosing.is_some() {
            return;
        }
        let u = self.u();
        if self.settings {
            self.menu_pointer(x / u, y / u, event);
            return;
        }
        let glimpse = if !self.peek
            && (y / u - 87.).abs() < 14.
            && x >= self.pad()
            && x < self.w - self.pad()
        {
            self.list
                .get(
                    ((x - self.pad()) / (self.w - 2. * self.pad()) * self.list.len() as f32)
                        as usize,
                )
                .copied()
        } else {
            None
        };
        if self.glimpse != glimpse {
            self.glimpse = glimpse;
            self.glimpse_at = Instant::now()
        }
        if event == 1 {
            if let Some(b) = self
                .buttons
                .iter()
                .rev()
                .find(|b| b.hit((x / u) as f64, (y / u) as f64))
                && !self.peek
            {
                self.action(b.4);
                return;
            }
            self.drag_hub = self.design == Design::Fan
                && (x - self.hub[0] * self.w).hypot(y - self.hub[1] * self.h) < 60. * u;
            self.drag = Some((x, y, self.index as f32, false));
        }
        if let Some((sx, sy, old, mut moved)) = self.drag {
            if (sy / u - 87.).abs() < 16. && !self.peek {
                self.target(
                    ((x - self.pad()) / (self.w - 2. * self.pad()) * self.list.len() as f32).floor()
                        as isize,
                );
                moved = true
            } else if self.drag_hub {
                self.hub = track(x, y, self.w, self.h, u);
                moved = true;
                if event == 2 {
                    self.persist()
                }
            } else if (x - sx).hypot(y - sy) > 7. || moved {
                moved = true;
                let d = match self.design {
                    Design::Fan => (sy - y) / (110. * u),
                    Design::Deck => (sx - x) / (150. * u),
                    _ => (sx - x) / (200. * u),
                };
                let dest = (old + d).round() as isize;
                if dest != self.index as isize {
                    self.target(dest)
                }
            }
            if event == 2 {
                self.drag = None;
                if !moved {
                    if self.peek {
                        self.set_peek(false)
                    } else if let Some(i) = self.hit(x, y) {
                        if i == self.index
                            || self.last_click.is_some_and(|(j, t)| {
                                j == self.list[i] && t.elapsed().as_millis() < 320
                            })
                        {
                            if i != self.index {
                                self.target(i as isize)
                            }
                            self.last_click = None;
                            self.choose()
                        } else {
                            self.last_click = Some((self.list[i], Instant::now()));
                            self.target(i as isize)
                        }
                    } else {
                        self.action(Action::Peek)
                    }
                }
            } else {
                self.drag = Some((sx, sy, old, moved))
            }
        } else {
            let hit = self.hit(x, y);
            if hit != self.hover {
                self.hover_since = Instant::now();
                self.hover = hit
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn demo() -> App {
        let mut files = vec![];
        for j in 0..24 {
            let p = PathBuf::from(format!("test-{j}.jpg"));
            files.push(Item {
                sample: None,
                path: p.clone(),
                thumb: p,
                name: format!("{j}.jpg"),
                meta: String::new(),
                swatch_ink: [0xffffff; 5],
                swatches: [0; 5],
                color: 0,
                accent: 0,
                on_accent: 0,
                error_color: 0xffb4ab,
                state: State::Ready,
                bg: 0,
                ink: 0,
                modified: j,
            })
        }
        let mut a = App::new(
            files,
            Value::Null,
            PathBuf::new(),
            None,
            true,
            Profile::default(),
        );
        a.favorites.clear();
        a.w = 2560.;
        a.h = 1440.;
        a
    }
    fn press(a: &mut App, key: K, text: Option<&str>) {
        a.key(KeyEvent {
            time: 0,
            raw_code: 0,
            keysym: key,
            utf8: text.map(str::to_owned),
        });
    }
    fn click(a: &mut App, x: f32, y: f32) {
        let (left, top) = crate::menu::Menu::origin(a);
        let u = a.u();
        for ev in [0, 1, 2] {
            a.pointer((left as f32 + x) * u, (top as f32 + y) * u, ev);
        }
        if a.settings {
            crate::ui::panel(a);
        }
    }
    #[test]
    fn header_pixels_stay_fixed_outside_the_layout_icon() {
        let mut a = demo();
        for (w, h) in [(2560., 1440.), (1920., 1080.), (1280., 720.)] {
            a.w = w;
            a.h = h;
            let (base, buttons) = crate::ui::header(&a);
            let icon = buttons
                .iter()
                .find(|b| matches!(b.4, Action::Design))
                .unwrap();
            let scale = a.u() as f64;
            for _ in 0..3 {
                a.action(Action::Design);
                let next = crate::ui::header(&a).0;
                for (i, (old, new)) in base.data.iter().zip(next.data.iter()).enumerate() {
                    if old != new {
                        let x = (i / 4 % base.w as usize) as f64 / scale;
                        let y = (i / 4 / base.w as usize) as f64 / scale;
                        assert!(
                            (icon.0..icon.0 + icon.2).contains(&x)
                                && (icon.1..icon.1 + icon.3).contains(&y),
                            "unexpected header change at {x},{y}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn switching_layout_never_restarts_the_window() {
        let mut a = demo();
        a.start = Instant::now() - std::time::Duration::from_secs(2);
        let opened = a.start;
        let original = a.design;
        press(&mut a, K::d, None);
        assert_eq!(a.design, original.next());
        assert_eq!(a.start, opened);
        assert!(a.layout_changed.is_some());
        a.action(Action::Design);
        assert_eq!(a.start, opened);
        a.toggle_menu();
        for (j, design) in crate::menu::DESIGNS.into_iter().enumerate() {
            a.menu_action(crate::menu::Control::Look(j));
            assert_eq!(a.design, design);
            assert_eq!(a.start, opened);
            let changed = a.layout_changed;
            a.menu_action(crate::menu::Control::Look(j));
            assert_eq!(a.layout_changed, changed);
        }
    }
    #[test]
    fn independent_fade_speed_and_legacy_settings() {
        for old in [
            json!({"animationSpeed":0.5}),
            json!({"animationSpeed":0.5,"fadeSpeed":0}),
        ] {
            let mut a = App::new(vec![], old, PathBuf::new(), None, true, Profile::default());
            assert_eq!(a.fade_speed, 0.5);
            a.set_speed(2.);
            assert_eq!(a.close_duration(), 0.48);
            a.menu_action(crate::menu::Control::FadeSpeed(4));
            assert_eq!(a.close_duration(), 0.12);
            a.choosing = Some(Instant::now() - Duration::from_secs(3));
            a.applied = true;
            assert_eq!(a.close_duration(), 0.17);
        }
    }
    #[test]
    fn menu_mouse_dispatch_and_input_isolation() {
        for (w, h) in [(2560., 1440.), (1920., 1080.), (1280., 720.)] {
            let mut a = demo();
            a.w = w;
            a.h = h;
            a.target(12);
            a.buttons = crate::ui::header(&a).1;
            let gear = a
                .buttons
                .iter()
                .find(|b| matches!(b.4, Action::Settings))
                .unwrap();
            let x = (gear.0 + 15.) as f32 * a.u();
            let y = (gear.1 + 15.) as f32 * a.u();
            a.pointer(x, y, 1);
            assert!(a.settings);
            crate::ui::panel(&mut a);
            for j in 0..3 {
                click(&mut a, 90. + 138. * j as f32, 329.);
                assert_eq!(a.design, crate::menu::DESIGNS[j]);
                click(&mut a, 90. + 138. * j as f32, 437.);
                assert_eq!(a.style, crate::menu::STYLES[j]);
            }
            a.wheel(-1.);
            press(&mut a, K::Left, None);
            assert_eq!(a.style, "transition");
            for (j, speed) in crate::menu::SPEEDS.iter().enumerate() {
                click(&mut a, 64. + 82.8 * j as f32, 549.);
                assert_eq!(a.speed, *speed);
            }
            press(&mut a, K::Left, None);
            assert_eq!(a.speed, 1.5);
            press(&mut a, K::Right, None);
            assert_eq!(a.speed, 2.);
            assert_eq!(a.fade_speed, 1.);
            for (j, speed) in crate::menu::SPEEDS.iter().enumerate() {
                click(&mut a, 64. + 82.8 * j as f32, 635.);
                assert_eq!(a.fade_speed, *speed);
            }
            press(&mut a, K::Left, None);
            assert_eq!(a.fade_speed, 1.5);
            assert_eq!(a.speed, 2.);
            assert_eq!(a.index, 12);
            assert!(a.choosing.is_none());
            click(&mut a, 424., 32.);
            assert!(!a.settings && a.closing.is_none() && a.choosing.is_none());
            a.action(Action::Settings);
            click(&mut a, -20., 100.);
            assert!(!a.settings && a.choosing.is_none());
        }
    }
    #[test]
    fn menu_fields_and_validation() {
        let mut a = demo();
        a.dir = "/tmp".into();
        a.action(Action::Settings);
        crate::ui::panel(&mut a);
        press(&mut a, K::a, Some("not absolute"));
        press(&mut a, K::Return, None);
        assert!(!a.menu.error.is_empty());
        assert_eq!(a.dir, PathBuf::from("/tmp"));
        press(&mut a, K::Escape, None);
        a.action(Action::Settings);
        crate::ui::panel(&mut a);
        click(&mut a, 80., 214.);
        press(&mut a, K::a, Some("wrong"));
        press(&mut a, K::Return, None);
        assert!(!a.menu.error.is_empty());
        assert_eq!(a.command, crate::menu::DEFAULT_COMMAND);
        a.ctrl = true;
        press(&mut a, K::a, None);
        a.ctrl = false;
        press(&mut a, K::a, Some("my-picker --name 'test è' {}"));
        press(&mut a, K::Return, None);
        assert_eq!(a.command, "my-picker --name 'test è' {}");
        click(&mut a, 420., 219.);
        assert_eq!(a.command, crate::menu::DEFAULT_COMMAND);
        click(&mut a, 420., 112.);
        assert!(a.menu.browser.is_some());
        click(&mut a, 58., 472.);
        assert!(a.menu.browser.is_none());
        click(&mut a, 35., 115.);
        click(&mut a, 33., 115.);
        assert_eq!(a.menu.cursor, 0);
        press(&mut a, K::a, Some("é"));
        press(&mut a, K::BackSpace, None);
        assert_eq!(a.menu.input, "/tmp");
        press(&mut a, K::Escape, None);
        assert!(a.choosing.is_none());
    }
    #[test]
    fn same_filename_different_folders() {
        let mut a = demo();
        a.items[0].path = "/one/photo.jpg".into();
        a.items[1].path = "/two/photo.jpg".into();
        for i in &mut a.items[..2] {
            i.name = "photo.jpg".into();
        }
        a.action(Action::Favorite);
        a.action(Action::Mode(1));
        assert_eq!(a.list, vec![0]);
    }
    #[test]
    fn favorites_empty_and_restore() {
        let mut a = demo();
        a.target(8);
        a.action(Action::Favorite);
        a.action(Action::Mode(1));
        assert_eq!(a.list, vec![8]);
        a.action(Action::Favorite);
        assert!(a.item().is_none());
        a.step(1);
        a.action(Action::Mode(0));
        assert_eq!(a.list.len(), 24);
    }
    #[test]
    fn keyboard_bounds_and_sort() {
        let mut a = demo();
        a.step(-2);
        assert_eq!(a.index, 0);
        a.target(100);
        assert_eq!(a.index, 23);
        a.action(Action::Sort(2));
        assert_eq!(a.index, 0);
        assert_eq!(a.list[0], 23);
    }
    #[test]
    fn shader_hit_testing_and_action_buttons() {
        let mut a = demo();
        let (_, buttons) = crate::ui::header(&a);
        a.buttons = buttons;
        let _ = crate::ui::actions(&mut a);
        let (x, y) = crate::ui::action_pos(&a);
        a.pointer(x + 18., y + 18., 1);
        assert!(a.favorites.contains(&a.items[0].path));
        a.pointer(1280., 104., 1);
        a.pointer(2200., 104., 2);
        assert!(a.index > 15);
    }
    #[test]
    fn failed_items_cannot_be_applied() {
        let mut a = demo();
        a.items[0].state = State::Checking;
        a.action(Action::Set);
        a.tick();
        assert!(!a.applied);
        a.failed(0, "Incomplete image");
        a.action(Action::Set);
        assert!(a.choosing.is_none() && a.applying.is_none());
        let _ = crate::ui::actions(&mut a);
        assert!(a.buttons.iter().any(|b| matches!(b.4, Action::Retry)));
        assert!(!a.buttons.iter().any(|b| matches!(b.4, Action::Set)));
        a.step(1);
        a.action(Action::Set);
        assert!(a.choosing.is_some());
    }
    #[test]
    fn fade_starts_on_first_tick_after_zoom() {
        for design in crate::menu::DESIGNS {
            for speed in crate::menu::SPEEDS {
                let mut a = demo();
                a.design = design;
                a.speed = speed;
                a.action(Action::Set);
                a.tick();
                assert!(a.applied && a.closing.is_none());
                a.choosing = Some(
                    Instant::now() - Duration::from_secs_f32((a.grow_duration() + 0.001) / speed),
                );
                a.tick();
                assert!(a.closing.is_some() && a.holding());
            }
        }
    }
    #[test]
    fn no_side_effects_in_benchmark() {
        let mut a = demo();
        a.action(Action::Set);
        assert!(a.choosing.is_some());
        a.choosing = Some(Instant::now() - std::time::Duration::from_secs(4));
        a.tick();
        assert!(a.applied && a.applying.is_none());
        assert!(a.closing.is_some())
    }
}

#[cfg(test)]
mod backend_test {
    use super::*;
    #[test]
    fn noctalia_round_trip() {
        use std::{fs, os::unix::fs::PermissionsExt, process::Command, time::Duration};
        if std::env::var_os("RUN_FAN_MOCK").is_none() {
            let result = Command::new("mktemp").arg("-d").output().unwrap();
            assert!(result.status.success());
            let folder = PathBuf::from(String::from_utf8(result.stdout).unwrap().trim());
            let script = folder.join("noctalia");
            fs::write(
                &script,
                r#"#!/bin/sh
[ "$1" = msg ] || exit 1
case $2 in
    theme-mode-get) echo dark ;;
    config-get)
        if [ "$3" = wallpaper.transition_duration ]; then : > "$HOME/queried"; fi
        echo 2300.0 ;;
    wallpaper-get) [ -e "$HOME/switch" ] && exit 1; echo "$HOME/A file.jpg" ;;
    wallpaper-set) printf '%s' "$3" > "$HOME/chosen" ;;
    *) exit 2 ;;
esac
"#,
            )
            .unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
            let test = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "app::backend_test::noctalia_round_trip"])
                .env("HOME", &folder)
                .env("FAN_CACHE_DIR", folder.join(".cache-test"))
                .env("PATH", &folder)
                .env("RUN_FAN_MOCK", "1")
                .status()
                .unwrap();
            let chosen = fs::read_to_string(folder.join("chosen")).unwrap();
            assert_eq!(chosen, folder.join("A file.jpg").to_string_lossy());
            fs::remove_dir_all(&folder).unwrap();
            assert!(test.success());
            return;
        }
        let path = current().unwrap();
        assert_eq!(path, home().join("A file.jpg"));
        fs::write(&path, b"test").unwrap();
        let mut item = Item::new(path.clone()).unwrap();
        item.state = State::Ready;
        fs::write(&path, b"replaced image").unwrap();
        assert!(crate::menu::apply(item, crate::menu::DEFAULT_COMMAND).is_err());
        assert!(!home().join("chosen").exists());
        let mut item = Item::new(path).unwrap();
        item.state = State::Ready;
        crate::menu::apply(item.clone(), crate::menu::DEFAULT_COMMAND).unwrap();
        assert!(!home().join("chosen").exists());
        fs::write(home().join("switch"), b"").unwrap();
        let mut a = App::new(
            vec![item],
            json!({"wallpaperSetStyle":"stay"}),
            home(),
            None,
            false,
            Profile::default(),
        );
        a.action(Action::Set);
        for _ in 0..100 {
            a.tick();
            if a.active == Some(0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        assert_eq!(a.active, Some(0));
        assert!(a.closing.is_none());
        assert!(a.choosing.is_none());
        a.style = "grow".into();
        a.start = Instant::now() - Duration::from_secs(5);
        a.active = None;
        a.action(Action::Set);
        assert!(a.choosing.is_some());
        a.choosing = Some(Instant::now() - Duration::from_secs(4));
        for _ in 0..100 {
            a.tick();
            if a.applied {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(a.active, Some(0));
        assert!(a.holding() && a.closing.is_some());
        assert!(!home().join("queried").exists());
        use crate::menu::Control::*;
        a.closing = None;
        a.dir = home().join("missing");
        let pictures = home().join("New folder");
        fs::create_dir(&pictures).unwrap();
        fs::write(pictures.join("photo.jpg"), b"test").unwrap();
        fs::write(pictures.join("ignored.txt"), b"test").unwrap();
        a.toggle_menu();
        a.menu_action(Browse);
        let row = a.menu.dirs.iter().position(|p| p == &pictures).unwrap();
        a.menu_action(Row(row));
        a.menu_action(Use);
        assert_eq!(a.items.len(), 1);
        assert_eq!(a.dir, pictures);
        a.menu_action(Look(1));
        a.menu_action(After(2));
        a.menu_action(Speed(1));
        a.menu_action(FadeSpeed(3));
        let saved = settings("settings.json");
        assert_eq!(saved["wallpaperDir"], pictures.to_str().unwrap());
        assert_eq!(saved["wallpaperPickerDesign"], "fan");
        assert_eq!(saved["wallpaperSetStyle"], "stay");
        assert_eq!(saved["animationSpeed"], 0.75);
        let reopened = App::new(vec![], saved, home(), None, true, Profile::default());
        assert_eq!(reopened.speed, 0.75);
        assert_eq!(reopened.fade_speed, 1.5);
        // No CLI, no daemon, a user-supplied command and a path with spaces.
        fs::remove_file(home().join("noctalia")).unwrap();
        let script = home().join("set-image");
        fs::write(
            &script,
            r#"#!/bin/sh
printf '%s' "$1" > "$HOME/custom"
"#,
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        save("favorites.json", &json!({"favorites":["A file.jpg"]})).unwrap();
        let mut item = Item::new(home().join("A file.jpg")).unwrap();
        item.state = State::Ready;
        let mut local = App::new(
            vec![item.clone()],
            json!({"wallpaperDir":home(),"wallpaperSetStyle":"stay"}),
            pictures,
            None,
            false,
            Profile::detect(),
        );
        assert!(local.colors.profile.local);
        assert!(local.favorites.contains(&item.path));
        assert_eq!(settings("favorites.json")["favorites"][0], json!(item.path));
        local.action(Action::Set);
        for _ in 0..100 {
            local.tick();
            if !local.message.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(local.choosing.is_none() && local.message.contains("Settings"));
        // Auto-detect an independent X11/Wayland backend (e.g. feh) without manual config.
        let feh = home().join("feh");
        fs::write(
            &feh,
            r#"#!/bin/sh
printf '%s' "$2" > "$HOME/feh-chosen"
"#,
        )
        .unwrap();
        fs::set_permissions(&feh, fs::Permissions::from_mode(0o700)).unwrap();
        local.message.clear();
        local.active = None;
        local.action(Action::Set);
        for _ in 0..100 {
            local.tick();
            if local.active == Some(0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(local.active, Some(0));
        assert_eq!(
            fs::read_to_string(home().join("feh-chosen")).unwrap(),
            item.path.to_string_lossy()
        );
        fs::remove_file(&feh).unwrap();
        assert!(
            crate::menu::apply(item.clone(), "missing-tool {}")
                .unwrap_err()
                .to_string()
                .contains("missing-tool")
        );
        local.command = "set-image {}".into();
        local.active = None;
        local.action(Action::Set);
        for _ in 0..100 {
            local.tick();
            if local.active == Some(0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(local.active, Some(0));
        assert_eq!(
            fs::read_to_string(home().join("custom")).unwrap(),
            item.path.to_string_lossy()
        );
    }
}
