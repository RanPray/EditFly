//! Text and layer animations, like CapCut's text animations: In, Out and Loop presets.
//! Each preset is a family plus a variant; Out plays an In preset backwards.

use std::f32::consts::{PI, TAU};

/// Changes to a layer's transform: offsets in stage fractions, scales, radians, opacity factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M { pub dx: f32, pub dy: f32, pub s: f32, pub sx: f32, pub sy: f32, pub r: f32, pub op: f32, pub rx: f32, pub ry: f32 }
pub const NONE: M = M { dx: 0.0, dy: 0.0, s: 1.0, sx: 1.0, sy: 1.0, r: 0.0, op: 1.0, rx: 0.0, ry: 0.0 };

/// In/Out families with their variant count.
pub const FAMS: [(&str, u8); 15] = [
    ("Pudar", 1), ("Geser", 8), ("Naik pudar", 4), ("Zoom", 4), ("Pop", 3), ("Putar", 6), ("Balik", 4), ("Jatuh", 2),
    ("Ayun", 2), ("Regang", 2), ("Elastis", 4), ("Zoom putar", 2), ("Guncang", 1), ("Miring 3D", 2), ("Jeli", 1),
];
/// Loop families with their variant count.
pub const LOOPS: [(&str, u8); 14] = [
    ("Denyut", 3), ("Melayang", 2), ("Goyang", 2), ("Putar", 2), ("Kedip", 1), ("Detak jantung", 1), ("Jeli", 1),
    ("Pantul", 1), ("Guncang", 2), ("Balik", 1), ("Miring 3D", 1), ("Gelombang", 1), ("Napas", 1), ("Acak", 1),
];

/// Every preset of a list as (family, variant), in picker order.
pub fn list(fams: &[(&str, u8)]) -> Vec<(u8, u8)> {
    fams.iter().enumerate().flat_map(|(f, (_, n))| (0..*n).map(move |v| (f as u8, v))).collect()
}

// Only glyphs the bundled Inter font has.
const DIRS: [&str; 4] = ["‹", "›", "↑", "↓"];
/// Short variant label; symbols so it needs no translation.
pub fn variant(looped: bool, f: u8, v: u8) -> String {
    let s = if looped {
        match f { 0 => ["1", "2", "3"][v as usize].into(), 1 | 2 | 8 => ["1", "2"][v as usize].into(), 3 => ["+", "−"][v as usize].into(), _ => String::new() }
    } else {
        match f {
            1 => format!("{}{}", DIRS[(v / 2) as usize], if v % 2 == 1 { DIRS[(v / 2) as usize] } else { "" }),
            2 | 10 => DIRS[v as usize].into(),
            3 => ["0%", "50%", "160%", "250%"][v as usize].into(),
            4 => ["1", "2", "3"][v as usize].into(),
            5 => format!("{}{}°", if v % 2 == 0 { "" } else { "−" }, [90, 180, 360][(v / 2) as usize]),
            6 => ["X↑", "X↓", "Y‹", "Y›"][v as usize].into(),
            7 => ["↓", "↑"][v as usize].into(),
            8 | 11 => ["+", "−"][v as usize].into(),
            9 => ["X", "Y"][v as usize].into(),
            13 => ["↑", "↓"][v as usize].into(),
            _ => String::new(),
        }
    };
    s
}

fn dir(i: u8) -> (f32, f32) { [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)][i as usize & 3] }
fn bounce(u: f32) -> f32 {
    let (n, d) = (7.5625, 2.75);
    if u < 1.0 / d { n * u * u } else if u < 2.0 / d { let u = u - 1.5 / d; n * u * u + 0.75 } else if u < 2.5 / d { let u = u - 2.25 / d; n * u * u + 0.9375 } else { let u = u - 2.625 / d; n * u * u + 0.984375 }
}

