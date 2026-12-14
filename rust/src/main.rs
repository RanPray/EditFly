//! Desktop runner for development, plus a headless screenshot mode:
//! `editfly-desktop --shot out.png [--tab 0|1|2] [--scroll dp] [--press] [--size 393x852] [--scale 3] [--do "tap:x,y;drag:...;type:text;enter;wait:s"] [--splash t]`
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
    let (tx, rx) = editfly::media::spawn(std::sync::Arc::new(|| {}));
    u.set_media(tx, rx, std::sync::Arc::new(|| {}));
    u.skip_splash();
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
    // Scripted input through the real touch handling: "tap:x,y; drag:x0,y0,x1,y1; pinch:...; wait:secs".
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let mut frame = |u: &mut ui::Ui, atlas: &mut atlas::Atlas, r: &mut gfx::Renderer| {
        u.update(1.0 / 60.0);
        let mut d = ui::Draw::new(atlas, scale);
        u.build(&mut d);
        let f = d.f;
        r.render(&f, atlas, pw, ph, scale);
        u.sync_gpu(r);
    };
    let run = |u: &mut ui::Ui, atlas: &mut atlas::Atlas, r: &mut gfx::Renderer, frame: &mut dyn FnMut(&mut ui::Ui, &mut atlas::Atlas, &mut gfx::Renderer), secs: f32| {
        for _ in 0..(secs * 60.0) as u32 { frame(u, atlas, r); std::thread::sleep(std::time::Duration::from_millis(4)); }
    };
    if let Some(script) = arg(args, "--do") {
        for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (cmd, rest) = step.split_once(':').unwrap_or((step, ""));
            let n: Vec<f32> = rest.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            match cmd {
                "tap" => { u.touch(1, 0, n[0], n[1]); frame(&mut u, &mut atlas, &mut r); u.touch(1, 2, n[0], n[1]); run(&mut u, &mut atlas, &mut r, &mut frame, 0.35); }
                "hold" => {
                    // hold:x0,y0,x1,y1: long press, then drag.
                    u.touch(1, 0, n[0], n[1]);
                    run(&mut u, &mut atlas, &mut r, &mut frame, 0.5);
                    for i in 1..=20 { let k = i as f32 / 20.0; u.touch(1, 1, n[0] + (n[2] - n[0]) * k, n[1] + (n[3] - n[1]) * k); frame(&mut u, &mut atlas, &mut r); }
                    u.touch(1, 2, n[2], n[3]);
                    run(&mut u, &mut atlas, &mut r, &mut frame, 0.3);
                }
                "drag" => {
                    u.touch(1, 0, n[0], n[1]);
                    for i in 1..=20 { let k = i as f32 / 20.0; u.touch(1, 1, n[0] + (n[2] - n[0]) * k, n[1] + (n[3] - n[1]) * k); frame(&mut u, &mut atlas, &mut r); }
                    u.touch(1, 2, n[2], n[3]);
                    run(&mut u, &mut atlas, &mut r, &mut frame, 0.3);
                }
                "pinch" => {
                    // pinch:cx,cy,d0,d1,degrees
                    let (cx, cy, d0, d1, rot) = (n[0], n[1], n[2], n[3], n.get(4).copied().unwrap_or(0.0).to_radians());
                    let at = |k: f32| { let (d, a) = (d0 + (d1 - d0) * k, rot * k); ((cx - d / 2.0 * a.cos(), cy - d / 2.0 * a.sin()), (cx + d / 2.0 * a.cos(), cy + d / 2.0 * a.sin())) };
                    let (a, b) = at(0.0);
                    u.touch(1, 0, a.0, a.1); u.touch(2, 0, b.0, b.1);
                    for i in 1..=20 { let (a, b) = at(i as f32 / 20.0); u.touch(1, 1, a.0, a.1); u.touch(2, 1, b.0, b.1); frame(&mut u, &mut atlas, &mut r); }
                    let (a, b) = at(1.0);
                    u.touch(2, 2, b.0, b.1); u.touch(1, 2, a.0, a.1);
                    run(&mut u, &mut atlas, &mut r, &mut frame, 0.3);
                }
                // Tap without settling, to capture animation frames with a following "wait".
                "tapq" => { u.touch(1, 0, n[0], n[1]); frame(&mut u, &mut atlas, &mut r); u.touch(1, 2, n[0], n[1]); }
                "wait" => run(&mut u, &mut atlas, &mut r, &mut frame, n.first().copied().unwrap_or(0.5)),
                "type" => { u.type_text(rest); run(&mut u, &mut atlas, &mut r, &mut frame, 0.2); }
                // Opens a file as if shared to EditFly (.glb, .ttf, .preset, .efek, songs).
                "import" => { if let Ok(b) = std::fs::read(rest) { u.import(rest, b); } run(&mut u, &mut atlas, &mut r, &mut frame, 0.5); }
                "enter" => { u.type_done(); run(&mut u, &mut atlas, &mut r, &mut frame, 0.3); }
                _ => eprintln!("unknown step {cmd}"),
            }
        }
    }
    if let Some(t) = arg(args, "--splash").and_then(|v| v.parse::<f32>().ok()) {
        u.replay_splash(t);
    }
    let mut d = ui::Draw::new(&mut atlas, scale);
    u.build(&mut d);
    let f = d.f;
    r.render(&f, &mut atlas, pw, ph, scale);
    u.sync_gpu(&r);
    let (w, h, px) = r.read_final();
    let file = std::fs::File::create(out).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&px).unwrap();
    println!("wrote {out} ({w}x{h})");
}
