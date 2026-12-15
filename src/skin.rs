use egui::{
    self as e, pos2 as p, vec2 as v, Align2 as A, Color32 as C, ColorImage, Context,
    FontFamily as F, FontId, Pos2, Rect, Stroke, Ui,
};
pub fn mark() -> ColorImage {
    let mut line = vec![(2., 0.), (10., 0.), (10., 9.)];
    let mut bez = |a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)| {
        for j in 1..=12 {
            let t = j as f32 / 12.;
            let s = 1. - t;
            line.push((
                s * s * s * a.0 + 3. * s * s * t * b.0 + 3. * s * t * t * c.0 + t * t * t * d.0,
                s * s * s * a.1 + 3. * s * s * t * b.1 + 3. * s * t * t * c.1 + t * t * t * d.1,
            ));
        }
    };
    bez((10., 9.), (10., 11.), (11., 12.), (13., 12.));
    drop(bez);
    line.extend([
        (15., 12.),
        (15., 20.),
        (13., 20.),
        (12., 20.1),
        (11., 20.5),
        (10.5, 21.),
        (10.1, 22.),
        (10., 23.),
        (10., 32.),
        (2., 32.),
        (0.5, 31.5),
        (0., 30.),
        (0., 21.),
    ]);
    for j in 1..=16 {
        let t = j as f32 / 16.;
        let s = 1. - t;
        let x = 18. * s * t;
        let y = 21. * s * s * s + 60. * s * s * t + 36. * s * t * t + 11. * t * t * t;
        line.push((x, y))
    }
    line.extend([(0., 2.), (0.5, 0.5), (2., 0.)]);
    let mut bytes = vec![0u8; 128 * 128 * 4];
    for dy in 0..128 {
        for dx in 0..128 {
            let x = ((dx as f32 + 0.5) / 4.).min((127.5 - dx as f32) / 4.);
            let y = (dy as f32 + 0.5) / 4.;
            let mut inside = false;
            for edge in line.windows(2) {
                let ((a, b), (c, d)) = (edge[0], edge[1]);
                if (b <= y && d > y) || (d <= y && b > y) {
                    if x < a + (y - b) * (c - a) / (d - b) {
                        inside = !inside
                    }
                }
            }
            if inside {
                let i = (dy * 128 + dx) * 4;
                bytes[i..i + 4].copy_from_slice(&[255, 253, 247, 255]);
            }
        }
    }
    ColorImage::from_rgba_unmultiplied([128, 128], &bytes)
}
pub const BG: C = C::from_rgb(10, 10, 11);
pub const FG: C = C::from_rgb(245, 244, 243);
pub const BODY: C = C::from_rgb(210, 210, 209);
pub const QUIET: C = C::from_rgb(169, 169, 170);
pub const SUB: C = C::from_rgb(145, 145, 145);
pub const LINE: C = C::from_rgb(44, 44, 44);
pub const ACCENT: C = C::from_rgb(255, 83, 46);
pub const HOT: C = C::from_rgb(255, 153, 136);
pub const SOFT: C = C::from_rgb(24, 24, 26);
pub const WHITE: C = C::from_rgb(255, 253, 247);
pub const L: A = A::LEFT_CENTER;
pub const R: A = A::RIGHT_CENTER;
pub const MID: A = A::CENTER_CENTER;
pub fn font(face: &str, n: f32) -> FontId {
    let family = match face {
        "t" => F::Name("title".into()),
        "b" => F::Name("bold".into()),
        "m" => F::Monospace,
        _ => F::Proportional,
    };
    FontId::new(n, family)
}
pub fn setup(ctx: &Context) -> e::TextureHandle {
    let mut f = e::FontDefinitions::empty();
    for (name, data, family) in [
        (
            "Inter",
            include_bytes!("../assets/fonts/Inter_400Regular.ttf").as_slice(),
            F::Proportional,
        ),
        (
            "Bold",
            include_bytes!("../assets/fonts/Inter_700Bold.ttf").as_slice(),
            F::Name("bold".into()),
        ),
        (
            "DM",
            include_bytes!("../assets/fonts/DMSans_700Bold.ttf").as_slice(),
            F::Name("title".into()),
        ),
        (
            "Mono",
            include_bytes!("../assets/fonts/DMMono_400Regular.ttf").as_slice(),
            F::Monospace,
        ),
    ] {
        f.font_data
            .insert(name.into(), e::FontData::from_static(data).into());
        f.families.insert(family, vec![name.into(), "Inter".into()]);
    }
    egui_phosphor::add_to_fonts(&mut f, egui_phosphor::Variant::Regular);
    f.families
        .insert(F::Name("symbols".into()), vec!["phosphor".into()]);
    ctx.set_fonts(f);
    let mut style = (*ctx.style()).clone();
    style.visuals = e::Visuals::dark();
    style.visuals.panel_fill = BG;
    style.animation_time = 0.16;
    ctx.set_style(style);
    ctx.load_texture("Register", mark(), e::TextureOptions::LINEAR)
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(p(x, y), v(w, h))
}
pub fn text(ui: &Ui, x: f32, y: f32, s: &str, ft: &str, size: f32, c: C, a: A) -> Rect {
    ui.painter()
        .text(p(x.round(), y.round()), a, s, font(ft, size), c)
}
pub fn line(ui: &Ui, x: f32, y: f32, a: f32, b: f32, color: C, th: f32) {
    ui.painter()
        .line_segment([p(x, y), p(a, b)], Stroke::new(th, color));
}
pub fn para(ui: &Ui, x: f32, y: f32, w: f32, s: &str, size: f32, c: C, strong: bool) -> f32 {
    let g = ui
        .painter()
        .layout(s.into(), font(if strong { "b" } else { "i" }, size), c, w);
    let h = g.size().y;
    ui.painter().galley(p(x, y), g, c);
    h
}
pub fn symbol(ui: &Ui, at: Pos2, s: &str, n: f32, c: C) {
    ui.painter().text(
        at.round(),
        MID,
        s,
        FontId::new(n, F::Name("symbols".into())),
        c,
    );
}