/// An In preset at progress `u` (0 = start, 1 = at rest). Out uses the same with `u` running 1 to 0.
pub fn enter(f: u8, v: u8, u: f32) -> M {
    let u = u.clamp(0.0, 1.0);
    let q = 1.0 - u;
    let e = 1.0 - q * q * q;
    let fade = (u * 3.0).min(1.0);
    let mut m = M { op: fade, ..NONE };
    match f {
        0 => m.op = u,
        1 => { let (x, y) = dir(v / 2); let k = if v % 2 == 1 { 0.7 } else { 0.25 } * (1.0 - e); m.dx = x * k; m.dy = y * k; }
        2 => { let (x, y) = dir(v); m.dx = x * 0.08 * (1.0 - e); m.dy = y * 0.08 * (1.0 - e); m.op = u; }
        3 => { let from = [0.0, 0.5, 1.6, 2.5][v as usize & 3]; m.s = from + (1.0 - from) * e; }
        4 => { let k = [1.2, 1.70158, 2.6][v as usize % 3]; m.s = (1.0 + (k + 1.0) * (u - 1.0).powi(3) + k * (u - 1.0).powi(2)).max(0.0); }
        5 => { let a = [PI / 2.0, PI, TAU][(v / 2) as usize % 3] * if v % 2 == 0 { 1.0 } else { -1.0 }; m.r = a * (1.0 - e); m.s = 0.4 + 0.6 * e; }
        6 => { let a = PI / 2.0 * (1.0 - e); match v { 0 => m.rx = a, 1 => m.rx = -a, 2 => m.ry = a, _ => m.ry = -a } }
        7 => m.dy = if v == 0 { -0.6 } else { 0.6 } * (1.0 - bounce(u)),
        8 => m.r = if v == 0 { 0.7 } else { -0.7 } * q * (u * PI * 2.5).cos(),
        9 => { let st = 1.0 + 0.3 * (1.0 - e); if v == 0 { m.sx = e; m.sy = st; } else { m.sy = e; m.sx = st; } }
        10 => { let el = if u >= 1.0 { 1.0 } else { 2f32.powf(-10.0 * u) * ((u * 10.0 - 0.75) * TAU / 3.0).sin() + 1.0 }; let (x, y) = dir(v); m.dx = x * 0.4 * (1.0 - el); m.dy = y * 0.4 * (1.0 - el); }
        11 => { m.s = e; m.r = if v == 0 { TAU } else { -TAU } * (1.0 - e); }
        12 => m.dx = 0.04 * q * (u * 60.0).sin(),
        13 => { let sg = if v == 0 { 1.0 } else { -1.0 }; m.rx = sg * 1.0 * (1.0 - e); m.dy = sg * 0.1 * (1.0 - e); m.op = u; }
        _ => { let w = q * (u * PI * 3.0).cos(); m.s = e; m.sx = 1.0 + 0.35 * w; m.sy = 1.0 - 0.35 * w; }
    }
    m
}

