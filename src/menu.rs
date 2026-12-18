use crate::{
    app::App,
    layout::Design,
    library::{self, Item},
    palette::{Profile, State},
};
use anyhow::{Context, Result, ensure};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym as K};
use std::{path::PathBuf, process::Command};

pub const DEFAULT_COMMAND: &str = crate::backend::AUTO_COMMAND;
pub const DESIGNS: [Design; 3] = [Design::Deck, Design::Fan, Design::Carousel];
pub const STYLES: [&str; 3] = ["grow", "transition", "stay"];
pub const WIDTH: f64 = 460.;
pub const SPEEDS: [f32; 5] = [0.5, 0.75, 1., 1.5, 2.];
pub const HEIGHT: f64 = 682.;
pub const ROWS: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Close,
    Folder,
    Browse,
    CommandField,
    Reset,
    Look(usize),
    After(usize),
    Speed(usize),
    FadeSpeed(usize),
    Parent,
    Row(usize),
    Use,
    Cancel,
}
use Control::*;

#[derive(Default)]
pub struct Menu {
    pub focus: Option<Control>,
    pub hover: Option<Control>,
    pub input: String,
    pub cursor: usize,
    pub text_origin: f64,
    pub selected: bool,
    pub error: String,
    pub browser: Option<PathBuf>,
    pub dirs: Vec<PathBuf>,
    pub offset: usize,
    pub dirty: bool,
    pub hits: Vec<(Control, [f64; 4])>,
}
impl Menu {
    pub fn origin(a: &App) -> (f64, f64) {
        let w = (a.w / a.u()) as f64;
        (w - WIDTH - (a.pad() / a.u() - 40.).max(12.) as f64, 66.)
    }
    fn enter(&mut self, dir: PathBuf) {
        match std::fs::read_dir(&dir) {
            Ok(entries) => {
                self.dirs = entries
                    .flatten()
                    .filter(|e| {
                        !e.file_name().to_string_lossy().starts_with('.') && e.path().is_dir()
                    })
                    .map(|e| e.path())
                    .collect();
                self.dirs.sort_by_cached_key(|d| {
                    d.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase()
                });
                self.offset = 0;
                self.browser = Some(dir);
                self.focus = None;
                self.hover = None;
                self.error.clear();
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    fn insert(&mut self, text: &str) {
        if text.chars().any(char::is_control) || text.len() > 4096 {
            return;
        }
        if self.selected {
            self.input.clear();
            self.cursor = 0;
            self.selected = false;
        }
        if self.input.len() + text.len() <= 4096 {
            self.input.insert_str(self.cursor, text);
            self.cursor += text.len();
        }
    }
    fn edit(&mut self, e: KeyEvent, ctrl: bool) {
        let prev = self.input[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.cursor
            + self.input[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        self.error.clear();
        match e.keysym {
            K::a | K::A if ctrl => {
                self.selected = true;
                self.cursor = self.input.len();
                return;
            }
            K::c | K::C | K::x | K::X if ctrl && self.selected => {
                match crate::backend::copy_clipboard(&self.input) {
                    Ok(()) => {
                        if matches!(e.keysym, K::x | K::X) {
                            self.insert("")
                        }
                    }
                    Err(e) => self.error = e.to_string(),
                }
                return;
            }
            K::v | K::V if ctrl => match crate::backend::paste_clipboard() {
                Ok(text) => self.insert(&text),
                Err(e) => self.error = e.to_string(),
            },
            K::BackSpace | K::Delete if self.selected => self.insert(""),
            K::BackSpace => {
                self.input.replace_range(prev..self.cursor, "");
                self.cursor = prev;
            }
            K::Delete => self.input.replace_range(self.cursor..next, ""),
            K::Home => self.cursor = 0,
            K::End => self.cursor = self.input.len(),
            K::Left => self.cursor = if self.selected { 0 } else { prev },
            K::Right => {
                self.cursor = if self.selected {
                    self.input.len()
                } else {
                    next
                }
            }
            _ => {
                if !ctrl && let Some(s) = e.utf8 {
                    self.insert(&s);
                    return;
                } else {
                    return;
                }
            }
        }
        self.selected = false;
    }
}

fn argv(command: &str) -> Result<Vec<String>> {
    if command == DEFAULT_COMMAND {
        return Ok(Vec::new());
    }
    let args = shlex::split(command).context("Unclosed quote")?;
    ensure!(
        !args.is_empty()
            && !args[0].is_empty()
            && args[0] != "{}"
            && args.iter().filter(|s| *s == "{}").count() == 1,
        "Use 'auto' or one separate {{}} argument for the file"
    );
    Ok(args)
}
pub fn apply(i: Item, command: &str) -> Result<()> {
    ensure!(i.state == State::Ready, "Wallpaper not verified");
    ensure!(i.unchanged(), "File changed or missing · F5 reload");
    if command.is_empty() || command == DEFAULT_COMMAND {
        return crate::backend::apply_auto(&i.path);
    }
    if command == "noctalia msg wallpaper-set {}" && library::current().as_ref() == Some(&i.path) {
        return Ok(());
    }
    let args = argv(command)?;
    let mut cmd = Command::new(&args[0]);
    for arg in &args[1..] {
        if arg == "{}" {
            cmd.arg(&i.path);
        } else {
            cmd.arg(arg);
        }
    }
    let status = cmd
        .status()
        .map_err(|e| anyhow::anyhow!("Cannot start {} · {e} · check Settings and PATH", args[0]))?;
    ensure!(
        status.success(),
        "{} failed ({status}) · check command and service",
        args[0]
    );
    crate::backend::record_current(&i.path);
    Ok(())
}

impl App {
    pub fn toggle_menu(&mut self) {
        self.settings = !self.settings;
        self.menu = Menu::default();
        self.drag = None;
        self.hover = None;
        self.glimpse = None;
        self.set_peek(false);
        self.dirty = true;
        if self.settings {
            self.menu_action(Folder);
        }
    }
    fn use_dir(&mut self, dir: PathBuf) -> Result<()> {
        ensure!(dir.is_absolute(), "Enter an absolute path or ~/Pictures");
        let profile = Profile::detect();
        let items = library::scan(&dir, &profile).context("Cannot open this folder")?;
        let current = library::current();
        self.active = items.iter().position(|i| Some(&i.path) == current.as_ref());
        self.list.clear();
        self.index = 0;
        self.mode = 0;
        self.items = items;
        self.dir = dir;
        self.generation += 1;
        self.changed_labels.clear();
        self.colors = crate::palette::Queue::new(profile);
        self.rebuild();
        self.persist();
        Ok(())
    }
    fn commit_input(&mut self) -> bool {
        let res = match self.menu.focus {
            Some(Folder) => {
                let dir = if let Some(rest) = self.menu.input.strip_prefix("~/") {
                    library::home().join(rest)
                } else {
                    PathBuf::from(&self.menu.input)
                };
                if dir == self.dir {
                    Ok(())
                } else {
                    self.use_dir(dir)
                }
            }
            Some(CommandField) => {
                let command = self.menu.input.trim().to_owned();
                argv(&command).map(|_| {
                    if command != self.command {
                        self.command = command;
                        self.persist();
                    }
                })
            }
            _ => Ok(()),
        };
        if let Err(e) = res {
            self.menu.error = e.to_string();
            return false;
        }
        self.menu.error.clear();
        self.menu.focus = None;
        self.menu.selected = false;
        true
    }
    pub fn menu_action(&mut self, c: Control) {
        self.menu.dirty = true;
        if c == Close {
            self.toggle_menu();
            return;
        }
        if c == Cancel {
            self.menu = Menu {
                dirty: true,
                ..Default::default()
            };
            return;
        }
        if c == Browse {
            self.menu.enter(if self.dir.is_dir() {
                self.dir.clone()
            } else {
                library::home()
            });
            return;
        }
        if c == Reset {
            self.command = DEFAULT_COMMAND.into();
            self.menu.focus = None;
            self.menu.error.clear();
            self.persist();
            return;
        }
        if let Some(dir) = self.menu.browser.clone() {
            match c {
                Parent => {
                    if let Some(p) = dir.parent() {
                        self.menu.enter(p.to_owned());
                    }
                }
                Row(j) => {
                    if let Some(p) = self.menu.dirs.get(self.menu.offset + j) {
                        self.menu.enter(p.clone())
                    }
                }
                Use => match self.use_dir(dir) {
                    Ok(()) => {
                        self.menu = Menu {
                            dirty: true,
                            ..Default::default()
                        }
                    }
                    Err(e) => self.menu.error = e.to_string(),
                },
                _ => {}
            }
            return;
        }
        if self.menu.focus != Some(c) && !self.commit_input() {
            return;
        }
        self.menu.focus = Some(c);
        match c {
            Folder | CommandField => {
                self.menu.input = if c == Folder {
                    self.dir.to_string_lossy().into_owned()
                } else {
                    self.command.clone()
                };
                self.menu.cursor = self.menu.input.len();
                self.menu.selected = true;
            }
            Look(n) => self.set_design(DESIGNS[n]),
            FadeSpeed(n) => {
                self.fade_speed = SPEEDS[n];
                self.persist();
            }
            Speed(n) => {
                self.set_speed(SPEEDS[n]);
                self.persist();
            }
            After(n) => {
                self.style = STYLES[n].into();
                self.persist();
            }
            _ => {}
        }
    }
    pub fn menu_pointer(&mut self, x: f32, y: f32, event: u8) {
        let (left, top) = Menu::origin(self);
        let (x, y) = (x as f64 - left, y as f64 - top);
        let hit = self
            .menu
            .hits
            .iter()
            .find(|(_, [l, t, w, h])| x >= *l && x < l + w && y >= *t && y < t + h)
            .map(|(c, _)| *c);
        if self.menu.hover != hit {
            self.menu.hover = hit;
            self.menu.dirty = true;
        }
        if event == 1 {
            if let Some(c) = hit {
                if matches!(c, Folder | CommandField) && self.menu.focus == Some(c) {
                    self.menu.cursor = crate::ui::cursor_at(
                        &self.menu.input,
                        x - self.menu.text_origin,
                        c == CommandField,
                        self.u() as f64,
                    );
                    self.menu.selected = false;
                    self.menu.dirty = true;
                } else {
                    self.menu_action(c)
                }
            } else if !(0. ..WIDTH).contains(&x) || !(0. ..HEIGHT).contains(&y) {
                self.toggle_menu();
            } else {
                self.commit_input();
                self.menu.dirty = true;
            }
        }
    }
    pub fn menu_wheel(&mut self, d: f64) {
        if self.menu.browser.is_some() && d != 0. {
            self.menu.offset = self
                .menu
                .offset
                .saturating_add_signed(d.signum() as isize)
                .min(self.menu.dirs.len().saturating_sub(ROWS));
            self.menu.dirty = true;
        }
    }
    pub fn menu_key(&mut self, e: KeyEvent) {
        self.menu.dirty = true;
        let k = e.keysym;
        if k == K::Escape {
            if self.menu.browser.is_some() {
                self.menu_action(Cancel)
            } else {
                self.toggle_menu();
            }
            return;
        }
        if k == K::Tab || k == K::ISO_Left_Tab {
            let old = self.menu.focus;
            if !self.commit_input() {
                return;
            }
            let n = self.menu.hits.len();
            if n == 0 {
                return;
            }
            let i = self
                .menu
                .hits
                .iter()
                .position(|(c, _)| Some(*c) == old)
                .unwrap_or(0);
            let c = self.menu.hits[(i + if k == K::Tab { 1 } else { n - 1 }) % n].0;
            if matches!(c, Folder | CommandField) {
                self.menu_action(c)
            } else {
                self.menu.focus = Some(c);
            }
            return;
        }
        if matches!(k, K::Return | K::KP_Enter) {
            match self.menu.focus {
                Some(Folder | CommandField) => {
                    self.commit_input();
                }
                Some(c) => self.menu_action(c),
                None => {}
            }
            return;
        }
        if let Some(Folder | CommandField) = self.menu.focus {
            self.menu.edit(e, self.ctrl);
            return;
        }
        if self.menu.browser.is_some() {
            match k {
                K::Up | K::Down if !self.menu.dirs.is_empty() => {
                    let index = match self.menu.focus {
                        Some(Row(n)) => (self.menu.offset + n)
                            .saturating_add_signed(if k == K::Up { -1 } else { 1 }),
                        _ => self.menu.offset,
                    }
                    .min(self.menu.dirs.len() - 1);
                    self.menu.offset = self
                        .menu
                        .offset
                        .min(index)
                        .max((index + 1).saturating_sub(ROWS));
                    self.menu.focus = Some(Row(index - self.menu.offset));
                }
                K::BackSpace => self.menu_action(Parent),
                _ => {}
            }
        } else if matches!(k, K::Left | K::Right) {
            let delta = if k == K::Left { 2 } else { 1 };
            match self.menu.focus {
                Some(Look(n)) => self.menu_action(Look((n + delta) % 3)),
                Some(After(n)) => self.menu_action(After((n + delta) % 3)),
                Some(Speed(n) | FadeSpeed(n)) => {
                    let next = if k == K::Left {
                        n.saturating_sub(1)
                    } else {
                        (n + 1).min(SPEEDS.len() - 1)
                    };
                    self.menu_action(if matches!(self.menu.focus, Some(FadeSpeed(_))) {
                        FadeSpeed(next)
                    } else {
                        Speed(next)
                    });
                }
                _ => {}
            }
        }
    }
}
