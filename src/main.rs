mod app;
mod backend;
mod decode;
mod gpu;
mod layout;
mod library;
mod menu;
mod palette;
mod render;
mod ui;
mod window;
mod x11;

use anyhow::{Context, Result};
use library::*;
use std::{
    collections::HashSet,
    env, fs,
    os::{
        fd::{AsFd, AsRawFd},
        unix::net::UnixDatagram,
    },
    path::PathBuf,
    time::Instant,
};
use wayland_client::{Connection, globals::registry_queue_init};

struct Socket(PathBuf);
impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct BenchLog {
    launched: Instant,
    bench: bool,
    trace: bool,
    first: bool,
    loaded: bool,
    preview: bool,
    capture: Option<String>,
}

impl BenchLog {
    fn new(launched: Instant, bench: bool, trace: bool) -> Self {
        Self {
            launched,
            bench,
            trace,
            first: true,
            loaded: false,
            preview: false,
            capture: env::var("FAN_CAPTURE").ok().filter(|_| bench),
        }
    }

    fn record_frame(
        &mut self,
        a: &app::App,
        renderer: &render::Renderer,
        w: i32,
        h: i32,
        offset: f32,
        opacity: f32,
    ) {
        if !self.bench {
            return;
        }
        let us = self.launched.elapsed().as_micros();
        eprintln!("frame {us}");
        if self.trace {
            eprintln!("bar {us} {offset} {opacity}");
            if a.design == layout::Design::Fan
                && let Some(start) = a.choosing
                && let Some(card) = a.cards.iter().find(|c| c.i == a.index)
            {
                eprintln!(
                    "fan {} {} {}",
                    start.elapsed().as_micros(),
                    card.fan[3],
                    a.holding()
                );
            }
        }
        if self.first {
            eprintln!("buffer {w} {h}");
            if let Some(i) = a.item() {
                eprintln!("initial {:?} #{:06x}", i.state, i.accent);
            }
            eprintln!("first {us} {} {} {}", a.list.len(), a.index, a.cards.len());
            self.first = false;
        }
        if !self.loaded && renderer.loaded {
            eprintln!("cards {us}");
            self.loaded = true;
        }
        if !self.preview && renderer.preview {
            eprintln!("preview {us}");
            self.preview = true;
        }
    }
}

fn handle_ipc(ipc: &UnixDatagram, app: &mut app::App, blog: &BenchLog) -> bool {
    let mut got = false;
    let mut buf = [0; 64];
    while let Ok(n) = ipc.recv(&mut buf) {
        match &buf[..n] {
            b"toggle" | b"close" | b"preview" => app.close(),
            b"favorite" if blog.bench => app.action(ui::Action::Favorite),
            b"favorites" if blog.bench => app.action(ui::Action::Mode(1)),
            b"local" if blog.bench => app.action(ui::Action::Mode(0)),
            b"sort" if blog.bench => app.action(ui::Action::Sort((app.sort + 1) % 3)),
            b"grow" if blog.bench => app.action(ui::Action::Set),
            b"reload" if blog.bench => app.reload(),
            b"step" if blog.bench => app.step(1),
            b"design" if blog.bench => {
                app.action(ui::Action::Design);
                if blog.trace {
                    eprintln!(
                        "switch {} {}",
                        blog.launched.elapsed().as_micros(),
                        app.design.name()
                    );
                }
            }
            b"peek" if blog.bench => app.action(ui::Action::Peek),
            b"settings" if blog.bench => app.action(ui::Action::Settings),
            _ => {}
        }
        got = true;
    }
    got
}

fn initial_jobs(a: &app::App) -> (HashSet<Key>, Vec<(Key, Item)>) {
    let mut loading = HashSet::new();
    let mut jobs = vec![];
    for offset in (0..=7).rev() {
        for j in [a.index.checked_sub(offset), Some(a.index + offset)]
            .into_iter()
            .flatten()
        {
            if let Some(&id) = a.list.get(j)
                && !a.items[id].state.invalid()
                && loading.insert((id, false))
            {
                jobs.push(((id, false), a.items[id].clone()))
            }
        }
    }
    if let Some(&id) = a.list.get(a.index)
        && !a.items[id].state.invalid()
    {
        loading.insert((id, true));
        jobs.push(((id, true), a.items[id].clone()))
    }
    (loading, jobs)
}

fn should_animate(
    a: &app::App,
    renderer: &render::Renderer,
    last_input: Instant,
    capturing: bool,
) -> bool {
    capturing
        || a.animated(a.start) < 0.80
        || a.deal() < 1.
        || a.animated(a.moved) < 0.73
        || last_input.elapsed().as_millis() < 400
        || a.animated(last_input) < 0.4
        || a.choosing.is_some()
        || a.closing.is_some()
        || renderer.busy(a)
}

