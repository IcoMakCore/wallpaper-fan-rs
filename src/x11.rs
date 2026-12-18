//! X11 windowing backend using dynamically loaded libX11 + XRandR and EGL.
use crate::app::App;
use anyhow::{Context, Result, anyhow};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use std::{
    ffi::CString,
    mem::MaybeUninit,
    os::raw::{c_char, c_int, c_long, c_uint, c_ulong},
    ptr,
};
use x11_dl::{xlib, xrandr};

pub struct X11Window {
    xlib: xlib::Xlib,
    dpy: *mut xlib::Display,
    window: c_ulong,
    colormap: c_ulong,
    visual_id: u32,
    xim: xlib::XIM,
    xic: xlib::XIC,
    wm_delete: c_ulong,
    pub exit: bool,
    pub redraw: bool,
    pub app: App,
}

impl X11Window {
    pub fn create(mut app: App, bench: bool) -> Result<Self> {
        let xlib = xlib::Xlib::open().context("Cannot load libX11.so.6")?;
        unsafe {
            let empty = CString::new("").unwrap();
            libc::setlocale(libc::LC_CTYPE, empty.as_ptr());

            let dpy = (xlib.XOpenDisplay)(ptr::null());
            if dpy.is_null() {
                return Err(anyhow!("Cannot open X11 display · check DISPLAY"));
            }
            let screen = (xlib.XDefaultScreen)(dpy);
            let root = (xlib.XRootWindow)(dpy, screen);

            let (mx, my, mw, mh) = active_monitor(&xlib, dpy, screen, root);

            let mut vinfo = MaybeUninit::<xlib::XVisualInfo>::zeroed();
            let (visual, depth, visual_id) =
                if (xlib.XMatchVisualInfo)(dpy, screen, 32, xlib::TrueColor, vinfo.as_mut_ptr())
                    != 0
                {
                    let v = vinfo.assume_init();
                    (v.visual, v.depth, v.visualid as u32)
                } else {
                    let visual = (xlib.XDefaultVisual)(dpy, screen);
                    let depth = (xlib.XDefaultDepth)(dpy, screen);
                    let vid = (xlib.XVisualIDFromVisual)(visual) as u32;
                    (visual, depth, vid)
                };

            let colormap = (xlib.XCreateColormap)(dpy, root, visual, xlib::AllocNone);
            let mut swa: xlib::XSetWindowAttributes = std::mem::zeroed();
            swa.colormap = colormap;
            swa.border_pixel = 0;
            swa.background_pixel = 0;
            swa.event_mask = xlib::ExposureMask
                | xlib::StructureNotifyMask
                | xlib::KeyPressMask
                | xlib::KeyReleaseMask
                | xlib::ButtonPressMask
                | xlib::ButtonReleaseMask
                | xlib::PointerMotionMask
                | xlib::FocusChangeMask;

            let window = (xlib.XCreateWindow)(
                dpy,
                root,
                mx,
                my,
                mw as c_uint,
                mh as c_uint,
                0,
                depth,
                xlib::InputOutput as c_uint,
                visual,
                xlib::CWColormap | xlib::CWBorderPixel | xlib::CWBackPixel | xlib::CWEventMask,
                &mut swa,
            );
            if window == 0 {
                (xlib.XFreeColormap)(dpy, colormap);
                (xlib.XCloseDisplay)(dpy);
                return Err(anyhow!("XCreateWindow failed"));
            }

            let intern = |name: &str| -> c_ulong {
                let c = CString::new(name).unwrap();
                (xlib.XInternAtom)(dpy, c.as_ptr(), xlib::False)
            };

            // Title & WM_CLASS
            let title = CString::new("Wallpaper Fan").unwrap();
            (xlib.XStoreName)(dpy, window, title.as_ptr());
            let class_bytes = b"wallpaper-fan-rs\0WallpaperFan\0";
            (xlib.XChangeProperty)(
                dpy,
                window,
                intern("WM_CLASS"),
                xlib::XA_STRING,
                8,
                xlib::PropModeReplace,
                class_bytes.as_ptr(),
                class_bytes.len() as c_int,
            );

            // WM_DELETE_WINDOW protocol
            let mut wm_delete = intern("WM_DELETE_WINDOW");
            (xlib.XSetWMProtocols)(dpy, window, &mut wm_delete, 1);

            // Borderless motif hints
            let motif_hints: [c_ulong; 5] = [2, 0, 0, 0, 0];
            let motif_atom = intern("_MOTIF_WM_HINTS");
            (xlib.XChangeProperty)(
                dpy,
                window,
                motif_atom,
                motif_atom,
                32,
                xlib::PropModeReplace,
                motif_hints.as_ptr().cast(),
                motif_hints.len() as c_int,
            );

            // EWMH fullscreen + above + skip taskbar/pager
            let net_wm_state = intern("_NET_WM_STATE");
            let state_fullscreen = intern("_NET_WM_STATE_FULLSCREEN");
            let state_above = intern("_NET_WM_STATE_ABOVE");
            let state_skip_tb = intern("_NET_WM_STATE_SKIP_TASKBAR");
            let state_skip_pg = intern("_NET_WM_STATE_SKIP_PAGER");
            let states = if bench {
                vec![state_skip_tb, state_skip_pg]
            } else {
                vec![state_fullscreen, state_above, state_skip_tb, state_skip_pg]
            };
            (xlib.XChangeProperty)(
                dpy,
                window,
                net_wm_state,
                xlib::XA_ATOM,
                32,
                xlib::PropModeReplace,
                states.as_ptr().cast(),
                states.len() as c_int,
            );

            if !bench {
                (xlib.XMapRaised)(dpy, window);
                // Request fullscreen via root ClientMessage for EWMH tiling WMs (i3, bspwm, etc.).
                let mut ev: xlib::XEvent = std::mem::zeroed();
                ev.client_message.type_ = xlib::ClientMessage;
                ev.client_message.window = window;
                ev.client_message.message_type = net_wm_state;
                ev.client_message.format = 32;
                ev.client_message.data.set_long(0, 1); // _NET_WM_STATE_ADD
                ev.client_message
                    .data
                    .set_long(1, state_fullscreen as c_long);
                ev.client_message.data.set_long(2, state_above as c_long);
                ev.client_message.data.set_long(3, 1);
                (xlib.XSendEvent)(
                    dpy,
                    root,
                    xlib::False,
                    xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask,
                    &mut ev,
                );
            } else {
                (xlib.XMapWindow)(dpy, window);
            }
            (xlib.XFlush)(dpy);

            let xim = (xlib.XOpenIM)(dpy, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            let xic = if !xim.is_null() {
                let input_style = CString::new("inputStyle").unwrap();
                let client_win = CString::new("clientWindow").unwrap();
                let focus_win = CString::new("focusWindow").unwrap();
                (xlib.XCreateIC)(
                    xim,
                    input_style.as_ptr(),
                    xlib::XIMPreeditNothing | xlib::XIMStatusNothing,
                    client_win.as_ptr(),
                    window,
                    focus_win.as_ptr(),
                    window,
                    ptr::null::<c_char>(),
                )
            } else {
                ptr::null_mut()
            };

            app.w = mw as f32;
            app.h = mh as f32;
            app.dirty = true;

            Ok(Self {
                xlib,
                dpy,
                window,
                colormap,
                visual_id,
                xim,
                xic,
                wm_delete,
                exit: false,
                redraw: true,
                app,
            })
        }
    }

    pub fn display_ptr(&self) -> *mut libc::c_void {
        self.dpy.cast()
    }

    pub fn window_id(&self) -> c_ulong {
        self.window
    }

    pub fn visual_id(&self) -> u32 {
        self.visual_id
    }

    pub fn fd(&self) -> c_int {
        unsafe { (self.xlib.XConnectionNumber)(self.dpy) }
    }

    pub fn flush(&self) {
        unsafe {
            (self.xlib.XFlush)(self.dpy);
        }
    }

    pub fn dispatch(&mut self) {
        unsafe {
            while (self.xlib.XPending)(self.dpy) > 0 {
                let mut ev = MaybeUninit::<xlib::XEvent>::zeroed();
                (self.xlib.XNextEvent)(self.dpy, ev.as_mut_ptr());
                let mut ev = ev.assume_init();
                if (self.xlib.XFilterEvent)(&mut ev, 0) != 0 {
                    continue;
                }
                match ev.get_type() {
                    xlib::Expose => {
                        self.redraw = true;
                    }
                    xlib::ConfigureNotify => {
                        let c = ev.configure;
                        if c.width > 0 && c.height > 0 {
                            let size = (c.width as f32, c.height as f32);
                            if (self.app.w, self.app.h) != size {
                                (self.app.w, self.app.h) = size;
                                self.app.dirty = true;
                                self.app.menu.dirty = true;
                                self.redraw = true;
                            }
                        }
                    }
                    xlib::ClientMessage => {
                        if ev.client_message.data.get_long(0) as c_ulong == self.wm_delete {
                            self.exit = true;
                        }
                    }
                    xlib::DestroyNotify => {
                        self.exit = true;
                    }
                    xlib::FocusOut => {
                        self.app.release(Keysym::space);
                    }
                    xlib::MotionNotify => {
                        let m = ev.motion;
                        self.app.ctrl = (m.state & xlib::ControlMask) != 0;
                        self.app.pointer(m.x as f32, m.y as f32, 0);
                        self.redraw = true;
                    }
                    xlib::ButtonPress => {
                        let b = ev.button;
                        self.app.ctrl = (b.state & xlib::ControlMask) != 0;
                        match b.button {
                            1 => self.app.pointer(b.x as f32, b.y as f32, 1),
                            3 => {
                                if self.app.settings {
                                    self.app.toggle_menu();
                                } else {
                                    self.app.close();
                                }
                            }
                            4 | 6 => self.app.wheel(-1.0),
                            5 | 7 => self.app.wheel(1.0),
                            _ => {}
                        }
                        self.redraw = true;
                    }
                    xlib::ButtonRelease => {
                        let b = ev.button;
                        self.app.ctrl = (b.state & xlib::ControlMask) != 0;
                        if b.button == 1 {
                            self.app.pointer(b.x as f32, b.y as f32, 2);
                            self.redraw = true;
                        }
                    }
                    xlib::KeyPress => {
                        let mut key = ev.key;
                        self.app.ctrl = (key.state & xlib::ControlMask) != 0;
                        let mut buf = [0u8; 64];
                        let mut ks: c_ulong = 0;
                        let len = if !self.xic.is_null() {
                            let mut status: c_int = 0;
                            let n = (self.xlib.Xutf8LookupString)(
                                self.xic,
                                &mut key,
                                buf.as_mut_ptr().cast(),
                                buf.len() as c_int,
                                &mut ks,
                                &mut status,
                            );
                            if status == xlib::XLookupKeySym || status == xlib::XLookupBoth {
                                n.max(0) as usize
                            } else {
                                ks = (self.xlib.XLookupKeysym)(&mut key, 0);
                                n.max(0) as usize
                            }
                        } else {
                            let n = (self.xlib.XLookupString)(
                                &mut key,
                                buf.as_mut_ptr().cast(),
                                buf.len() as c_int,
                                &mut ks,
                                ptr::null_mut(),
                            );
                            n.max(0) as usize
                        };
                        if ks == 0 {
                            ks = (self.xlib.XLookupKeysym)(&mut key, 0);
                        }
                        let utf8 = if len > 0 {
                            std::str::from_utf8(&buf[..len])
                                .ok()
                                .filter(|s| !s.is_empty() && !s.chars().all(char::is_control))
                                .map(str::to_owned)
                        } else {
                            None
                        };
                        self.app.key(KeyEvent {
                            time: key.time as u32,
                            raw_code: key.keycode,
                            keysym: Keysym::new(ks as u32),
                            utf8,
                        });
                        self.redraw = true;
                    }
                    xlib::KeyRelease => {
                        let mut key = ev.key;
                        self.app.ctrl = (key.state & xlib::ControlMask) != 0;
                        let ks = (self.xlib.XLookupKeysym)(&mut key, 0);
                        self.app.release(Keysym::new(ks as u32));
                        self.redraw = true;
                    }
                    _ => {}
                }
            }
        }
    }
}

impl Drop for X11Window {
    fn drop(&mut self) {
        unsafe {
            if !self.xic.is_null() {
                (self.xlib.XDestroyIC)(self.xic);
            }
            if !self.xim.is_null() {
                (self.xlib.XCloseIM)(self.xim);
            }
            (self.xlib.XDestroyWindow)(self.dpy, self.window);
            (self.xlib.XFreeColormap)(self.dpy, self.colormap);
            (self.xlib.XCloseDisplay)(self.dpy);
        }
    }
}

unsafe fn active_monitor(
    xlib: &xlib::Xlib,
    dpy: *mut xlib::Display,
    screen: c_int,
    root: c_ulong,
) -> (c_int, c_int, c_int, c_int) {
    let fallback = unsafe {
        (
            0,
            0,
            (xlib.XDisplayWidth)(dpy, screen).max(640),
            (xlib.XDisplayHeight)(dpy, screen).max(480),
        )
    };
    let Ok(xr) = xrandr::Xrandr::open() else {
        return fallback;
    };
    let (mut rx, mut ry) = (0, 0);
    let mut dummy_win = 0;
    let mut dummy_int = 0;
    let mut dummy_mask = 0;
    let has_pointer = unsafe {
        (xlib.XQueryPointer)(
            dpy,
            root,
            &mut dummy_win,
            &mut dummy_win,
            &mut rx,
            &mut ry,
            &mut dummy_int,
            &mut dummy_int,
            &mut dummy_mask,
        ) != 0
    };
    let mut count = 0;
    let ptr = unsafe { (xr.XRRGetMonitors)(dpy, root, 1, &mut count) };
    if ptr.is_null() || count <= 0 {
        return fallback;
    }
    let monitors = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
    let chosen = monitors
        .iter()
        .find(|m| {
            has_pointer && rx >= m.x && rx < m.x + m.width && ry >= m.y && ry < m.y + m.height
        })
        .or_else(|| monitors.iter().find(|m| m.primary != 0))
        .or_else(|| monitors.first())
        .map(|m| (m.x, m.y, m.width.max(640), m.height.max(480)))
        .unwrap_or(fallback);
    unsafe {
        (xr.XRRFreeMonitors)(ptr);
    }
    chosen
}
