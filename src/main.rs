mod app;
mod gpu;
mod layout;
mod library;
mod menu;
mod palette;
mod render;
mod ui;
mod window;
use anyhow::{Context, Result};
use library::*;
use smithay_client_toolkit::shell::WaylandSurface;
use std::{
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
    let sockpath = PathBuf::from(if arg == "prepare" {
        String::new()
    } else {
        env::var("XDG_RUNTIME_DIR").context("Missing XDG_RUNTIME_DIR · run in a Wayland session")?
    })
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
    let dir = env::var_os("FAN_DIR")
        .map(PathBuf::from)
        .or_else(|| cfg["wallpaperDir"].as_str().map(expand_dir))
        .or_else(|| {
            current()
                .and_then(|path| path.parent().map(PathBuf::from))
                .filter(|dir| dir.is_dir())
        })
        .unwrap_or_else(|| home().join("Pictures"));
    if arg == "prepare" {
        let profile = palette::Profile::detect();
        let items = scan(&dir, &profile)?;
        let mut failed = 0;
        for slice in items.chunks(4) {
            std::thread::scope(|s| {
                let jobs: Vec<_> = slice
                    .iter()
                    .map(|i| {
                        s.spawn(|| {
                            let mut item = i.clone();
                            if item.state.pending() {
                                profile.inspect(&mut item);
                            }
                            anyhow::ensure!(
                                item.state == palette::State::Ready,
                                "{}: {:?}",
                                item.name,
                                item.state
                            );
                            item.prepare()
                        })
                    })
                    .collect();
                for j in jobs {
                    if let Err(e) = j.join().unwrap() {
                        failed += 1;
                        eprintln!("{e:#}")
                    }
                }
            });
        }
        println!("{} ready, {} errors", items.len() - failed, failed);
        anyhow::ensure!(failed == 0, "some images failed");
        return Ok(());
    }
    let ipc = UnixDatagram::bind(&sockpath)?;
    let _guard = Socket(sockpath);
    ipc.set_nonblocking(true)?;
    let now = std::thread::spawn(current);
    let files = std::thread::spawn({
        let d = dir.clone();
        move || {
            let profile = palette::Profile::detect();
            (scan(&d, &profile), profile)
        }
    });
    let conn = Connection::connect_to_env()
        .context("Cannot connect to Wayland · check WAYLAND_DISPLAY and the compositor")?;
    let (globals, mut queue) = registry_queue_init::<window::Window>(&conn)?;
    let qh = queue.handle();
    ui::fonts();
    let (items, profile) = files.join().unwrap();
    let (items, folder_error) = match items {
        Ok(items) => (items, false),
        Err(e) if std::fs::read_dir(&dir).is_err() => {
            eprintln!("{e:#}");
            (Vec::new(), true)
        }
        Err(e) => return Err(e),
    };
    let mut app = app::App::new(items, cfg, dir, now.join().unwrap(), dry_run, profile);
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
    let mut win = window::Window::create(&globals, &qh, app, bench)?;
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
    let mut loading = std::collections::HashSet::new();
    let mut jobs = vec![];
    let a = &win.app;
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
    let pool = Pool::new(w, h, &jobs);
    pool.push(jobs);
    let gpu = gpu::Gpu::new(&conn, win.layer.wl_surface(), w, h)?;
    let mut renderer = render::Renderer::new(gpu, &win.app, pool, loading);
    let mut first = true;
    let mut loaded = false;
    let mut preview = false;
    let mut capture = env::var("FAN_CAPTURE").ok().filter(|_| bench);
    let mut last_input = Instant::now();
    win.app.start = last_input;
    loop {
        let scheduled = win.redraw;
        win.redraw = false;
        queue.dispatch_pending(&mut win)?;
        let mut buf = [0; 64];
        while let Ok(n) = ipc.recv(&mut buf) {
            match &buf[..n] {
                b"toggle" | b"close" | b"preview" => win.app.close(),
                b"favorite" if bench => win.app.action(ui::Action::Favorite),
                b"favorites" if bench => win.app.action(ui::Action::Mode(1)),
                b"local" if bench => win.app.action(ui::Action::Mode(0)),
                b"sort" if bench => win.app.action(ui::Action::Sort((win.app.sort + 1) % 3)),
                b"grow" if bench => win.app.action(ui::Action::Set),
                b"reload" if bench => win.app.reload(),
                b"step" if bench => win.app.step(1),
                b"design" if bench => {
                    win.app.action(ui::Action::Design);
                    if trace {
                        eprintln!(
                            "switch {} {}",
                            launched.elapsed().as_micros(),
                            win.app.design.name()
                        );
                    }
                }
                b"peek" if bench => win.app.action(ui::Action::Peek),
                b"settings" if bench => win.app.action(ui::Action::Settings),
                _ => {}
            }
            win.redraw = true;
        }
        if win.exit
            || win
                .app
                .closing
                // A compositor may stop issuing frame callbacks on a hidden output.
                .is_some_and(|t| t.elapsed().as_secs_f32() > win.app.close_duration() + 0.1)
            || bench && launched.elapsed().as_secs() > 25
        {
            break;
        }
        if win.redraw {
            last_input = Instant::now()
        }
        win.redraw |= scheduled;
        let a = &mut win.app;
        if (w, h) != (a.w as i32, a.h as i32) {
            (w, h) = (a.w as i32, a.h as i32);
            renderer.gpu.resize(w, h);
            a.generation += 1;
            a.hub = layout::track(a.hub[0] * a.w, a.hub[1] * a.h, a.w, a.h, a.u());
            if bench {
                eprintln!("resize {w} {h}");
            }
        }
        a.tick();
        let update = renderer.update(a);
        let animate = capture.is_some()
            || a.animated(a.start) < 0.80
            || a.deal() < 1.
            || a.animated(a.moved) < 0.73
            || last_input.elapsed().as_millis() < 400
            || a.animated(last_input) < 0.4
            || a.choosing.is_some()
            || a.closing.is_some()
            || renderer.busy(a);
        win.redraw |= update || animate;
        if win.ready && win.redraw {
            let close = a.close_opacity();
            let (offset, opacity) = renderer.draw(a, close);
            if trace && let Some(at) = a.closing {
                let alpha = renderer.gpu.sample_alpha(w / 2, h / 2);
                eprintln!("fade {} {alpha}", at.elapsed().as_micros());
            }
            if capture.is_some() && a.start.elapsed().as_millis() > 980 {
                renderer.gpu.capture(w, h, &capture.take().unwrap())?
            }
            win.layer
                .wl_surface()
                .frame(&qh, win.layer.wl_surface().clone());
            renderer.gpu.swap()?;
            if close == 0. {
                conn.flush()?;
                break;
            }
            win.ready = false;
            win.redraw = false;
            if bench {
                let us = launched.elapsed().as_micros();
                eprintln!("frame {us}");
                if trace {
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
                if first {
                    eprintln!("buffer {w} {h}");
                    if let Some(i) = a.item() {
                        eprintln!("initial {:?} #{:06x}", i.state, i.accent);
                    }
                    eprintln!("first {us} {} {} {}", a.list.len(), a.index, a.cards.len());
                    first = false
                }
                if !loaded && renderer.loaded {
                    eprintln!("cards {us}");
                    loaded = true
                }
                if !preview && renderer.preview {
                    eprintln!("preview {us}");
                    preview = true
                }
            }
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
        } else if bench {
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
            drop(read)
        }
    }
    Ok(())
}
