// Wayland glue adapted from SCTK simple_layer / simple_window, MIT, see LICENSE-SCTK.
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_xdg_shell, delegate_xdg_window,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            XdgShell,
            window::{Window as XdgWindow, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
};
use wayland_client::{
    Connection, QueueHandle,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
};

use crate::app::App;
use smithay_client_toolkit::reexports::protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
use smithay_client_toolkit::{
    reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
        Shape, WpCursorShapeDeviceV1,
    },
    seat::pointer::cursor_shape::CursorShapeManager,
};

wayland_client::delegate_noop!(Window: ignore WpViewporter);
wayland_client::delegate_noop!(Window: ignore WpViewport);
wayland_client::delegate_noop!(Window: ignore WpFractionalScaleManagerV1);

// Wayland reports fractional scales in units of 1/120.
fn pixels(logical: i32, scale: u32) -> i32 {
    ((logical as i64 * scale as i64 + 60) / 120).max(1) as i32
}

impl wayland_client::Dispatch<WpFractionalScaleV1, ()> for Window {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.preferred = Some(scale);
            state.update_size();
        }
    }
}

pub enum ShellSurface {
    Layer(LayerSurface),
    Xdg(XdgWindow),
}

impl ShellSurface {
    pub fn wl_surface(&self) -> &wl_surface::WlSurface {
        match self {
            Self::Layer(l) => l.wl_surface(),
            Self::Xdg(x) => x.wl_surface(),
        }
    }
}

pub struct Window {
    output: Option<wl_output::WlOutput>,
    viewport: Option<WpViewport>,
    logical: (i32, i32),
    preferred: Option<u32>,
    integer: i32,
    pub registry_state: RegistryState,
    pub seat_state: SeatState,
    pub output_state: OutputState,
    pub surface: ShellSurface,
    pub keyboard: Option<wl_keyboard::WlKeyboard>,
    cursor: Option<CursorShapeManager>,
    shape: Option<WpCursorShapeDeviceV1>,
    pub pointer: Option<wl_pointer::WlPointer>,
    pub exit: bool,
    pub ready: bool,
    pub redraw: bool,
    pub app: App,
}

impl Window {
    pub fn wl_surface(&self) -> &wl_surface::WlSurface {
        self.surface.wl_surface()
    }

    fn fallback_logical_size(&self) -> (i32, i32) {
        if let Some(info) = self
            .output
            .as_ref()
            .and_then(|o| self.output_state.info(o))
            .or_else(|| {
                self.output_state
                    .outputs()
                    .find_map(|o| self.output_state.info(&o))
            })
        {
            if let Some((w, h)) = info.logical_size
                && w > 0
                && h > 0
            {
                return (w, h);
            }
            if let Some(mode) = info.modes.iter().find(|m| m.current)
                && mode.dimensions.0 > 0
                && mode.dimensions.1 > 0
            {
                let s = info.scale_factor.max(1);
                return (mode.dimensions.0 / s, mode.dimensions.1 / s);
            }
        }
        (1280, 720)
    }

    fn update_size(&mut self) {
        let (w, h) = self.logical;
        if w == 0 || h == 0 {
            return;
        }
        let scale = self.preferred.unwrap_or(self.integer as u32 * 120);
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(w, h);
        } else {
            self.surface.wl_surface().set_buffer_scale(self.integer);
        }
        let (mut pw, mut ph) = (pixels(w, scale), pixels(h, scale));
        // A fullscreen logical width may be rounded before scaling, e.g.
        // 1706 * 1.5 = 2559 on a 2560-wide output. Avoid another filtering pass.
        if self.viewport.is_some()
            && !scale.is_multiple_of(120)
            && let Some(info) = self.output.as_ref().and_then(|o| self.output_state.info(o))
            && let Some(mode) = info.modes.iter().find(|m| m.current)
        {
            let (x, y) = mode.dimensions;
            for (mw, mh) in [(x, y), (y, x)] {
                if (mw - pw).abs() <= 1 && (mh - ph).abs() <= 1 {
                    (pw, ph) = (mw, mh);
                    break;
                }
            }
        }
        let size = (pw as f32, ph as f32);
        if (self.app.w, self.app.h) != size {
            (self.app.w, self.app.h) = size;
            self.app.dirty = true;
            self.app.menu.dirty = true;
            self.redraw = true;
        }
    }

    pub fn create(
        globals: &wayland_client::globals::GlobalList,
        qh: &QueueHandle<Self>,
        app: App,
        bench: bool,
        force_xdg: bool,
    ) -> anyhow::Result<Self> {
        let compositor = CompositorState::bind(globals, qh)?;
        let surface = compositor.create_surface(qh);
        let viewport = if let (Ok(v), Ok(f)) = (
            globals.bind::<WpViewporter, _, _>(qh, 1..=1, ()),
            globals.bind::<WpFractionalScaleManagerV1, _, _>(qh, 1..=1, ()),
        ) {
            let viewport = v.get_viewport(&surface, qh, ());
            f.get_fractional_scale(&surface, qh, ());
            Some(viewport)
        } else {
            None
        };
        if bench {
            let empty = smithay_client_toolkit::compositor::Region::new(&compositor)?;
            surface.set_input_region(Some(empty.wl_region()));
        }
        let shell_surface = if !force_xdg && let Ok(shell) = LayerShell::bind(globals, qh) {
            let layer = shell.create_layer_surface(
                qh,
                surface,
                if bench { Layer::Bottom } else { Layer::Overlay },
                Some("wallpaper-fan-rs"),
                None,
            );
            layer.set_anchor(Anchor::all());
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(if bench {
                KeyboardInteractivity::None
            } else {
                KeyboardInteractivity::Exclusive
            });
            layer.set_size(0, 0);
            layer.commit();
            ShellSurface::Layer(layer)
        } else {
            let xdg_shell = XdgShell::bind(globals, qh).map_err(|e| {
                anyhow::anyhow!(
                    "Wayland compositor supports neither wlr-layer-shell nor xdg-shell · {e}"
                )
            })?;
            let xdg = xdg_shell.create_window(surface, WindowDecorations::None, qh);
            xdg.set_title("Wallpaper Fan");
            xdg.set_app_id("wallpaper-fan-rs");
            if !bench {
                xdg.set_fullscreen(None);
            }
            xdg.commit();
            ShellSurface::Xdg(xdg)
        };
        Ok(Self {
            output: None,
            logical: (0, 0),
            integer: 1,
            preferred: None,
            viewport,
            cursor: CursorShapeManager::bind(globals, qh).ok(),
            shape: None,
            registry_state: RegistryState::new(globals),
            seat_state: SeatState::new(globals, qh),
            output_state: OutputState::new(globals, qh),
            surface: shell_surface,
            keyboard: None,
            pointer: None,
            exit: false,
            ready: false,
            redraw: true,
            app,
        })
    }
}