fn run_wayland(
    conn: Connection,
    egl_display: khronos_egl::Display,
    app: app::App,
    ipc: &UnixDatagram,
    mut blog: BenchLog,
    force_xdg: bool,
) -> Result<()> {
    let (globals, mut queue) = registry_queue_init::<window::Window>(&conn)?;
    let qh = queue.handle();
    let mut win = window::Window::create(&globals, &qh, app, blog.bench, force_xdg)?;
    while !win.ready && !win.exit {
        queue.blocking_dispatch(&mut win)?;
    }
    if win.exit {
        return Ok(());
    }
    let (mut w, mut h) = (win.app.w as i32, win.app.h as i32);
    win.app.hub = layout::track(
        win.app.hub[0] * win.app.w,
        win.app.hub[1] * win.app.h,
        win.app.w,
        win.app.h,
        win.app.u(),
    );

    // Decode centre and neighbours while EGL and the shaders initialise.
    let (loading, jobs) = initial_jobs(&win.app);
    let pool = Pool::new(w, h, &jobs);
    pool.push(jobs);
    let gpu = gpu::Gpu::new_wayland(egl_display, win.wl_surface(), w, h)?;
    let mut renderer = render::Renderer::new(gpu, &win.app, pool, loading);
    let mut last_input = Instant::now();
    win.app.start = last_input;

    loop {
        let scheduled = win.redraw;
        win.redraw = false;
        queue.dispatch_pending(&mut win)?;
        if handle_ipc(ipc, &mut win.app, &blog) {
            win.redraw = true;
        }
        if win.exit
            || win
                .app
                .closing
                // A compositor may stop issuing frame callbacks on a hidden output.
                .is_some_and(|t| t.elapsed().as_secs_f32() > win.app.close_duration() + 0.1)
            || blog.bench && blog.launched.elapsed().as_secs() > 25
        {
            break;
        }
        if win.redraw {
            last_input = Instant::now();
        }
        win.redraw |= scheduled;
        let a = &mut win.app;
        if (w, h) != (a.w as i32, a.h as i32) {
            (w, h) = (a.w as i32, a.h as i32);
            renderer.gpu.resize(w, h);
            a.generation += 1;
            a.hub = layout::track(a.hub[0] * a.w, a.hub[1] * a.h, a.w, a.h, a.u());
            if blog.bench {
                eprintln!("resize {w} {h}");
            }
        }
        a.tick();
        let update = renderer.update(a);
        let animate = should_animate(a, &renderer, last_input, blog.capture.is_some());
        win.redraw |= update || animate;
        if win.ready && win.redraw {
            let close = a.close_opacity();
            let (offset, opacity) = renderer.draw(a, close);
            if blog.trace
                && let Some(at) = a.closing
            {
                let alpha = renderer.gpu.sample_alpha(w / 2, h / 2);
                eprintln!("fade {} {alpha}", at.elapsed().as_micros());
            }
            if blog.capture.is_some() && a.start.elapsed().as_millis() > 980 {
                renderer.gpu.capture(w, h, &blog.capture.take().unwrap())?;
            }
            let surf = win.surface.wl_surface();
            surf.frame(&qh, surf.clone());
            renderer.gpu.swap()?;
            if close == 0. {
                conn.flush()?;
                break;
            }
            win.ready = false;
            win.redraw = false;
            blog.record_frame(a, &renderer, w, h, offset, opacity);
        }
        conn.flush()?;
        let Some(read) = queue.prepare_read() else {
            continue;
        };
        let mut fds = [conn.as_fd().as_raw_fd(), ipc.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        let timeout = if animate {
            12
        } else if a.colors.running > 0 {
            24
        } else if blog.bench {
            100
        } else {
            500
        };
        // Poll both the Wayland queue and our per-user control socket.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if n > 0 && fds[0].revents != 0 {
            if let Err(e) = read.read() {
                match e {
                    wayland_client::backend::WaylandError::Io(ref io)
                        if io.kind() == std::io::ErrorKind::WouldBlock => {}
                    _ => return Err(e.into()),
                }
            }
        } else {
            drop(read);
        }
    }
    Ok(())
}