/// A Loop preset at `t` seconds into the layer.
pub fn looped(f: u8, v: u8, t: f32) -> M {
    let mut m = NONE;
    let w = |hz: f32| (TAU * hz * t).sin();
    match f {
        0 => m.s = 1.0 + 0.06 * (0.5 - 0.5 * (TAU * [0.6, 1.2, 2.4][v as usize % 3] * t).cos()),
        1 => m.dy = [0.015, 0.04][v as usize & 1] * w(0.6),
        2 => m.r = [0.06, 0.18][v as usize & 1] * w(0.8),
        3 => m.r = if v == 0 { 1.0 } else { -1.0 } * PI * t,
        4 => m.op = 0.55 + 0.45 * (TAU * 1.5 * t).cos(),
        5 => { let p = (t * 1.1).fract(); m.s = 1.0 + 0.12 * ((-((p - 0.1) / 0.05).powi(2)).exp() + 0.7 * (-((p - 0.3) / 0.05).powi(2)).exp()); }
        6 => { m.sx = 1.0 + 0.06 * w(1.4); m.sy = 1.0 - 0.06 * w(1.4); }
        7 => m.dy = -0.05 * (PI * 1.4 * t).sin().abs(),
        8 => { let a = [0.006, 0.016][v as usize & 1]; m.dx = a * (t * 47.0).sin(); m.dy = a * (t * 41.0).cos(); }
        9 => m.ry = TAU * 0.4 * t,
        10 => { m.rx = 0.35 * w(0.5); m.ry = 0.35 * (TAU * 0.5 * t).cos(); }
        11 => { m.dx = 0.03 * w(0.5); m.r = 0.05 * (TAU * 0.5 * t + 1.0).sin(); }
        12 => { let b = 0.5 - 0.5 * (TAU * 0.4 * t).cos(); m.op = 1.0 - 0.25 * b; m.s = 1.0 + 0.03 * b; }
        _ => { let n = |sd: f32| ((t * 2.3 + sd).sin() + 0.6 * (t * 5.1 + sd * 1.3).sin()) / 1.6; m.dx = 0.015 * n(1.7); m.dy = 0.015 * n(4.2); m.r = 0.05 * n(7.9); }
    }
    m
}

/// Combined change for a layer of length `d` at local time `lt`.
/// `ta` holds In, Out and Loop as list index + 1 (0 = none); `dur` the In and Out lengths.
pub fn at(ta: [u16; 3], dur: [f32; 2], lt: f32, d: f32) -> M {
    let (ins, lps) = (list(&FAMS), list(&LOOPS));
    let mut m = NONE;
    let mut add = |o: M| { m.dx += o.dx; m.dy += o.dy; m.s *= o.s; m.sx *= o.sx; m.sy *= o.sy; m.r += o.r; m.op *= o.op; m.rx += o.rx; m.ry += o.ry; };
    if let Some(&(f, v)) = (ta[0] as usize).checked_sub(1).and_then(|i| ins.get(i)) { add(enter(f, v, lt / dur[0].max(0.05))); }
    if let Some(&(f, v)) = (ta[1] as usize).checked_sub(1).and_then(|i| ins.get(i)) { add(enter(f, v, (d - lt) / dur[1].max(0.05))); }
    if let Some(&(f, v)) = (ta[2] as usize).checked_sub(1).and_then(|i| lps.get(i)) { add(looped(f, v, lt)); }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_rest_and_count() {
        let (ins, lps) = (list(&FAMS), list(&LOOPS));
        assert!(ins.len() * 2 + lps.len() >= 100, "100+ presets");
        for &(f, v) in &ins {
            let m = enter(f, v, 1.0);
            assert!(m.dx.abs() < 1e-4 && m.dy.abs() < 1e-4 && (m.s - 1.0).abs() < 1e-4 && (m.sx - 1.0).abs() < 1e-4 && (m.sy - 1.0).abs() < 1e-4, "{f}/{v} rests");
            assert!(m.r.abs() < 1e-4 && m.rx.abs() < 1e-4 && m.ry.abs() < 1e-4 && (m.op - 1.0).abs() < 1e-4, "{f}/{v} rests");
            assert!(enter(f, v, 0.0) != NONE, "{f}/{v} moves");
        }
        // No animation: nothing changes anywhere in the layer.
        assert_eq!(at([0, 0, 0], [0.5, 0.5], 0.0, 3.0), NONE);
        assert_eq!(at([0, 0, 0], [0.5, 0.5], 2.99, 3.0), NONE);
        // Fade in then fade out.
        assert!(at([1, 1, 0], [0.5, 0.5], 0.0, 3.0).op < 1e-4 && at([1, 1, 0], [0.5, 0.5], 3.0, 3.0).op < 1e-4);
        assert!((at([1, 1, 0], [0.5, 0.5], 1.5, 3.0).op - 1.0).abs() < 1e-4);
    }
}