impl CompositorHandler for Window {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        self.integer = new_factor.max(1);
        self.update_size();
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        self.ready = true;
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        self.output = Some(output.clone());
        self.update_size();
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        if self.output.as_ref() == Some(output) {
            self.output = None;
        }
    }
}

impl OutputHandler for Window {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if self.output.as_ref() == Some(&output) {
            self.update_size();
        }
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for Window {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _layer: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let (w, h) = configure.new_size;
        if w > 0 && h > 0 {
            self.logical = (w as i32, h as i32);
            self.update_size();
            self.ready = true;
            self.redraw = true;
        }
        let _ = qh;
    }
}

impl WindowHandler for Window {
    fn request_close(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _window: &XdgWindow) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _window: &XdgWindow,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        let (w, h) = match configure.new_size {
            (Some(w), Some(h)) => (w.get() as i32, h.get() as i32),
            _ if self.logical.0 > 0 && self.logical.1 > 0 => self.logical,
            _ => self.fallback_logical_size(),
        };
        if w > 0 && h > 0 {
            self.logical = (w, h);
            self.update_size();
            self.ready = true;
            self.redraw = true;
        }
    }
}

impl SeatHandler for Window {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            let keyboard = self
                .seat_state
                .get_keyboard(qh, &seat, None)
                .expect("Failed to create keyboard");
            self.keyboard = Some(keyboard);
        }

        if capability == Capability::Pointer && self.pointer.is_none() {
            let pointer = self
                .seat_state
                .get_pointer(qh, &seat)
                .expect("Failed to create pointer");
            self.shape = self
                .cursor
                .as_ref()
                .map(|m| m.get_shape_device(&pointer, qh));
            self.pointer = Some(pointer);
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_some() {
            self.keyboard.take().unwrap().release();
        }

        if capability == Capability::Pointer && self.pointer.is_some() {
            if let Some(shape) = self.shape.take() {
                shape.destroy()
            }
            self.pointer.take().unwrap().release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for Window {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        keysyms: &[Keysym],
    ) {
        if self.surface.wl_surface() == surface {
            let _ = keysyms;
        }
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.surface.wl_surface() == surface {
            self.app.release(Keysym::space);
        }
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.app.key(event);
        self.redraw = true;
    }

    fn repeat_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.app.key(event);
        self.redraw = true;
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.app.release(event.keysym);
        self.redraw = true;
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _raw_modifiers: RawModifiers,
        _layout: u32,
    ) {
        self.app.ctrl = modifiers.ctrl;
    }
}

impl PointerHandler for Window {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        use PointerEventKind::*;
        for event in events {
            // Ignore events for other surfaces
            if &event.surface != self.surface.wl_surface() {
                continue;
            }
            let (x, y) = (
                event.position.0 as f32 * self.app.w / self.logical.0.max(1) as f32,
                event.position.1 as f32 * self.app.h / self.logical.1.max(1) as f32,
            );
            self.redraw = true;
            match event.kind {
                Enter { serial } => {
                    if let Some(s) = &self.shape {
                        s.set_shape(serial, Shape::Pointer)
                    }
                    self.app.pointer(x, y, 0)
                }
                Motion { .. } => self.app.pointer(x, y, 0),
                Press { button: 272, .. } => self.app.pointer(x, y, 1),
                Release { button: 272, .. } => self.app.pointer(x, y, 2),
                Press { button: 273, .. } => {
                    if self.app.settings {
                        self.app.toggle_menu()
                    } else {
                        self.app.close()
                    }
                }
                Axis {
                    vertical,
                    horizontal,
                    ..
                } => {
                    let axis = if vertical.absolute != 0. || vertical.discrete != 0 {
                        vertical
                    } else {
                        horizontal
                    };
                    self.app.wheel(if axis.discrete != 0 {
                        axis.discrete as f64
                    } else {
                        axis.absolute / 15.
                    })
                }
                _ => {}
            }
        }
    }
}

delegate_compositor!(Window);
delegate_output!(Window);

delegate_seat!(Window);
delegate_keyboard!(Window);
delegate_pointer!(Window);

delegate_layer!(Window);
delegate_xdg_shell!(Window);
delegate_xdg_window!(Window);

delegate_registry!(Window);

impl ProvidesRegistryState for Window {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

#[test]
fn scaled_buffer_rounds_to_nearest_pixel() {
    assert_eq!(pixels(1536, 150), 1920);
    assert_eq!(pixels(1280, 180), 1920);
    assert_eq!(pixels(1920, 240), 3840);
    assert_eq!(pixels(1707, 180), 2561);
}