fn run_x11(app: app::App, ipc: &UnixDatagram, mut blog: BenchLog) -> Result<()> {
    let mut win = x11::X11Window::create(app, blog.bench)?;
    let (mut w, mut h) = (win.app.w as i32, win.app.h as i32);
    win.app.hub = layout::track(
        win.app.hub[0] * win.app.w,
        win.app.hub[1] * win.app.h,
        win.app.w,
        win.app.h,
        win.app.u(),
    );

    let (loading, jobs) = initial_jobs(&win.app);
    let pool = Pool::new(w, h, &jobs);
    pool.push(jobs);
    let gpu = gpu::Gpu::new_x11(win.display_ptr(), win.window_id(), win.visual_id(), w, h)?;
    let mut renderer = render::Renderer::new(gpu, &win.app, pool, loading);
    let x11_fd = win.fd();
    let mut last_input = Instant::now();
    win.app.start = last_input;

    loop {
        let scheduled = win.redraw;
        win.redraw = false;
        win.dispatch();
        if handle_ipc(ipc, &mut win.app, &blog) {
            win.redraw = true;
        }
        if win.exit
            || win
                .app
                .closing
                .is_some_and(|t| t.elapsed().as_secs_f32() > win.app.close_duration() + 0.1)
            || blog.bench && blog.launched.elapsed().as_secs() > 25
        {
            break;
        }
        if win.redraw {
            last_input = Instant::now();
        }
        win.redraw |= scheduled;
        let a = &mut win.app;
        if (w, h) != (a.w as i32, a.h as i32) {
            (w, h) = (a.w as i32, a.h as i32);
            renderer.gpu.resize(w, h);
            a.generation += 1;
            a.hub = layout::track(a.hub[0] * a.w, a.hub[1] * a.h, a.w, a.h, a.u());
            if blog.bench {
                eprintln!("resize {w} {h}");
            }
        }
        a.tick();
        let update = renderer.update(a);
        let animate = should_animate(a, &renderer, last_input, blog.capture.is_some());
        win.redraw |= update || animate;
        if win.redraw {
            let close = win.app.close_opacity();
            let (offset, opacity) = renderer.draw(&mut win.app, close);
            if blog.trace
                && let Some(at) = win.app.closing
            {
                let alpha = renderer.gpu.sample_alpha(w / 2, h / 2);
                eprintln!("fade {} {alpha}", at.elapsed().as_micros());
            }
            if blog.capture.is_some() && win.app.start.elapsed().as_millis() > 980 {
                renderer.gpu.capture(w, h, &blog.capture.take().unwrap())?;
            }
            renderer.gpu.swap()?;
            win.flush();
            if close == 0. {
                break;
            }
            win.redraw = false;
            blog.record_frame(&win.app, &renderer, w, h, offset, opacity);
        }
        let mut fds = [x11_fd, ipc.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        let timeout = if animate {
            8
        } else if win.app.colors.running > 0 {
            24
        } else if blog.bench {
            100
        } else {
            500
        };
        unsafe {
            libc::poll(fds.as_mut_ptr(), 2, timeout);
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let launched = Instant::now();
    // Keep thumbnails and test captures private.
    unsafe {
        libc::umask(0o077);
    }
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 262144);
    }
    let arg = env::args().nth(1).unwrap_or_else(|| "toggle".into());
    let bench = arg == "bench";
    let trace = bench && env::var_os("FAN_TRACE_LAYOUT").is_some();
    let dry_run = bench || arg == "preview";
    if arg == "--version" {
        println!("wallpaper-fan-rs {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if arg == "--help" {
        println!("wallpaper-fan-rs [toggle|close|current|prepare|preview|bench]");
        return Ok(());
    }
    if arg == "current" {
        if let Some(p) = current() {
            println!("{}", p.display())
        }
        return Ok(());
    }
    anyhow::ensure!(
        matches!(
            arg.as_str(),
            "toggle" | "close" | "prepare" | "preview" | "bench"
        ),
        "unknown command"
    );
    let sockpath = if arg == "prepare" {
        PathBuf::new()
    } else {
        backend::runtime_dir()?
    }
    .join(if bench {
        "wallpaper-fan-rs-test.sock"
    } else if arg == "preview" {
        "wallpaper-fan-rs-preview.sock"
    } else {
        "wallpaper-fan-rs.sock"
    });
    if arg != "prepare" && sockpath.exists() {
        match UnixDatagram::unbound()?.send_to(arg.as_bytes(), &sockpath) {
            Ok(_) => {
                anyhow::ensure!(!bench, "benchmark already running");
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                fs::remove_file(&sockpath)?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    if arg == "close" {
        return Ok(());
    }
    anyhow::ensure!(
        env::var_os("HOME").is_some(),
        "Missing HOME for settings and cache"
    );
    let cfg = settings("settings.json");
    let active = std::sync::OnceLock::new();
    let dir = env::var_os("FAN_DIR")
        .map(PathBuf::from)
        .or_else(|| cfg["wallpaperDir"].as_str().map(expand_dir))
        .or_else(|| {
            active
                .get_or_init(current)
                .as_ref()
                .and_then(|path| path.parent().map(PathBuf::from))
                .filter(|dir| dir.is_dir())
        })
        .unwrap_or_else(|| home().join("Pictures"));
    if arg == "prepare" {
        let profile = palette::Profile::detect();
        let items = scan(&dir, &profile)?;
        // A slow panorama must not stall the other workers at a chunk boundary.
        let queue = std::sync::Mutex::new(items.iter());
        let failed = std::thread::scope(|s| {
            let workers = std::thread::available_parallelism()
                .map_or(2, usize::from)
                .min(4);
            let jobs: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let mut errors = 0;
                        loop {
                            let next = queue.lock().unwrap().next();
                            let Some(i) = next else { break };
                            let mut item = i.clone();
                            if item.state.pending() {
                                profile.inspect(&mut item);
                            }
                            if item.state != palette::State::Ready {
                                eprintln!("{}: {:?}", item.name, item.state);
                                errors += 1;
                            } else if !(profile.local && i.state.pending())
                                && let Err(e) = item.prepare()
                            {
                                eprintln!("{e:#}");
                                errors += 1;
                            }
                        }
                        errors
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap()).sum::<usize>()
        });
        println!("{} ready, {} errors", items.len() - failed, failed);
        anyhow::ensure!(failed == 0, "some images failed");
        return Ok(());
    }

    let ipc = UnixDatagram::bind(&sockpath)?;
    let _guard = Socket(sockpath);
    ipc.set_nonblocking(true)?;
    let now = std::thread::spawn(move || active.into_inner().unwrap_or_else(current));
    let files = std::thread::spawn({
        let d = dir.clone();
        move || {
            let profile = palette::Profile::detect();
            let detected = backend::detect_with_noctalia(!profile.local).map(|b| b.name());
            (scan(&d, &profile), profile, detected)
        }
    });
    // Load the display driver on the render thread while the filesystem and
    // Noctalia workers are still running. No GL context crosses threads.
    let forced = env::var("FAN_BACKEND").ok();
    let wayland = connect_wayland(forced.as_deref())?
        .map(|conn| gpu::Gpu::init_wayland(&conn).map(|display| (conn, display)))
        .transpose()?;
    ui::fonts();
    let (items, profile, detected) = files.join().unwrap();
    let (items, folder_error) = match items {
        Ok(items) => (items, false),
        Err(e) if std::fs::read_dir(&dir).is_err() => {
            eprintln!("{e:#}");
            (Vec::new(), true)
        }
        Err(e) => return Err(e),
    };
    let mut app = app::App::new(items, cfg, dir, now.join().unwrap(), dry_run, profile);
    app.detected_backend = detected;
    if folder_error {
        app.toggle_menu();
        app.menu.error = "Cannot open this folder. Choose another folder.".into();
    }
    if dry_run {
        match env::var("FAN_DESIGN").as_deref() {
            Ok("carousel") => app.design = layout::Design::Carousel,
            Ok("deck") => app.design = layout::Design::Deck,
            Ok("fan") => app.design = layout::Design::Fan,
            _ => {}
        }
        if let Ok(v) = env::var("FAN_INDEX")
            && let Ok(j) = v.parse()
        {
            app.target(j)
        }
    }

    let blog = BenchLog::new(launched, bench, trace);
    if let Some((conn, display)) = wayland {
        run_wayland(
            conn,
            display,
            app,
            &ipc,
            blog,
            forced.as_deref() == Some("wayland-xdg"),
        )
    } else {
        run_x11(app, &ipc, blog)
    }
}

fn connect_wayland(forced: Option<&str>) -> Result<Option<Connection>> {
    if forced == Some("x11") {
        return Ok(None);
    }
    let explicit = matches!(forced, Some("wayland" | "wayland-xdg"));
    let x11 = env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
    if explicit || env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        match Connection::connect_to_env() {
            Ok(conn) => return Ok(Some(conn)),
            Err(e) if x11 && !explicit => {
                eprintln!("Wayland unavailable ({e}), falling back to X11")
            }
            Err(e) => return Err(e).context("Cannot connect to Wayland · check WAYLAND_DISPLAY"),
        }
    }
    anyhow::ensure!(
        x11,
        "No display server found · set WAYLAND_DISPLAY or DISPLAY"
    );
    Ok(None)
}
