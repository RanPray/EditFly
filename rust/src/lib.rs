//! EditFly: native Android video editor in Rust (wgpu + winit, no WebView).
pub mod ai;
#[cfg(target_os = "android")]
pub mod android;
pub mod atlas;
pub mod comp;
pub mod editor;
pub mod export;
pub mod fx;
pub mod gfx;
pub mod i18n;
pub mod media;
pub mod model;
pub mod preset;
pub mod update;
pub mod project;
pub mod tanim;
pub mod scene;
pub mod text;
pub mod ui;
#[cfg(target_os = "android")]
pub mod zerocopy;

use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

static DATA_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Where projects are saved: the app's private folder on Android, a temp folder on the desktop.
pub fn data_dir() -> std::path::PathBuf {
    DATA_DIR.get().cloned().unwrap_or_else(|| std::env::temp_dir().join("editfly"))
}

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
    let desc = wgpu::DeviceDescriptor {
        label: Some("editfly"),
        required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    };
    #[cfg(target_os = "android")]
    if let Some((d, q)) = zerocopy::open(&adapter, &desc) { return Some((adapter, d, q)); }
    let (d, q) = adapter.request_device(&desc).await.ok()?;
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
    /// Real system bar insets read; until then retry for a few frames while the view attaches.
    insets_ok: bool,
    insets_tries: u32,
    ime: bool,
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
        // Android 15 draws every app edge to edge, so ask the decor view for the real system bar sizes.
        let s = self.scale();
        match system_bar_insets(&self.android) {
            Some((top, bottom)) => {
                self.ui.top = top as f32 / s;
                self.ui.bottom = bottom as f32 / s;
                self.insets_ok = true;
            }
            None => {
                let r = self.android.content_rect();
                if let Some(g) = &self.gfx {
                    let h = g.config.height as i32;
                    self.ui.top = (r.top.max(0) as f32) / s;
                    self.ui.bottom = ((h - r.bottom).max(0) as f32) / s;
                }
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    fn insets(&mut self) {}

    /// Shows the soft keyboard while a text layer is being typed, and tells the editor its height.
    fn sync_ime(&mut self) {
        let want = self.ui.typing();
        if want != self.ime {
            self.ime = want;
            if let Some(g) = &self.gfx { g.window.set_ime_allowed(want); }
            if !want { self.ui.set_ime(0.0); }
        }
        #[cfg(target_os = "android")]
        if want { let s = self.scale(); self.ui.set_ime(android::ime_height() as f32 / s); }
    }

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
        self.ui.sync_gpu(r);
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
        self.ui.background();
        self.ui.save();
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, _e: ()) {
        // A worker finished something (thumbnail, frame, export progress).
        self.wake();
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
                let mut moving = self.ui.update(dt);
                if !self.insets_ok && self.insets_tries < 120 {
                    self.insets_tries += 1;
                    self.insets();
                    moving = true;
                }
                self.sync_ime();
                self.draw();
                if moving || self.ime { self.wake(); }
            }
            WindowEvent::Touch(t) => {
                let (x, y) = (t.location.x as f32 / s, t.location.y as f32 / s);
                let phase = match t.phase { TouchPhase::Started => 0, TouchPhase::Moved => 1, _ => 2 };
                self.ui.touch(t.id, phase, x, y);
                self.wake();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32 / s, position.y as f32 / s);
                if self.mouse_down { self.ui.touch(0, 1, self.cursor.0, self.cursor.1); self.wake(); }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.mouse_down = state == ElementState::Pressed;
                self.ui.touch(0, if self.mouse_down { 0 } else { 2 }, self.cursor.0, self.cursor.1);
                self.wake();
            }
            WindowEvent::Focused(true) => {
                #[cfg(target_os = "android")]
                if let Some((name, bytes)) = android::launch_file() { self.ui.import(&name, bytes); }
                self.ui.focus();
                self.wake();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                use winit::keyboard::{Key, NamedKey};
                let back = matches!(event.logical_key, Key::Named(NamedKey::GoBack | NamedKey::BrowserBack | NamedKey::Escape));
                if self.ui.typing() && event.state == ElementState::Pressed {
                    match &event.logical_key {
                        Key::Named(NamedKey::Backspace) => self.ui.type_back(),
                        Key::Named(NamedKey::Enter) | Key::Named(NamedKey::GoBack | NamedKey::BrowserBack | NamedKey::Escape) => self.ui.type_done(),
                        _ => if let Some(t) = &event.text { self.ui.type_text(t); },
                    }
                    self.wake();
                } else if back && event.state == ElementState::Pressed && !event.repeat {
                    if !self.ui.back() { self.ui.save(); el.exit(); }
                    self.wake();
                }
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
        insets_ok: cfg!(not(target_os = "android")),
        insets_tries: 0,
        ime: false,
        #[cfg(target_os = "android")]
        android,
    };
    let proxy = std::sync::Mutex::new(event_loop.create_proxy());
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || { let _ = proxy.lock().map(|p| p.send_event(())); });
    let (tx, rx) = media::spawn(wake.clone());
    app.ui.set_media(tx, rx, wake);
    #[cfg(target_os = "android")]
    if let Some((name, bytes)) = android::launch_file() { app.ui.import(&name, bytes); }
    app.ui.restore_session();
    app.ui.check_update(false);
    event_loop.run_app(&mut app).expect("event loop");
}

