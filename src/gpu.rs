use crate::library::Pixels;
use anyhow::{Result, anyhow};
use glow::{self as gl, HasContext};
use khronos_egl as egl;
use wayland_client::{Connection, Proxy, protocol::wl_surface::WlSurface};
use wayland_egl::WlEglSurface;

pub type Tex = gl::NativeTexture;

enum NativeWindow {
    Wayland(WlEglSurface),
    X11,
}

pub struct Gpu {
    gl: gl::Context,
    uniforms: Vec<Option<gl::NativeUniformLocation>>,
    egl: egl::Instance<egl::Static>,
    display: egl::Display,
    surface: egl::Surface,
    ctx: egl::Context,
    window: NativeWindow,
    screen: Option<gl::NativeUniformLocation>,
    pub white: Tex,
}

pub fn rgb(n: u32) -> [f32; 3] {
    let [_, r, g, b] = n.to_be_bytes();
    [r as f32 / 255., g as f32 / 255., b as f32 / 255.]
}

impl Gpu {
    pub fn init_wayland(conn: &Connection) -> Result<egl::Display> {
        let egl = egl::Instance::new(egl::Static);
        let display = unsafe {
            egl.get_display(conn.backend().display_ptr().cast())
                .ok_or_else(|| anyhow!("EGL Wayland display"))?
        };
        egl.initialize(display)?;
        Ok(display)
    }

    pub fn new_wayland(display: egl::Display, s: &WlSurface, w: i32, h: i32) -> Result<Self> {
        let egl = egl::Instance::new(egl::Static);
        let window = WlEglSurface::new(s.id(), w, h)?;
        let native = window.ptr().cast_mut();
        Self::init(
            egl,
            display,
            native,
            NativeWindow::Wayland(window),
            None,
            w,
            h,
            0,
        )
    }

