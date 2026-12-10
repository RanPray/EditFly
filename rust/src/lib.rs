//! EditFly: native Android video editor in Rust (wgpu + winit, no WebView).
pub mod atlas;
pub mod gfx;
pub mod i18n;
pub mod ui;

use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

pub fn instance(display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>) -> wgpu::Instance {
    let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
    d.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
    d.display = display;
    wgpu::Instance::new(d)
}

pub async fn device(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::LowPower, compatible_surface: surface, ..Default::default() })
        .await
        .ok()?;
    log::info!("GPU: {:?}", adapter.get_info());
    let (d, q) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("editfly"),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        })
        .await
        .ok()?;
    Some((adapter, d, q))
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

pub struct App {
    instance: Option<wgpu::Instance>,
    renderer: Option<gfx::Renderer>,
    adapter: Option<wgpu::Adapter>,
    atlas: atlas::Atlas,
    ui: ui::Ui,
    gfx: Option<Gfx>,
    last: Instant,
    cursor: (f32, f32),
    mouse_down: bool,
    touch: Option<u64>,
    #[cfg(target_os = "android")]
    android: winit::platform::android::activity::AndroidApp,
}

impl App {
    fn scale(&self) -> f32 { self.gfx.as_ref().map(|g| g.window.scale_factor() as f32).unwrap_or(1.0) }

    fn wake(&self) { if let Some(g) = &self.gfx { g.window.request_redraw(); } }

    fn resize(&mut self, w: u32, h: u32) {
        let Some(g) = &mut self.gfx else { return };
        let Some(r) = &self.renderer else { return };
        g.config.width = w.max(1);
        g.config.height = h.max(1);
        g.surface.configure(&r.device, &g.config);
        let s = g.window.scale_factor() as f32;
        self.ui.w = w as f32 / s;
        self.ui.h = h as f32 / s;
        self.insets();
    }

    #[cfg(target_os = "android")]
    fn insets(&mut self) {
        // The window sits between opaque system bars (see the theme), so only cut-outs inside it matter.
        let s = self.scale();
        let r = self.android.content_rect();
        if let Some(g) = &self.gfx {
            let h = g.config.height as i32;
            self.ui.top = (r.top.max(0) as f32) / s;
            self.ui.bottom = ((h - r.bottom).max(0) as f32) / s;
        }
    }
    #[cfg(not(target_os = "android"))]
    fn insets(&mut self) {}

    fn draw(&mut self) {
        let s = self.scale();
        let Some(g) = &self.gfx else { return };
        let Some(r) = &mut self.renderer else { return };
        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => { g.surface.configure(&r.device, &g.config); return; }
        };
        let mut d = ui::Draw::new(&mut self.atlas, s);
        self.ui.build(&mut d);
        let f = d.f;
        r.render(&f, &mut self.atlas, g.config.width, g.config.height, s);
        let view = frame.texture.create_view(&Default::default());
        r.present(&view, g.config.format);
        g.window.pre_present_notify();
        r.queue.present(frame);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() { return; }
        let window = Arc::new(el.create_window(Window::default_attributes().with_title("EditFly")).expect("window"));
        let inst = self.instance.get_or_insert_with(|| instance(Some(Box::new(el.owned_display_handle()))));
        let surface = inst.create_surface(window.clone()).expect("surface");
        if self.renderer.is_none() {
            let (a, dev, q) = pollster::block_on(device(inst, Some(&surface))).expect("no usable GPU");
            self.adapter = Some(a);
            self.renderer = Some(gfx::Renderer::new(dev, q));
        }
        let size = window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let r = self.renderer.as_ref().unwrap();
        let adapter = self.adapter.as_ref().unwrap();
        let caps = surface.get_capabilities(adapter);
        let format = caps.formats.iter().copied().find(|f| !f.has_srgb_suffix()).unwrap_or(caps.formats[0]);
        let mut config = surface.get_default_config(adapter, w, h).expect("surface config");
        config.format = format;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&r.device, &config);
        self.gfx = Some(Gfx { window, surface, config });
        self.resize(w, h);
        self.last = Instant::now();
        self.wake();
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        // Android destroys the native window when the app goes to the background.
        self.gfx = None;
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let s = self.scale();
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(sz) => self.resize(sz.width, sz.height),
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(g) = &self.gfx { let sz = g.window.inner_size(); self.resize(sz.width, sz.height); }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last).as_secs_f32().min(0.05);
                self.last = now;
                let moving = self.ui.update(dt);
                self.draw();
                if moving { self.wake(); }
            }
            WindowEvent::Touch(t) => {
                let (x, y) = (t.location.x as f32 / s, t.location.y as f32 / s);
                match t.phase {
                    TouchPhase::Started if self.touch.is_none() => { self.touch = Some(t.id); self.ui.pointer_down(x, y); }
                    TouchPhase::Moved if self.touch == Some(t.id) => self.ui.pointer_move(x, y),
                    TouchPhase::Ended | TouchPhase::Cancelled if self.touch == Some(t.id) => { self.touch = None; self.ui.pointer_up(x, y); }
                    _ => {}
                }
                self.wake();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32 / s, position.y as f32 / s);
                if self.mouse_down { self.ui.pointer_move(self.cursor.0, self.cursor.1); self.wake(); }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.mouse_down = state == ElementState::Pressed;
                if self.mouse_down { self.ui.pointer_down(self.cursor.0, self.cursor.1) } else { self.ui.pointer_up(self.cursor.0, self.cursor.1) }
                self.wake();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta { MouseScrollDelta::LineDelta(_, y) => -y * 48.0, MouseScrollDelta::PixelDelta(p) => -p.y as f32 / s };
                self.ui.wheel(dy);
                self.wake();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // Sleep until the next input when nothing animates: no wasted frames or battery.
        el.set_control_flow(ControlFlow::Wait);
    }
}

pub fn run(event_loop: EventLoop<()>, #[cfg(target_os = "android")] android: winit::platform::android::activity::AndroidApp) {
    let mut app = App {
        instance: None,
        renderer: None,
        adapter: None,
        atlas: atlas::Atlas::new(),
        ui: ui::Ui::new(),
        gfx: None,
        last: Instant::now(),
        cursor: (0.0, 0.0),
        mouse_down: false,
        touch: None,
        #[cfg(target_os = "android")]
        android,
    };
    event_loop.run_app(&mut app).expect("event loop");
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("EditFly"));
    if let Some(l) = app.config().language() { i18n::set_from_locale(&l); }
    let event_loop = EventLoop::builder().with_android_app(app.clone()).build().expect("event loop");
    run(event_loop, app);
}