/// Top and bottom system bar insets in pixels, or None while the view is not attached yet.
#[cfg(target_os = "android")]
fn system_bar_insets(app: &winit::platform::android::activity::AndroidApp) -> Option<(i32, i32)> {
    use jni::{jni_sig, jni_str, objects::JObject, JValue};
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) };
    let r: jni::errors::Result<Option<(i32, i32)>> = vm.attach_current_thread(|env| {
        let act = unsafe { JObject::from_raw(env, app.activity_as_ptr() as jni::sys::jobject) };
        let win = env.call_method(&act, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
        let decor = env.call_method(&win, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
        let ins = env.call_method(&decor, jni_str!("getRootWindowInsets"), jni_sig!("()Landroid/view/WindowInsets;"), &[])?.l()?;
        if ins.is_null() { return Ok(None); }
        let sdk = env.get_static_field(jni_str!("android/os/Build$VERSION"), jni_str!("SDK_INT"), jni_sig!("I"))?.i()?;
        if sdk >= 30 {
            let bars = env.call_static_method(jni_str!("android/view/WindowInsets$Type"), jni_str!("systemBars"), jni_sig!("()I"), &[])?.i()?;
            let cut = env.call_static_method(jni_str!("android/view/WindowInsets$Type"), jni_str!("displayCutout"), jni_sig!("()I"), &[])?.i()?;
            let i = env.call_method(&ins, jni_str!("getInsets"), jni_sig!("(I)Landroid/graphics/Insets;"), &[JValue::Int(bars | cut)])?.l()?;
            let top = env.get_field(&i, jni_str!("top"), jni_sig!("I"))?.i()?;
            let bottom = env.get_field(&i, jni_str!("bottom"), jni_sig!("I"))?.i()?;
            Ok(Some((top, bottom)))
        } else {
            let top = env.call_method(&ins, jni_str!("getSystemWindowInsetTop"), jni_sig!("()I"), &[])?.i()?;
            let bottom = env.call_method(&ins, jni_str!("getSystemWindowInsetBottom"), jni_sig!("()I"), &[])?.i()?;
            Ok(Some((top, bottom)))
        }
    });
    r.map_err(|e| log::warn!("insets: {e}")).ok().flatten()
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("EditFly"));
    if let Some(l) = app.config().language() { i18n::set_from_locale(&l); }
    android::init(&app);
    if let Some(p) = app.internal_data_path() { let _ = DATA_DIR.set(p); }
    let event_loop = EventLoop::builder().with_android_app(app.clone()).build().expect("event loop");
    run(event_loop, app);
}
