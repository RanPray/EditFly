//! Desktop runner for development, plus a headless screenshot mode:
//! `editfly-desktop --shot out.png [--tab 0|1|2] [--scroll dp] [--press] [--size 393x852] [--scale 3]`
use editfly::{atlas, gfx, ui};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().collect();
    if let Some(out) = arg(&args, "--shot") {
        shot(&args, &out);
        return;
    }
    let event_loop = winit::event_loop::EventLoop::new().expect("event loop");
    editfly::run(event_loop);
}

fn shot(args: &[String], out: &str) {
    let size = arg(args, "--size").unwrap_or("393x852".into());
    let (w, h) = size.split_once('x').map(|(a, b)| (a.parse::<f32>().unwrap(), b.parse::<f32>().unwrap())).unwrap();
    let scale: f32 = arg(args, "--scale").and_then(|s| s.parse().ok()).unwrap_or(3.0);
    let tab: usize = arg(args, "--tab").and_then(|s| s.parse().ok()).unwrap_or(0);
    let scroll: f32 = arg(args, "--scroll").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    editfly::i18n::set_from_locale(&arg(args, "--lang").unwrap_or("en".into()));
    let inst = editfly::instance(None);
    let (_a, dev, q) = pollster::block_on(editfly::device(&inst, None)).expect("no GPU adapter");
    let mut r = gfx::Renderer::new(dev, q);
    let mut atlas = atlas::Atlas::new();
    let mut u = ui::Ui::new();
    u.w = w;
    u.h = h;
    u.top = 36.0;
    u.bottom = 16.0;
    u.set_tab(tab);
    for _ in 0..120 { u.update(1.0 / 60.0); }
    // Lay out once to learn the content height, then scroll by dragging like a finger would.
    let mut d = ui::Draw::new(&mut atlas, scale);
    u.build(&mut d);
    if scroll > 0.0 {
        let (x, y) = (w / 2.0, h * 0.7);
        u.pointer_down(x, y);
        let steps = 20;
        for i in 1..=steps { u.update(1.0 / 60.0); u.pointer_move(x, y - scroll * i as f32 / steps as f32); }
        for _ in 0..30 { u.update(1.0 / 60.0); }
        u.pointer_up(x, y - scroll);
        u.scroll[tab].vel = 0.0;
        for _ in 0..90 { u.update(1.0 / 60.0); }
    }
    if args.iter().any(|a| a == "--press") {
        let bar_y = h - u.bottom - 14.0 - 33.0;
        let slot = (w - 40.0).min(340.0) / 3.0;
        u.pointer_down(w / 2.0 - slot, bar_y);
        for i in 1..=12 { u.update(1.0 / 60.0); u.pointer_move(w / 2.0 - slot + i as f32 * slot * 0.06, bar_y); }
        for _ in 0..30 { u.update(1.0 / 60.0); }
    }
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let mut d = ui::Draw::new(&mut atlas, scale);
    u.build(&mut d);
    let f = d.f;
    r.render(&f, &mut atlas, pw, ph, scale);
    let (w, h, px) = r.read_final();
    let file = std::fs::File::create(out).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&px).unwrap();
    println!("wrote {out} ({w}x{h})");
}