    pub fn new_x11(
        dpy: *mut libc::c_void,
        xwin: libc::c_ulong,
        visual_id: u32,
        w: i32,
        h: i32,
    ) -> Result<Self> {
        let egl = egl::Instance::new(egl::Static);
        let display = unsafe {
            // Prefer explicit EGL_PLATFORM_X11_KHR (0x31D5) so XWayland sessions never pick Wayland EGL.
            type GetPlatformDisplay =
                unsafe extern "C" fn(u32, *mut libc::c_void, *const isize) -> *mut libc::c_void;
            const EGL_PLATFORM_X11_KHR: u32 = 0x31D5;
            let raw = egl
                .get_proc_address("eglGetPlatformDisplayEXT")
                .or_else(|| egl.get_proc_address("eglGetPlatformDisplay"))
                .map(|p| {
                    let f: GetPlatformDisplay = std::mem::transmute(p);
                    f(EGL_PLATFORM_X11_KHR, dpy, std::ptr::null())
                })
                .filter(|p| !p.is_null());
            if let Some(ptr) = raw {
                egl::Display::from_ptr(ptr)
            } else {
                egl.get_display(dpy)
                    .ok_or_else(|| anyhow!("EGL X11 display"))?
            }
        };
        egl.initialize(display)?;
        Self::init(
            egl,
            display,
            xwin as egl::NativeWindowType,
            NativeWindow::X11,
            (visual_id != 0).then_some(visual_id as i32),
            w,
            h,
            1,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn init(
        egl: egl::Instance<egl::Static>,
        display: egl::Display,
        native_window: egl::NativeWindowType,
        window: NativeWindow,
        visual_id: Option<i32>,
        w: i32,
        h: i32,
        swap_interval: i32,
    ) -> Result<Self> {
        // The native display and window outlive the EGL context. All GL work stays on this thread.
        unsafe {
            egl.bind_api(egl::OPENGL_ES_API)?;
            let mut config = None;
            if let Some(vid) = visual_id {
                config = egl.choose_first_config(
                    display,
                    &[
                        egl::SURFACE_TYPE,
                        egl::WINDOW_BIT,
                        egl::RENDERABLE_TYPE,
                        egl::OPENGL_ES3_BIT,
                        egl::NATIVE_VISUAL_ID,
                        vid,
                        egl::RED_SIZE,
                        8,
                        egl::GREEN_SIZE,
                        8,
                        egl::BLUE_SIZE,
                        8,
                        egl::ALPHA_SIZE,
                        8,
                        egl::NONE,
                    ],
                )?;
            }
            if config.is_none() {
                config = egl.choose_first_config(
                    display,
                    &[
                        egl::SURFACE_TYPE,
                        egl::WINDOW_BIT,
                        egl::RENDERABLE_TYPE,
                        egl::OPENGL_ES3_BIT,
                        egl::RED_SIZE,
                        8,
                        egl::GREEN_SIZE,
                        8,
                        egl::BLUE_SIZE,
                        8,
                        egl::ALPHA_SIZE,
                        8,
                        egl::NONE,
                    ],
                )?;
            }
            let config = config.ok_or_else(|| anyhow!("EGL config"))?;
            let ctx = egl.create_context(
                display,
                config,
                None,
                &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE],
            )?;
            let surface = egl.create_window_surface(display, config, native_window, None)?;
            egl.make_current(display, Some(surface), Some(surface), Some(ctx))?;
            let _ = egl.swap_interval(display, swap_interval);
            let gl = gl::Context::from_loader_function(|s| {
                egl.get_proc_address(s)
                    .map_or(std::ptr::null(), |p| p as *const _)
            });
            eprintln!("GPU {}", gl.get_parameter_string(gl::RENDERER));
            let pr = gl.create_program().map_err(anyhow::Error::msg)?;
            for (kind, src) in [
                (gl::VERTEX_SHADER, include_str!("card.vert")),
                (gl::FRAGMENT_SHADER, include_str!("card.frag")),
            ] {
                let sh = gl.create_shader(kind).map_err(anyhow::Error::msg)?;
                gl.shader_source(sh, src);
                gl.compile_shader(sh);
                anyhow::ensure!(
                    gl.get_shader_compile_status(sh),
                    "{}",
                    gl.get_shader_info_log(sh)
                );
                gl.attach_shader(pr, sh);
                gl.delete_shader(sh);
            }
            gl.link_program(pr);
            anyhow::ensure!(
                gl.get_program_link_status(pr),
                "{}",
                gl.get_program_info_log(pr)
            );
            gl.use_program(Some(pr));
            gl.viewport(0, 0, w, h);
            gl.enable(gl::BLEND);
            gl.blend_func(gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
            let screen = gl.get_uniform_location(pr, "screen");
            gl.uniform_2_f32(screen.as_ref(), w as f32, h as f32);
            gl.uniform_1_i32(gl.get_uniform_location(pr, "label").as_ref(), 1);
            let uniforms = ["rect", "pose", "style", "tint", "fan"]
                .map(|s| gl.get_uniform_location(pr, s))
                .to_vec();
            let white = gl.create_texture().map_err(anyhow::Error::msg)?;
            let gpu = Self {
                gl,
                uniforms,
                egl,
                display,
                surface,
                ctx,
                window,
                screen,
                white,
            };
            gpu.upload(
                white,
                &Pixels {
                    w: 1,
                    h: 1,
                    data: vec![36, 40, 47, 255],
                },
            );
            Ok(gpu)
        }
    }

    pub fn upload(&self, t: Tex, p: &Pixels) {
        let (format, channels) = (gl::RGBA, 4);
        let row = p.w as usize * channels;
        assert!(p.data.len() >= ((row + 3) & !3) * (p.h as usize - 1) + row);
        unsafe {
            let g = &self.gl;
            g.active_texture(gl::TEXTURE0);
            g.bind_texture(gl::TEXTURE_2D, Some(t));
            for (k, v) in [
                (gl::TEXTURE_MIN_FILTER, gl::LINEAR),
                (gl::TEXTURE_MAG_FILTER, gl::LINEAR),
                (gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE),
                (gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE),
            ] {
                g.tex_parameter_i32(gl::TEXTURE_2D, k, v as i32)
            }
            g.tex_image_2d(
                gl::TEXTURE_2D,
                0,
                format as i32,
                p.w,
                p.h,
                0,
                format,
                gl::UNSIGNED_BYTE,
                gl::PixelUnpackData::Slice(Some(&p.data)),
            );
        }
    }

    pub fn tex(&self, p: &Pixels) -> Tex {
        let t = unsafe { self.gl.create_texture().unwrap() };
        self.upload(t, p);
        t
    }

    pub fn free(&self, t: Tex) {
        unsafe { self.gl.delete_texture(t) }
    }

    pub fn clear(&self, alpha: f32) {
        unsafe {
            self.gl.clear_color(0., 0., 0., alpha);
            self.gl.clear(gl::COLOR_BUFFER_BIT)
        }
    }

    pub fn resize(&self, w: i32, h: i32) {
        if let NativeWindow::Wayland(ref win) = self.window {
            win.resize(w, h, 0, 0);
        }
        unsafe {
            self.gl.viewport(0, 0, w, h);
            self.gl
                .uniform_2_f32(self.screen.as_ref(), w as f32, h as f32);
        }
    }

    pub fn draw(&self, img: Tex, label: Option<Tex>, args: [[f32; 4]; 5]) {
        unsafe {
            let g = &self.gl;
            g.active_texture(gl::TEXTURE1);
            g.bind_texture(gl::TEXTURE_2D, Some(label.unwrap_or(self.white)));
            g.active_texture(gl::TEXTURE0);
            g.bind_texture(gl::TEXTURE_2D, Some(img));
            for (u, v) in self.uniforms.iter().zip(args) {
                g.uniform_4_f32_slice(u.as_ref(), &v)
            }
            g.draw_arrays(gl::TRIANGLE_STRIP, 0, 4);
        }
    }

    pub fn swap(&self) -> Result<()> {
        self.egl.swap_buffers(self.display, self.surface)?;
        Ok(())
    }

    // Benchmark only. Read the actual composited alpha before EGL swaps the buffers.
    pub fn sample_alpha(&self, x: i32, y: i32) -> u8 {
        let mut pixel = [0; 4];
        unsafe {
            self.gl.read_pixels(
                x,
                y,
                1,
                1,
                gl::RGBA,
                gl::UNSIGNED_BYTE,
                gl::PixelPackData::Slice(Some(&mut pixel)),
            )
        }
        pixel[3]
    }

    pub fn capture(&self, w: i32, h: i32, path: &str) -> Result<()> {
        let mut data = vec![0; (w * h * 4) as usize];
        unsafe {
            self.gl.read_pixels(
                0,
                0,
                w,
                h,
                gl::RGBA,
                gl::UNSIGNED_BYTE,
                gl::PixelPackData::Slice(Some(&mut data)),
            )
        }
        for row in data.chunks_exact_mut(w as usize * 4) {
            for px in row.as_chunks_mut::<4>().0 {
                px.swap(0, 2)
            }
        }
        let mut pic = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h)?;
        for (dest, src) in pic
            .data()?
            .chunks_exact_mut(w as usize * 4)
            .zip(data.chunks_exact(w as usize * 4).rev())
        {
            dest.copy_from_slice(src)
        }
        pic.write_to_png(&mut std::fs::File::create(path)?)?;
        Ok(())
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let e = &self.egl;
        let d = self.display;
        let _ = e.make_current(d, None, None, None);
        let _ = e.destroy_surface(d, self.surface);
        let _ = e.destroy_context(d, self.ctx);
        let _ = e.terminate(d);
    }
}
