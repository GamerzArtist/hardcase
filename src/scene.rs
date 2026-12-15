//! Optical Replay: native egui, real browser textures, no WebView.
//! The shader is evaluated once at native resolution. Light trails, gate
//! echoes, lens camera, disclosure cursor and tab ink are time-based.
use super::*;
const PASS: C = C::from_rgb(162, 181, 255);
const HEAT: C = C::from_rgb(255, 119, 81);
const PAPER: C = C::from_rgb(255, 253, 247);
const SILENT: C = C::from_rgb(121, 121, 131);
const LILAC: C = C::from_rgb(155, 133, 255);
const UV: Rect = Rect {
    min: Pos2::ZERO,
    max: Pos2 { x: 1., y: 1. },
};
fn tint(c: C, a: f32) -> C {
    C::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0., 1.) * 255.) as u8)
}
fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(4)
}
fn time(ui: &Ui, reduce: bool) -> f32 {
    if reduce {
        0.
    } else {
        ui.input(|v| v.time as f32)
    }
}
fn size(ui: &Ui, s: &str, face: &str, n: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(s.to_owned(), font(face, n), FG)
        .size()
        .x
}
fn label(ui: &Ui, r: Rect, glyph: &str, caption: &str, c: C, fs: f32) {
    let t = size(ui, caption, "b", fs);
    let gap = if caption.is_empty() { 0. } else { 8. };
    let spread = if glyph.is_empty() { 0. } else { fs + 4. + gap };
    let at = r.center() - v((t + spread) * 0.5, 0.);
    if !glyph.is_empty() {
        symbol(ui, at + v((fs + 4.) * 0.5, 0.), glyph, fs + 5., c);
    }
    if !caption.is_empty() {
        text(ui, at.x + spread, at.y, caption, "b", fs, c, L);
    }
}
fn hit(
    ui: &Ui,
    map: &mut std::collections::HashMap<String, Rect>,
    k: &str,
    r: Rect,
    click: bool,
) -> e::Response {
    if !click {
        return ui.interact(r, ui.id().with(("locked", k)), Sense::hover());
    }
    map.insert(k.to_string(), r);
    ui.interact(r, ui.id().with(("control", k)), Sense::click())
        .on_hover_cursor(e::CursorIcon::PointingHand)
}
fn ctl(
    ui: &Ui,
    b: &e::Response,
    r: Rect,
    glyph: &str,
    caption: &str,
    tone: u8,
    reduce: bool,
) -> bool {
    let amt = if reduce {
        b.hovered() as u8 as f32
    } else {
        ui.ctx()
            .animate_bool_with_time(b.id.with("active"), b.hovered(), 0.13)
    };
    let push = if b.is_pointer_button_down_on() {
        1.5
    } else {
        0.
    };
    let fv = r.shrink(push);
    let c = match tone {
        1 => {
            round(
                ui,
                fv,
                r.height() / 2.,
                C::from_gray((247. - amt * 20.) as u8),
            );
            BG
        }
        2 => {
            round(ui, fv, 11., C::from_gray((37. + amt * 14.) as u8));
            frame(ui, fv, 11., C::from_gray((48. + amt * 30.) as u8));
            WHITE
        }
        3 => {
            round(ui, fv, 24., C::from_rgb(34, 34, 38));
            SILENT
        }
        4 => {
            round(ui, fv, 16., C::from_gray((39. + amt * 22.) as u8));
            PAPER
        }
        5 => {
            round(ui, fv, 24., C::from_rgb(255, (87. + 30. * amt) as u8, 54));
            BG
        }
        _ => {
            if amt > 0. {
                round(ui, fv, 10., C::from_white_alpha((amt * 18.) as u8));
            }
            if b.hovered() {
                WHITE
            } else {
                BODY
            }
        }
    };
    if b.has_focus() {
        frame(ui, fv.expand(3.), if tone == 1 { 26. } else { 13. }, LILAC);
    }
    label(
        ui,
        fv,
        glyph,
        caption,
        c,
        if r.height() >= 45. { 15. } else { 13. },
    );
    b.clicked() && tone != 3
}
fn footage(ui: &Ui, id: e::TextureId, r: Rect, uv: Rect, radius: f32) {
    e::Image::new((id, r.size()))
        .uv(uv)
        .fit_to_exact_size(r.size())
        .corner_radius(radius)
        .paint_at(ui, r)
}
fn fit_image(area: Rect, aspect: f32) -> Rect {
    let w = area.width().min(area.height() * aspect);
    Rect::from_center_size(area.center().round(), v(w, (w / aspect).round()))
}
fn shadow(ui: &Ui, r: Rect) {
    for n in 0..3 {
        let spread = n as f32 * 1.5;
        frame(
            ui,
            r.expand(spread + 1.),
            15. + spread,
            C::from_black_alpha(72 - n * 21),
        );
    }
}
fn mark_box(ui: &Ui, r: Rect, c: C, weight: f32) {
    let len = (r.width().min(r.height()) * 0.34).clamp(5., 15.);
    for (x, sx) in [(r.left(), 1.), (r.right(), -1.)] {
        for (y, sy) in [(r.top(), 1.), (r.bottom(), -1.)] {
            line(ui, x, y, x + len * sx, y, c, weight);
            line(ui, x, y, x, y + len * sy, c, weight);
        }
    }
}
fn pts(rect: Rect, box4: [f32; 4]) -> Rect {
    let [x, y, w, h] = box4;
    let k = rect.width() / 960.;
    Rect::from_min_size(rect.min + v(k * x, k * y), v(k * w, k * h))
}
// Constrain the lens even when the selected text sits at the document edge.
// Both sides of a comparison are photographed through the very same lens.
pub(super) fn focus_uv(b: [f32; 4], aspect: f32) -> Rect {
    let [x, y, w, h] = b;
    let fw = ((w + 32.).max((h + 30.) * aspect).max(138.)).min(960.);
    let fh = (fw / aspect).max(h).min(540.);
    let l = (x + w * 0.5 - fw * 0.5).clamp(0., 960. - fw);
    let t = (y + h * 0.5 - fh * 0.5).clamp(0., 540. - fh);
    rect(l / 960., t / 540., fw / 960., fh / 540.)
}
fn focus(album: &Album) -> Option<[f32; 4]> {
    album
        .rec
        .frames
        .get(album.rec.final_click())
        .and_then(|f| f.region)
}
fn uv_wide(b: [f32; 4], scale: f32) -> Rect {
    let u = 1. / scale.max(1.);
    let x = ((b[0] + b[2] / 2.) / 960. - u * 0.5).clamp(0., 1. - u);
    let y = ((b[1] + b[3] / 2.) / 540. - u * 0.5).clamp(0., 1. - u);
    rect(x, y, u, u)
}
fn target_rect(view: Rect, uv: Rect, block: [f32; 4]) -> Rect {
    pts(
        rect(
            view.left() - view.width() * uv.min.x / uv.width(),
            view.top() - view.height() * uv.min.y / uv.height(),
            view.width() / uv.width(),
            view.height() / uv.height(),
        ),
        block,
    )
}
fn text_short(ui: &Ui, x: f32, y: f32, s: &str, w: f32, ft: &str, n: f32, c: C) {
    text(ui, x, y, &fit(ui, s, w, ft, n), ft, n, c, L);
}
fn reltime(dir: &Path) -> String {
    let s = dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|s| s.strip_prefix("run-"))
        .and_then(|v| v.parse::<u128>().ok());
    let Some(sec) = s.map(|ns| (ns / 1_000_000_000) as u64) else {
        return "Saved run".into();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let delta = now.saturating_sub(sec);
    if delta < 8 {
        "now".to_owned()
    } else if delta < 60 {
        format!("{}s ago", delta)
    } else if delta < 3600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86400 {
        format!("{}h ago", delta / 3600)
    } else {
        format!("{}d ago", delta / 86400)
    }
}
fn panel_title(ui: &Ui, x: f32, y: f32, txt: &str) {
    text(ui, x, y, txt, "b", 12., SUB, L);
}
fn folded_h(ui: &Ui, mark: &TextureHandle, at: Pos2, sz: f32) {
    ui.painter()
        .image(mark.id(), Rect::from_center_size(at, v(sz, sz)), UV, WHITE);
}
/// A brushed lens made from Hardcase's own aperture mark. Interference rays
/// and a metallic bevel are calculated in Rust; no image service or runtime
/// network request is involved.
fn film_field() -> e::ColorImage {
    const W: usize = 1400;
    const H: usize = 500;
    let mut canvas = e::ColorImage::new([W, H], BG);
    let mark = mark();
    let mask = |x: f32, y: f32| {
        let u = (x * 64. + 64.).floor() as i32;
        let v = (y * 64. + 64.).floor() as i32;
        (0..128).contains(&u)
            && (0..128).contains(&v)
            && mark.pixels[(u + 128 * v) as usize].a() > 128
    };
    let mut distances = [0f32; 128 * 128];
    let mut boundary = vec![];
    for y in 0..128 {
        for x in 0..128 {
            let a = (x as f32 - 63.5) / 64.;
            let b = (y as f32 - 63.5) / 64.;
            if mask(a, b)
                && (!mask(a - 0.016, b)
                    || !mask(a + 0.016, b)
                    || !mask(a, b - 0.016)
                    || !mask(a, b + 0.016))
            {
                boundary.push((x as f32, y as f32));
            }
        }
    }
    for y in 0..128 {
        for x in 0..128 {
            let mut min = 99999f32;
            for &(a, b) in &boundary {
                min = min.min((x as f32 - a).powi(2) + (y as f32 - b).powi(2));
            }
            let sign = if mark.pixels[x + y * 128].a() > 128 {
                1.
            } else {
                -1.
            };
            distances[x + y * 128] = sign * (min.sqrt() + 0.5);
        }
    }
    let dist = |u: f32, v: f32| {
        let x = u * 64. + 63.5;
        let y = v * 64. + 63.5;
        let sl = (x - x.clamp(0., 127.)).abs() + (y - y.clamp(0., 127.)).abs();
        let x = x.clamp(0., 126.999);
        let y = y.clamp(0., 126.999);
        let k = y.floor() as usize * 128 + x.floor() as usize;
        let dx = x.fract();
        let dy = y.fract();
        (distances[k] * (1. - dx) + distances[k + 1] * dx) * (1. - dy)
            + (distances[k + 128] * (1. - dx) + distances[k + 129] * dx) * dy
            - sl
    };
    let mut seed = 237028351u32;
    for y in 0..H {
        for x in 0..W {
            let fx = x as f32 - 700.;
            let fy = y as f32 - 250.;
            let u = (fx - fy * 0.036) / 116.;
            let v = (fy + fx * 0.085) / 116.;
            let a = fx.abs() / 700.;
            let b = fy / 250.;
            let gate = ((1. - b.abs()) * 6.).clamp(0., 1.) * ((1. - a) * 8.).clamp(0., 1.);
            let golden = (fx * 0.020 + fy * 0.006).sin();
            let rad = (u * u + v * v).sqrt();
            let band = (fy + fx * 0.08 + 34. * (fx * 0.006).sin()).abs();
            let feather = 19. + a * 115.;
            let halo = (-band / feather).exp() * (1. - a).powf(0.62);
            let arc = ((rad - 1.27) * 26.).sin() * 0.025 + 0.975;
            let red = ((fx + 54.) / 120.).clamp(0., 1.);
            let hue = |v: f32, w: f32| v * (1. - red) + w * red;
            let mut col = [10., 10., 11.];
            let side = [hue(120., 255.), hue(97., 74.), hue(241., 34.)];
            let bloom = (-(rad - 1.1).abs() * 3.2).exp() * 0.33 * arc;
            let streak = halo
                * (0.56
                    + 0.18 * (fy * 2.63 + golden * 9.).sin()
                    + 0.13 * (fy * 0.73 + fx * 0.01).cos());
            let flare = (-band * 0.64).exp() * (1. - a) * 1.5;
            let ray = if fx.abs() > 82. {
                ((fy * 0.79 + fx * 0.062 + 17. * (fx * 0.005).sin())
                    .sin()
                    .max(0.))
                .powi(15)
                    * halo
                    * 0.56
            } else {
                0.
            };
            for j in 0..3 {
                col[j] += side[j] * (streak + ray + bloom) + flare * 180.;
            }
            let px = u + (if u < 0. { -0.045 } else { 0.045 });
            let d = dist(px, v);
            let trail = dist(px - 0.10, v - 0.165);
            if trail > 0.0 && d <= 0.0 {
                let glow = (-trail / 1.3).exp();
                let s = ((-d * 0.95).sin() * 0.45 + 0.55) * 0.26;
                for j in 0..3 {
                    col[j] = side[j] * (0.22 + glow * 0.8 + s) + s * 70.;
                }
            }
            if d > 0. {
                let top = (dist(px, v + 0.018) - dist(px, v - 0.018)) * 0.47;
                let rim = (-d / 1.24).exp();
                let bevel = (-d / 5.).exp();
                let plane = v + px * 0.27;
                let wave = 0.5 + 0.5 * (plane * 6.9 - 0.45).sin();
                let sheen = (-((plane + 0.45) * 4.3).powi(2)).exp();
                let metal =
                    24. + (1. - v).clamp(0., 1.4) * 34. + (1. - wave).powf(2.5) * 91. + sheen * 88.;
                let radius = (v * 0.06 + u * 2.).sin().abs();
                let strip = (px * 112. + v * 8.).sin().max(0.).powi(4);
                let intensity = (0.45 * strip + 0.52) * metal + rim * 185. + bevel * top * 95.;
                let reflect = 0.66 * (-(v * 0.96 + u * 0.25 - 0.24).abs() * 3.3).exp()
                    + 0.16 * radius
                    + bevel * 0.25;
                for j in 0..3 {
                    col[j] = intensity + side[j] * reflect;
                }
            }
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let dust = ((seed >> 16) as f32 / 65535. - 0.5)
                * 7.0
                * (halo + bloom + if d > 0. { 1.5 } else { 0.24 });
            let ch = |i: usize| {
                let base = [10., 10., 11.][i];
                (base + (col[i] - base + dust) * gate).clamp(0., 255.) as u8
            };
            canvas.pixels[x + y * W] = C::from_rgb(ch(0), ch(1), ch(2));
        }
    }
    canvas
}

fn pulse(ui: &Ui, r: Rect, t: f32, base: C) {
    let paint = ui.painter().with_clip_rect(r);
    for j in 0..12 {
        let a = j as f32 / 12.;
        let x = r.left() + r.width() * a;
        let ht = ((t * 5.2 + a * 9.).sin() * 0.5 + 0.5).powi(2) * r.height() * 0.80 + 3.;
        paint.rect_filled(
            rect(x, r.center().y - ht * 0.5, 3.0, ht),
            1.5,
            tint(base, 1. - a * 0.45),
        );
    }
}
fn echo(ui: &Ui, canvas: Rect, t: f32, reduce: bool) {
    if reduce {
        return;
    }
    let pnt = ui.painter().with_clip_rect(canvas);
    for s in [-1., 1.] {
        let hot = if s > 0. { HEAT } else { LILAC };
        for n in 0..72 {
            let phase = n as f32 * 2.41;
            let arm = n as f32 * 0.17;
            let q = (t * (0.14 + arm.sin() * 0.06) + phase).fract();
            let u = if s > 0. { q } else { 1. - q };
            let x = (0.1 + 0.4 * u) * canvas.width() * s;
            let y = -x * 0.078 - 38. * (x * 0.006).sin()
                + (0.05 + 0.20 * u) * canvas.height() * (arm + 0.19 * t).sin() * 0.78;
            let c = canvas.center() + v(x, y);
            let a = (u * std::f32::consts::PI).sin();
            let length = 4. + q * 18. * (n as f32 * 1.128).cos().abs();
            pnt.line_segment(
                [c, c + v(-length, length * 0.1)],
                Stroke::new(
                    if n % 4 == 0 { 1.5_f32 } else { 0.75_f32 },
                    tint(hot, a * 0.7),
                ),
            );
            if n % 4 == 0 {
                pnt.circle_filled(c, 1.35, tint(WHITE, a));
            }
        }
    }
}
fn file_name(file: &str) -> &str {
    file.strip_suffix(".html")
        .or_else(|| file.strip_suffix(".htm"))
        .unwrap_or(file)
}
fn guide(
    ui: &Ui,
    r: Rect,
    n: usize,
    on: bool,
    letter: &str,
    btn: &e::Response,
    pressed: bool,
    color: C,
) {
    let c = if on || btn.hovered() || btn.has_focus() {
        PAPER
    } else {
        QUIET
    };
    if btn.hovered() || on {
        round(
            ui,
            r,
            8.,
            if on {
                C::from_gray(38)
            } else {
                C::from_gray(29)
            },
        );
    }
    if btn.has_focus() {
        frame(ui, r, 8., LILAC);
    }
    if n == 0 {
        symbol(
            ui,
            p(r.left() + 19., r.center().y),
            if pressed {
                i::CARET_RIGHT
            } else {
                i::CARET_DOWN
            },
            13.,
            c,
        );
    } else {
        symbol(
            ui,
            p(r.left() + 18., r.center().y),
            if n == 1 {
                i::CHECK_CIRCLE
            } else if n == 2 {
                i::X_CIRCLE
            } else if n == 3 {
                i::FILE_HTML
            } else if n == 4 {
                i::PLAY_CIRCLE
            } else {
                i::FOLDER_OPEN
            },
            16.,
            color,
        );
    }
    text_short(
        ui,
        r.left() + 34.,
        r.center().y,
        letter,
        r.width() - 40.,
        if on { "b" } else { "i" },
        13.,
        c,
    );
}
fn browse(ui: &Ui, app: &mut App, height: f32, x: f32, t: f32) -> Option<Act> {
    let mut cmd = None;
    let busy = app.worker.is_some();
    let mut y = 94.;
    let width = x - 26.;
    let pad = 13.;
    let mut node = |key: &str,
                    n: usize,
                    name: &str,
                    indent: f32,
                    selected: bool,
                    color: C,
                    action: Act,
                    y: f32,
                    closed: bool| {
        let target = rect(pad + indent, y, width - indent, 34.);
        let r = hit(ui, &mut app.controls, key, target, !busy);
        guide(ui, target, n, selected, name, &r, closed, color);
        if r.clicked() {
            cmd = Some(action);
        }
    };
    if !app.reports {
        panel_title(ui, 26., y, "Checks");
        y += 16.;
        let g = "active-work";
        let closed = app.folded.contains(g);
        node(
            "source_group",
            0,
            "Local page",
            0.,
            false,
            FG,
            Act::Group(g.into()),
            y,
            closed,
        );
        y += 34.;
        if !closed {
            let begin = y;
            if app.page == Page::Choose && matches!(app.target, Some(Input::Own(_))) {
                let f = app
                    .album
                    .as_ref()
                    .map(|a| a.rec.file.as_str())
                    .unwrap_or("Page");
                node("draft", 3, f, 18., true, FG, Act::Area(false), y, false);
                y += 36.;
            }
            node(
                "import",
                5,
                "Open HTML",
                18.,
                false,
                BODY,
                Act::Open,
                y,
                false,
            );
            y += 36.;
            node(
                "path_option",
                3,
                "Use file path",
                18.,
                app.path_edit,
                BODY,
                Act::PathEntry,
                y,
                false,
            );
            y += 36.;
            line(ui, 32., begin + 2., 32., y - 7., C::from_gray(59), 1.);
        }
        y += 31.;
        panel_title(ui, 26., y, "Examples");
        y += 16.;
        let g = "Almanac-examples";
        let closed = app.folded.contains(g);
        node(
            "example_group",
            0,
            "Almanac",
            0.,
            false,
            FG,
            Act::Group(g.into()),
            y,
            closed,
        );
        y += 34.;
        if !closed {
            let yy = y;
            for (index, name) in ["Original", "Fixed version"].iter().enumerate() {
                let key = if index == 0 {
                    "original"
                } else {
                    "fixed_preview"
                };
                let selected = matches!(app.target,Some(Input::Example(b)) if b==(index==1));
                node(
                    key,
                    4,
                    name,
                    18.,
                    selected,
                    if selected { HEAT } else { QUIET },
                    Act::Example(index == 1),
                    y,
                    false,
                );
                y += 36.;
            }
            line(ui, 32., yy + 2., 32., y - 7., C::from_gray(59), 1.);
        }
    } else {
        panel_title(ui, 26., y, "Recent runs");
        y += 16.;
        if app.recent.is_empty() {
            text(ui, 26., y + 21., "No saved checks", "i", 13., QUIET, L);
        }
        let mut done = std::collections::HashSet::new();
        let mut group_index = 0;
        for (_, title, _) in &app.recent {
            if !done.insert(title) {
                continue;
            }
            let closed = app.folded.contains(title);
            node(
                &format!("family{group_index}"),
                0,
                file_name(title),
                0.,
                false,
                FG,
                Act::Group(title.clone()),
                y,
                closed,
            );
            y += 34.;
            group_index += 1;
            if !closed {
                let begin = y;
                for (idx, (path, file, pass)) in app.recent.iter().enumerate() {
                    if file != title {
                        continue;
                    }
                    let selected = app.album.as_ref().is_some_and(|a| a.dir == *path);
                    let name = format!(
                        "{} · {}",
                        if *pass { "Visible" } else { "Absent" },
                        reltime(path)
                    );
                    node(
                        &format!("saved{idx}"),
                        if *pass { 1 } else { 2 },
                        &name,
                        18.,
                        selected,
                        if *pass { PASS } else { HOT },
                        Act::Saved(idx),
                        y,
                        false,
                    );
                    y += 36.;
                }
                line(ui, 32., begin + 2., 32., y - 7., C::from_gray(59), 1.);
            }
            y += 6.;
        }
        if app.history_total > 5 {
            let xx = 17.;
            let width = (x - 40.) / 2.;
            for (n, (name, glyph, next, enabled)) in [
                (
                    "Newer",
                    i::CARET_LEFT,
                    app.history_page.saturating_sub(1),
                    app.history_page > 0,
                ),
                (
                    "Older",
                    i::CARET_RIGHT,
                    app.history_page + 1,
                    (app.history_page + 1) * 5 < app.history_total,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let r = rect(xx + n as f32 * (width + 6.), y + 4., width, 32.);
                let q = hit(
                    ui,
                    &mut app.controls,
                    if n == 0 { "newer" } else { "older" },
                    r,
                    !busy && enabled,
                );
                if ctl(
                    ui,
                    &q,
                    r,
                    glyph,
                    name,
                    if enabled { 0 } else { 3 },
                    app.reduce,
                ) {
                    cmd = Some(Act::Pager(next));
                }
            }
            y += 41.;
        }
        if y + 78. < height - 90. && !app.recent.is_empty() {
            let count = app.recent.len();
            let kept = app.recent.iter().filter(|r| r.2).count();
            let yy = height - 175.;
            panel_title(
                ui,
                25.,
                yy,
                if app.history_total > 5 {
                    "This page"
                } else {
                    "Saved on this device"
                },
            );
            for (n, r) in app.recent.iter().rev().enumerate() {
                let w = (width - 28. - 4. * (count - 1) as f32) / count as f32;
                let bar = rect(25. + n as f32 * (w + 4.), yy + 20., w, 5.);
                round(ui, bar, 3., if r.2 { PASS } else { HEAT });
            }
            text(
                ui,
                25.,
                yy + 46.,
                &format!("{kept} visible   ·   {} absent", count - kept),
                "i",
                12.,
                QUIET,
                L,
            );
        }
    }
    let r = rect(15., height - 67., width, 40.);
    let b = hit(ui, &mut app.controls, "motion", r, !busy);
    if b.hovered() || b.has_focus() {
        round(ui, r, 9., C::from_gray(38));
    }
    symbol(
        ui,
        p(34., r.center().y),
        if app.reduce {
            i::WAVEFORM_SLASH
        } else {
            i::WAVEFORM
        },
        18.,
        BODY,
    );
    text(ui, 52., r.center().y, "Less motion", "i", 13., BODY, L);
    let knob = rect(x - 57., r.center().y - 9., 32., 18.);
    round(
        ui,
        knob,
        12.,
        if app.reduce { PAPER } else { C::from_gray(56) },
    );
    ui.painter().circle_filled(
        p(
            if app.reduce {
                knob.right() - 9.
            } else {
                knob.left() + 9.
            },
            knob.center().y,
        ),
        6.,
        if app.reduce { BG } else { PAPER },
    );
    if b.clicked() {
        cmd = Some(Act::Reduce);
    }
    let _ = t;
    cmd
}
fn tabs(ui: &Ui, app: &mut App, w: f32) -> Option<Act> {
    let mut cmd = None;
    let busy = app.worker.is_some();
    let cx = w * 0.5;
    let center = rect(cx - 122., 15., 244., 42.);
    round(ui, center, 24., C::from_gray(25));
    frame(ui, center, 23., C::from_gray(41));
    let pos = if app.reduce {
        app.reports as u8 as f32
    } else {
        ui.ctx()
            .animate_bool_with_time(ui.id().with("areas"), app.reports, 0.19)
    };
    round(
        ui,
        rect(center.left() + 4. + 118. * pos, 19., 118., 34.),
        21.,
        C::from_gray(51),
    );
    for (n, (name, glyph)) in [("Check", i::CROSSHAIR), ("Reports", i::FILM_STRIP)]
        .into_iter()
        .enumerate()
    {
        let r = rect(center.left() + 4. + n as f32 * 118., 19., 118., 34.);
        let b = hit(
            ui,
            &mut app.controls,
            if n == 0 { "check_area" } else { "reports_area" },
            r,
            !busy,
        );
        let active = (n == 1) == app.reports;
        let fg = if active || b.hovered() { PAPER } else { QUIET };
        label(ui, r, glyph, name, fg, 13.);
        if b.has_focus() {
            frame(ui, r, 21., LILAC);
        }
        if b.clicked() {
            cmd = Some(Act::Area(n == 1));
        }
    }
    if app.reports || app.page != Page::Home {
        let r = rect(w - 154., 17., 128., 38.);
        let b = hit(ui, &mut app.controls, "new", r, !busy);
        if ctl(ui, &b, r, i::PLUS, "New check", 2, app.reduce) {
            cmd = Some(Act::Home);
        }
    } else {
        symbol(ui, p(w - 115., 36.), i::LOCK_KEY, 15., QUIET);
        text(ui, w - 98., 36., "Local only", "i", 13., QUIET, L);
    }
    cmd
}
fn home(ui: &mut Ui, app: &mut App, area: Rect, t: f32) -> Option<Act> {
    let mut cmd = None;
    let x = area.center().x;
    let height = area.height();
    let scale = (area.width() / 1090.).min(height / 720.).clamp(0.83, 1.25);
    let art = app.hero.get_or_insert_with(|| {
        ui.ctx()
            .load_texture("Optical gates", film_field(), e::TextureOptions::LINEAR)
    });
    let empty = app.reports;
    let motion = if app.reduce {
        1.
    } else {
        ease(app.changed.elapsed().as_secs_f32() / 0.48)
    };
    let y = area.center().y + 17. * scale;
    let extent = area.width().min(height * 1.92);
    let artbox = Rect::from_center_size(
        p(x, y - 146. * scale + (1. - motion) * 21.),
        v(extent, extent * 0.35714),
    );
    let y0 = (t * 0.99).sin() * 3.;
    let field = artbox.translate(v(0., y0));
    footage(ui, art.id(), field, UV, 0.);
    echo(ui, field, t, app.reduce);
    if !empty && app.path_edit {
        text(
            ui,
            x,
            y + 43. * scale,
            "Open a local page",
            "t",
            48. * scale,
            FG,
            MID,
        );
        text(
            ui,
            x,
            y + 97. * scale,
            "One trusted, self-contained HTML file up to 2 MB.",
            "i",
            16. * scale,
            BODY,
            MID,
        );
        let row = rect(x - 289., y + 135. * scale, 578., 48.);
        let field = rect(row.left(), row.top(), 437., 48.);
        app.controls.insert("path_text".into(), field);
        round(ui, field, 13., SOFT);
        let editor = e::TextEdit::singleline(&mut app.path_text)
            .id(ui.id().with("pathform"))
            .char_limit(1024)
            .hint_text("Path to your .html file")
            .font(font("i", 15.))
            .frame(false);
        let q = ui.put(field.shrink2(v(14., 13.)), editor);
        frame(
            ui,
            field,
            13.,
            if q.has_focus() {
                PAPER
            } else {
                C::from_gray(63)
            },
        );
        if q.changed() {
            app.error.clear();
        }
        let enabled = !app.path_text.trim().is_empty();
        if q.lost_focus() && ui.input(|inp| inp.key_pressed(e::Key::Enter)) && enabled {
            cmd = Some(Act::ImportPath);
        }
        let load = rect(field.right() + 12., row.top(), 129., 48.);
        let b = hit(ui, &mut app.controls, "load_file", load, enabled);
        if ctl(
            ui,
            &b,
            load,
            i::ARROW_RIGHT,
            "Open",
            if enabled { 1 } else { 3 },
            app.reduce,
        ) {
            cmd = Some(Act::ImportPath);
        }
        let close = rect(x - 90., row.bottom() + 15., 180., 38.);
        let b = hit(ui, &mut app.controls, "browsing", close, true);
        if ctl(ui, &b, close, i::ARROW_LEFT, "Back", 0, app.reduce) {
            cmd = Some(Act::Home);
        }
        if !app.error.is_empty() {
            text(
                ui,
                x,
                row.bottom() + 73.,
                &fit(ui, &app.error, 640., "i", 13.),
                "i",
                13.,
                HOT,
                MID,
            );
        }
        return cmd;
    }
    let title = if empty {
        "Your first replay awaits."
    } else {
        "Will it stay saved?"
    };
    let face = (53. * scale).min(65.);
    text(ui, x, y + 45. * scale, title, "t", face, FG, MID);
    text(
        ui,
        x,
        y + 100. * scale,
        if empty {
            "Run a local check to save a replay here."
        } else {
            "Trace up to four clicks. See what survives a reload."
        },
        "i",
        17. * scale,
        BODY,
        MID,
    );
    let y1 = y + 161. * scale;
    let a = rect(x - 178., y1 - 24., 162., 48.);
    let b = rect(x - 3., y1 - 24., 181., 48.);
    let q = hit(ui, &mut app.controls, "open", a, true);
    if ctl(ui, &q, a, i::FOLDER_OPEN, "Open HTML", 1, app.reduce) {
        cmd = Some(Act::Open);
    }
    let q = hit(ui, &mut app.controls, "sample", b, true);
    if ctl(ui, &q, b, i::PLAY_CIRCLE, "Try an example", 2, app.reduce) {
        cmd = Some(Act::Example(false));
    }
    let info = if !app.error.is_empty() {
        &app.error
    } else {
        "One trusted HTML file, up to 2 MB"
    };
    text(
        ui,
        x,
        y + 224. * scale,
        info,
        "i",
        14.,
        if !app.error.is_empty() { HOT } else { SUB },
        MID,
    );
    cmd
}
fn loading(ui: &Ui, app: &mut App, area: Rect, t: f32) {
    let x = area.center().x;
    let content = Rect::from_min_max(area.min + v(40., 54.), area.max - v(40., 116.));
    let img = fit_image(content, 16. / 9.);
    let live = app.stream.as_ref();
    let use_previous =
        app.page == Page::Choose && !app.selected.is_empty() && !app.stage.eq("Finding buttons");
    let texture = live.or_else(|| {
        if use_previous {
            app.album.as_ref().and_then(|a| a.pics.first())
        } else {
            None
        }
    });
    if let Some(pic) = texture {
        shadow(ui, img);
        footage(ui, pic.id(), img, UV, 15.);
        if !app.reduce {
            let y = img.top() + img.height() * (t * 0.93).fract();
            for i in 0..42 {
                line(
                    ui,
                    img.left() + 8.,
                    y - i as f32 * 0.5,
                    img.right() - 8.,
                    y - i as f32 * 0.5,
                    tint(ACCENT, (42 - i) as f32 / 155.),
                    1.,
                );
            }
        }
        text(
            ui,
            img.left(),
            img.top() - 20.,
            if live.is_some() {
                "Live capture"
            } else {
                "Selected page"
            },
            "b",
            13.,
            BODY,
            L,
        );
    } else {
        let art = app.hero.get_or_insert_with(|| {
            ui.ctx()
                .load_texture("Optical gates", film_field(), e::TextureOptions::LINEAR)
        });
        let r = fit_image(content, 2.8);
        footage(ui, art.id(), r, UV, 0.);
        echo(ui, r, t, app.reduce);
    }
    let y = area.bottom() - 72.;
    let tw = size(ui, &app.stage, "t", 22.);
    pulse(ui, rect(x - tw / 2. - 114., y - 13., 58., 26.), t, HEAT);
    text(ui, x - 40., y, &app.stage, "t", 22., FG, MID);
    let stop = rect(x + tw / 2. - 15., y - 19., 96., 38.);
    let hit = hit(ui, &mut app.controls, "stop", stop, true);
    if ctl(ui, &hit, stop, i::STOP, "Stop", 2, app.reduce) {
        if let Some(w) = &app.worker {
            w.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        app.stage = "Stopping check".into();
    }
}

fn choose(ui: &mut Ui, app: &mut App, area: Rect, t: f32) -> Option<Act> {
    let album = app.album.as_ref()?;
    let mut cmd = None;
    let rec = &album.rec;
    let depth = rec.actions.len();
    let ordinary = matches!(app.target, Some(Input::Own(_)));
    let ongoing = ordinary && depth > 0;
    let active = !app.selected.is_empty();
    let can_extend = ordinary && depth < 3;
    let extra = if ongoing { 31. } else { 0. };
    let content = Rect::from_min_max(area.min + v(27., 84. + extra), area.max - v(27., 127.));
    let view = fit_image(content, 16. / 9.);
    let header = if rec.choices.is_empty() {
        "No available buttons".to_owned()
    } else if !active && ongoing {
        format!("Choose step {}", depth + 1)
    } else if !active {
        "Choose a button".to_owned()
    } else if can_extend && app.expected.trim().is_empty() {
        "Add a step or check the result".to_owned()
    } else {
        "Set the expected text".to_owned()
    };
    let g = if active {
        i::CHECK_CIRCLE
    } else {
        i::CURSOR_CLICK
    };
    let y = area.top() + 40.;
    symbol(
        ui,
        p(view.left() + 15., y),
        g,
        29.,
        if active { PASS } else { FG },
    );
    text(ui, view.left() + 42., y, &header, "t", 27., FG, L);
    let usable = (view.width() - 65. - size(ui, &header, "t", 27.)).max(0.);
    text(
        ui,
        view.right(),
        y,
        &fit(ui, &rec.file, usable, "i", 14.),
        "i",
        14.,
        QUIET,
        R,
    );
    if ongoing {
        let line_y = y + 39.;
        let undo = rect(view.right() - 127., line_y - 17., 127., 34.);
        let but = hit(ui, &mut app.controls, "undo", undo, true);
        if ctl(ui, &but, undo, i::ARROW_LEFT, "Undo step", 2, app.reduce) {
            cmd = Some(Act::Rewind(depth - 1));
        }
        let length = (view.width() - 146.) / depth as f32;
        let mut start = view.left() + 4.;
        for (n, step) in rec.actions.iter().enumerate() {
            let label = fit(ui, &step.label, (length - 67.).max(23.), "b", 13.);
            let tw = size(ui, &label, "b", 13.);
            let zone = rect(start - 3., line_y - 15., tw + 39., 30.);
            let b = hit(ui, &mut app.controls, &format!("undo_to_{n}"), zone, true);
            if b.hovered() || b.has_focus() {
                round(ui, zone, 9., C::from_gray(37));
            }
            ui.painter()
                .circle_filled(p(start + 10., line_y), 10., C::from_rgb(43, 36, 60));
            text(
                ui,
                start + 10.,
                line_y,
                &format!("{}", n + 1),
                "b",
                12.,
                LILAC,
                MID,
            );
            text(
                ui,
                start + 29.,
                line_y,
                &label,
                "b",
                13.,
                if b.hovered() { PAPER } else { BODY },
                L,
            );
            let clicked = b.clicked();
            b.on_hover_text(format!("Return to step {}: {}", n + 1, step.label));
            if clicked {
                cmd = Some(Act::Rewind(n));
            }
            start += tw + 42.;
            if n + 1 != depth {
                symbol(ui, p(start + 5., line_y), i::CARET_RIGHT, 13., QUIET);
                start += 20.;
            }
        }
    }
    shadow(ui, view);
    footage(ui, album.pics[0].id(), view, UV, 14.);
    for (n, choice) in rec.choices.iter().enumerate() {
        let r = pts(view, choice.box4);
        let b = hit(ui, &mut app.controls, &format!("button{n}"), r, true);
        let selection = choice.label == app.selected;
        // Adjacent controls may have no gap. Inset quiet guides; keep the
        // active target legible without drawing over its neighbour's text.
        let active = selection || b.hovered() || b.has_focus();
        let lambda = if app.reduce { 0. } else { (t * 3.).sin() };
        let radius = (r.height() * 0.15).clamp(3., 8.);
        let rr = if active {
            r.expand(1.75)
        } else {
            r.shrink((1.6 + lambda * 0.45).min(r.height() * 0.1))
        };
        if active {
            ui.painter().rect_stroke(
                rr,
                radius,
                Stroke::new(1.5_f32, tint(ACCENT, 0.77)),
                StrokeKind::Outside,
            );
        }
        let alpha = if active {
            1.
        } else if app.selected.is_empty() {
            0.78
        } else {
            0.33
        };
        mark_box(ui, rr, tint(ACCENT, alpha), if active { 2.7 } else { 1.8 });
        if selection {
            let at = p(
                rr.right().min(view.right() - 8.),
                rr.top().max(view.top() + 8.),
            );
            ui.painter().circle_filled(at, 11., ACCENT);
            symbol(ui, at, i::CHECK_FAT, 13., BG);
            if !app.reduce {
                let pulse = app.step_at.elapsed().as_secs_f32() / 0.43;
                if pulse < 1. {
                    mark_box(
                        ui,
                        rr.expand(28. * ease(pulse)),
                        tint(ACCENT, 1. - pulse),
                        2.,
                    );
                }
            }
        }
        if b.clicked() {
            cmd = Some(Act::Choose(choice.label.clone()));
        }
    }
    let y = area.bottom() - 74.;
    let x = area.center().x;
    if rec.choices.is_empty() {
        text(
            ui,
            x,
            y - 14.,
            if ongoing {
                "Undo the last step to check the result of that click."
            } else {
                "Choose an enabled button with unique visible text."
            },
            "i",
            15.,
            BODY,
            MID,
        );
        let r = rect(x - 79., y + 8., 158., 39.);
        let b = hit(ui, &mut app.controls, "another", r, true);
        if ctl(ui, &b, r, i::FOLDER_OPEN, "Another file", 1, app.reduce) {
            cmd = Some(Act::Open);
        }
    } else if !active {
        let caption = if rec.choices.len() == 1 {
            "Select the highlighted button on the page."
        } else {
            "Select a highlighted button on the page."
        };
        symbol(
            ui,
            p(x - size(ui, caption, "i", 16.) / 2. - 16., y - 5.),
            i::MOUSE_LEFT_CLICK,
            22.,
            HEAT,
        );
        text(ui, x + 10., y - 5., caption, "i", 16., BODY, MID);
    } else {
        let available = (area.width() - 54.).min(if can_extend { 945. } else { 816. });
        let left = x - available * 0.5;
        let src_w = available * if can_extend { 0.242 } else { 0.275 };
        let mut ex = left + src_w + 45.;
        text(
            ui,
            left,
            y - 26.,
            &format!("After step {}", depth + 1),
            "i",
            13.,
            QUIET,
            L,
        );
        text_short(ui, left, y + 8., &app.selected, src_w - 7., "b", 17., PAPER);
        if can_extend {
            let add = rect(left + src_w + 3., y - 13., 132., 44.);
            let ready = app.expected.trim().is_empty();
            let btn = hit(ui, &mut app.controls, "append", add, ready);
            if ctl(
                ui,
                &btn,
                add,
                i::PLUS,
                "Add step",
                if ready { 2 } else { 3 },
                app.reduce,
            ) {
                cmd = Some(Act::Append);
            }
            if ready {
                btn.on_hover_text("Preview this click, then choose the next button.");
            }
            text(ui, add.right() + 25., y + 8., "or", "i", 13., QUIET, MID);
            ex = add.right() + 49.;
        } else {
            symbol(ui, p(left + src_w + 13., y + 7.), i::ARROW_RIGHT, 20., SUB);
        }
        let edit_w = left + available - 160. - 17. - ex;
        text(
            ui,
            ex,
            y - 26.,
            "Text that should survive reload",
            "i",
            13.,
            QUIET,
            L,
        );
        let edit = rect(ex, y - 13., edit_w, 44.);
        app.controls.insert("entry".into(), edit);
        round(ui, edit, 11., C::from_gray(29));
        let editor = e::TextEdit::singleline(&mut app.expected)
            .id(ui.id().with("assertion"))
            .char_limit(72)
            .hint_text("Exact new label")
            .font(font("i", 16.))
            .frame(false);
        let field = ui.put(edit.shrink2(v(12., 11.)), editor);
        frame(
            ui,
            edit,
            11.,
            if field.has_focus() {
                PAPER
            } else {
                C::from_gray(52)
            },
        );
        if field.changed() {
            app.error.clear();
        }
        let enabled = !app.expected.trim().is_empty();
        if field.lost_focus() && ui.input(|i| i.key_pressed(e::Key::Enter)) && enabled {
            cmd = Some(Act::Run);
        }
        let run = rect(left + available - 160., y - 13., 160., 44.);
        let b = hit(ui, &mut app.controls, "run", run, enabled);
        if ctl(
            ui,
            &b,
            run,
            i::PLAY,
            "Run check",
            if enabled { 1 } else { 3 },
            app.reduce,
        ) {
            cmd = Some(Act::Run);
        }
        if !app.error.is_empty() {
            text(
                ui,
                x,
                area.bottom() - 19.,
                &fit(ui, &app.error, available, "i", 13.),
                "i",
                13.,
                HOT,
                MID,
            );
        }
    }
    cmd
}
fn secondary_tabs(ui: &Ui, app: &mut App, cx: f32, y: f32) -> Option<Act> {
    let mut cmd = None;
    let mut x = cx;
    for (n, (view, glyph, title)) in [
        (View::Replay, i::FILM_STRIP, "Replay"),
        (View::Difference, i::COLUMNS, "Compare"),
        (View::Receipt, i::FILE_TEXT, "Evidence"),
    ]
    .into_iter()
    .enumerate()
    {
        let width = if n == 0 { 101. } else { 112. };
        let r = rect(x, y - 18., width, 36.);
        let q = hit(ui, &mut app.controls, &format!("tab{n}"), r, true);
        let selected = app.view == view;
        if selected || q.hovered() {
            round(
                ui,
                r,
                18.,
                if selected {
                    C::from_gray(49)
                } else {
                    C::from_gray(30)
                },
            );
        }
        if q.has_focus() {
            frame(ui, r, 18., LILAC);
        }
        label(
            ui,
            r,
            glyph,
            title,
            if selected || q.hovered() { FG } else { QUIET },
            13.,
        );
        if q.clicked() {
            cmd = Some(Act::Tab(view));
        }
        x += width + 5.;
    }
    cmd
}
fn difference(ui: &Ui, app: &mut App, area: Rect, album: &Album, pass: bool) {
    let view = fit_image(
        Rect::from_min_max(area.min + v(0., 34.), area.max),
        16. / 9.,
    );
    let hit = ui
        .interact(view, ui.id().with("crossfade"), Sense::click_and_drag())
        .on_hover_cursor(e::CursorIcon::ResizeHorizontal);
    app.controls.insert("wipe".into(), view);
    if hit.dragged() || hit.clicked() {
        if let Some(ptr) = hit.interact_pointer_pos() {
            app.divider = ((ptr.x - view.left()) / view.width()).clamp(0.02, 0.98);
        }
    }
    if hit.has_focus() {
        frame(ui, view.expand(4.), 16., LILAC);
    }
    let cut = view.left() + view.width() * app.divider;
    shadow(ui, view);
    footage(ui, album.pics[album.rec.end()].id(), view, UV, 13.);
    let clipped = ui
        .painter()
        .with_clip_rect(Rect::from_min_max(view.min, p(cut, view.bottom())));
    let before = Rect::from_min_max(view.min, p(cut, view.bottom()));
    clipped.image(
        album.pics[album.rec.final_click()].id(),
        before,
        rect(0., 0., app.divider, 1.),
        C::WHITE,
    );
    line(
        ui,
        cut + 1.,
        view.top(),
        cut + 1.,
        view.bottom(),
        C::from_black_alpha(190),
        3.,
    );
    line(ui, cut, view.top(), cut, view.bottom(), PAPER, 1.6);
    let cy = view.center().y;
    ui.painter().circle_filled(p(cut, cy), 20., BG);
    symbol(ui, p(cut, cy), i::ARROWS_HORIZONTAL, 21., PAPER);
    let y = view.top() - 20.;
    for (l, name, ink, ii) in [
        (
            view.left() - 4.,
            if album.rec.final_click() > 1 {
                "After final click"
            } else {
                "After click"
            },
            PAPER,
            1,
        ),
        (
            view.right() - 111.,
            "After reload",
            if pass { PASS } else { HOT },
            2,
        ),
    ] {
        symbol(
            ui,
            p(l + 17., y),
            if ii == 1 {
                i::CURSOR_CLICK
            } else {
                i::ARROW_CLOCKWISE
            },
            15.,
            ink,
        );
        text(ui, l + 31., y, name, "b", 12., ink, L);
    }
}
fn receipt(ui: &Ui, album: &Album, area: Rect, pass: bool) {
    let center = area.center();
    let w = area.width().min(910.);
    let l = center.x - w / 2.;
    let r = l + w;
    let y = center.y - ((area.height() - 10.) / 2.).min(231.);
    let observation = album.rec.frames[album.rec.end()]
        .observed_ms
        .map(|ms| format!(" at {:0.2}s", ms as f32 / 1000.))
        .unwrap_or_default();
    let headline = format!(
        "After reload: {}{}",
        if pass { "visible" } else { "not visible" },
        observation
    );
    let color = if pass { PASS } else { HEAT };
    text(ui, l, y + 18., &headline, "t", 23., FG, L);
    text(ui, r, y + 18., "Capture times", "i", 13., QUIET, R);
    let count = album.rec.frames.len();
    let b = (w - 16. * (count - 1) as f32) / count as f32;
    let h = (b * 0.5625).min(area.height() * 0.34);
    let y1 = y + 44.;
    for (n, frame_info) in album.rec.frames.iter().enumerate() {
        let xx = l + (b + 16.) * n as f32;
        let thumbnail = fit_image(rect(xx, y1, b, h), 16. / 9.);
        footage(ui, album.pics[n].id(), thumbnail, UV, 9.);
        let shift = if frame_info.visible { 13. } else { 31. };
        let x = xx + b * 0.50;
        let cy = y1 + h + shift;
        let line_color = if n == album.rec.end() { color } else { QUIET };
        if n != 0 {
            let py = y1
                + h
                + if album.rec.frames[n - 1].visible {
                    13.
                } else {
                    31.
                };
            line(ui, x - b - 16. + 4., py, x - 4., cy, line_color, 1.6);
        }
        ui.painter().circle_filled(p(x, cy), 4.5, line_color);
        let ts = fit(ui, album.rec.step_caption(n), b - 5., "b", 13.);
        text(ui, x, y1 + h + 52., &ts, "b", 13., FG, MID);
        text(
            ui,
            x,
            y1 + h + 70.,
            &format!("{:.2}s", frame_info.ms as f32 / 1000.),
            "m",
            12.,
            QUIET,
            MID,
        );
    }
    let btm = y1 + h + 88.;
    line(ui, l, btm, r, btm, LINE, 1.);
    let steps = [
        (
            "Check",
            format!("{}  →  {}", album.rec.path_caption(), album.rec.expected),
        ),
        ("Chromium", format!("{}   /   960 × 540", album.rec.browser)),
        ("Source SHA-256", album.rec.source.clone()),
    ];
    for (n, (k, val)) in steps.iter().enumerate() {
        let y = btm + 24. + n as f32 * 29.;
        text(ui, l, y, k, "i", 13., QUIET, L);
        text_short(
            ui,
            l + 131.,
            y,
            val,
            w - 134.,
            if n == 2 { "m" } else { "i" },
            if n == 2 { 12. } else { 14. },
            FG,
        );
    }
    text(
        ui,
        l,
        btm + 119.,
        &format!(
            "Receipt and all {} captures matched their saved hashes.",
            count
        ),
        "i",
        13.,
        QUIET,
        L,
    );
}

fn film(ui: &Ui, app: &mut App, area: Rect, album: &Album, pass: bool, t: f32) -> Option<Act> {
    let mut cmd = None;
    let frame_index = app.frame;
    let col = if pass { PASS } else { HEAT };
    let focus = focus(album);
    let details = (area.width() * 0.28).clamp(207., 352.);
    let space = if area.width() < 890. { 21. } else { 32. };
    let boxarea = Rect::from_min_max(area.min, p(area.right() - details - space, area.bottom()));
    let view = fit_image(boxarea, 16. / 9.);
    let mut left = area.right() - details;
    if view.right() < left - 40. {
        left = view.right() + 40.;
    }
    let lens_width = (details + 12.).min(area.right() - left);
    let visible = album.rec.frames[frame_index].visible;
    // Each pre-click frame uses the actual target geometry from this
    // step, not the coordinates of the last button in the journey.
    let final_press = album.rec.final_click();
    let before_press = frame_index < final_press;
    let target = album
        .rec
        .actions
        .get(frame_index)
        .map(|b| b.box4)
        .or_else(|| {
            album
                .rec
                .choices
                .iter()
                .find(|b| b.label == album.rec.label)
                .map(|b| b.box4)
        });
    let related = if before_press {
        target
    } else {
        album.rec.frames[frame_index].region.or(focus).or(target)
    };
    let pt = app.step_at.elapsed().as_secs_f32();
    let push = if app.reduce { 1. } else { ease(pt / 0.48) };
    let zoom = if app.zoom {
        1. + 1.35 * push
    } else if app.play.is_some() && !app.reduce {
        1. + (if before_press { 0.13 } else { 0.38 }) * ease(pt / 1.23)
    } else {
        1.
    };
    let crop = related.map(|b| uv_wide(b, zoom)).unwrap_or(UV);
    shadow(ui, view);
    footage(ui, album.pics[frame_index].id(), view, crop, 15.);
    let b = hit(ui, &mut app.controls, "zoom", view, true);
    if b.has_focus() {
        frame(ui, view.expand(3.), 17., LILAC);
    }
    if b.clicked() {
        cmd = Some(Act::Zoom);
    }
    if let Some(box4) = if before_press {
        target
    } else {
        album.rec.frames[frame_index].region.or(focus)
    } {
        let mut r = target_rect(view, crop, box4);
        let k = if app.reduce {
            0.
        } else if app.play.is_some() {
            (1. - push) * 16.
        } else {
            (1. - push) * 8.
        };
        r = r.expand(6. + k).intersect(view.shrink(6.));
        if r.is_positive() {
            let hot = if before_press {
                LILAC
            } else if visible {
                C::from_rgb(79, 75, 227)
            } else {
                ACCENT
            };
            mark_box(ui, r.expand(1.), tint(PAPER, 0.77), 4.);
            mark_box(ui, r, hot, 2.7);
            if app.play.is_some() && before_press {
                let at = r.center();
                let grow = if app.reduce {
                    0.2
                } else {
                    (pt * 0.89).clamp(0., 1.)
                };
                ui.painter().circle_stroke(
                    at,
                    9. + grow * 21.,
                    Stroke::new(2.0_f32, tint(HEAT, 1. - grow)),
                );
                symbol(ui, at + v(5., 5.), i::CURSOR, 26., HEAT);
            }
        }
    }
    if let Some(region) = focus {
        let mut uv = focus_uv(region, 2.85);
        if let Some(reloaded) = album.rec.frames[album.rec.end()].region {
            if reloaded != region {
                let left = region[0].min(reloaded[0]);
                let top = region[1].min(reloaded[1]);
                uv = focus_uv(
                    [
                        left,
                        top,
                        (reloaded[0] + reloaded[2]).max(region[0] + region[2]) - left,
                        (reloaded[1] + reloaded[3]).max(region[1] + region[3]) - top,
                    ],
                    2.85,
                );
            }
        }
        let ar = uv.width() / uv.height() * 16. / 9.;
        let lens_h = (lens_width / ar).min((view.height() - 159.) * 0.5).max(43.);
        let total = 2. * lens_h + 136.;
        let mut y = area.center().y - total * 0.5;
        let label = fit(ui, &app.expected, lens_width, "b", 16.);
        text(ui, left, y + 4., &label, "b", 16., PAPER, L);
        y += 38.;
        for (n, title, color) in [
            (
                1,
                if final_press == 1 {
                    "After click"
                } else {
                    "After final click"
                },
                PAPER,
            ),
            (2, "After reload", col),
        ] {
            let source_index = if n == 1 { final_press } else { album.rec.end() };
            let on = frame_index == source_index;
            let tag = if n == 1 {
                i::CURSOR_CLICK
            } else {
                i::ARROW_CLOCKWISE
            };
            symbol(
                ui,
                p(left + 8., y + 4.),
                tag,
                17.,
                if on { color } else { QUIET },
            );
            text(
                ui,
                left + 24.,
                y + 4.,
                title,
                "i",
                13.,
                if on { color } else { BODY },
                L,
            );
            let state = if album.rec.frames[source_index].visible {
                "Visible"
            } else {
                "Absent"
            };
            text(
                ui,
                left + lens_width,
                y + 4.,
                state,
                "b",
                12.,
                if n == 2 { color } else { QUIET },
                R,
            );
            let image = fit_image(rect(left, y + 23., lens_width, lens_h), ar);
            let q = hit(ui, &mut app.controls, &format!("lens{n}"), image, true);
            footage(ui, album.pics[source_index].id(), image, uv, 11.);
            if on || q.hovered() || q.has_focus() {
                frame(ui, image.expand(3.), 14., if n == 1 { LILAC } else { col });
                if !app.reduce {
                    let p = 1. + (t * 2.).sin() * 0.2;
                    ui.painter().circle_filled(
                        e::pos2(image.left() - 8., image.center().y),
                        2.1 * p,
                        color,
                    );
                }
            }
            if q.clicked() {
                cmd = Some(Act::Step(source_index));
            }
            y += lens_h + 52.;
        }
        if let Some(ms) = album.rec.frames[album.rec.end()].observed_ms {
            text(
                ui,
                left,
                y - 6.,
                &format!("Checked {:0.1}s after reload", ms as f32 / 1000.),
                "i",
                12.,
                QUIET,
                L,
            );
        }
    } else {
        let m = area.center().y;
        text(ui, left, m - 52., "Expected text", "i", 14., QUIET, L);
        para(ui, left, m - 30., details, &app.expected, 16., PAPER, true);
        text(
            ui,
            left,
            m + 42.,
            "No region in this receipt.",
            "i",
            13.,
            QUIET,
            L,
        );
    }
    cmd
}
fn transport(ui: &Ui, app: &mut App, album: &Album, area: Rect, pass: bool) -> Option<Act> {
    let mut cmd = None;
    let y = area.bottom() - 58.;
    let button = rect(area.left(), y - 22., 44., 44.);
    let b = hit(ui, &mut app.controls, "play", button, true);
    if ctl(
        ui,
        &b,
        button,
        if app.play.is_some() {
            i::PAUSE
        } else {
            i::PLAY
        },
        "",
        1,
        app.reduce,
    ) {
        cmd = Some(Act::Play);
    }
    let gap = 10.;
    let offset = area.left() + 65.;
    let count = album.rec.frames.len();
    let w = (area.right() - offset - gap * (count - 1) as f32) / count as f32;
    for n in 0..count {
        let x = offset + (w + gap) * n as f32;
        let zone = rect(x, y - 32., w, 72.);
        let q = hit(ui, &mut app.controls, &format!("step{n}"), zone, true);
        let chosen = n == app.frame;
        let color = if n != album.rec.end() {
            PAPER
        } else if pass {
            PASS
        } else {
            HEAT
        };
        if q.hovered() || q.has_focus() {
            round(ui, zone, 10., C::from_gray(27));
        }
        let ms = album.rec.frames[n].ms;
        let caption = album.rec.step_caption(n);
        let icon = if n == 0 {
            i::BROWSER
        } else if n == album.rec.end() {
            i::ARROW_CLOCKWISE
        } else {
            i::CURSOR_CLICK
        };
        let textcol = if chosen { color } else { QUIET };
        let a = x + 9.;
        symbol(ui, p(a + 7., y - 8.), icon, 17., textcol);
        let compact = w < 222.;
        text_short(
            ui,
            a + 22.,
            y - 8.,
            caption,
            w - if compact { 37. } else { 95. },
            "b",
            if w < 158. { 12. } else { 13. },
            textcol,
        );
        text(
            ui,
            if compact { x + 8. } else { x + w - 8. },
            if compact { y + 33. } else { y - 8. },
            &format!("{:0.2}s", ms as f32 / 1000.),
            "m",
            11.5,
            textcol,
            if compact { L } else { R },
        );
        let progress = if n < app.frame {
            1.
        } else if chosen {
            app.play
                .map(|p| (p.elapsed().as_secs_f32() / 1.25 - n as f32).clamp(0., 1.))
                .unwrap_or(1.)
        } else {
            0.
        };
        let base = rect(x + 6., y + 13., w - 12., 4.);
        round(ui, base, 2., C::from_gray(48));
        if progress > 0.01 {
            round(
                ui,
                rect(base.left(), base.top(), base.width() * progress, 4.),
                2.,
                if chosen { color } else { C::from_gray(98) },
            );
        }
        if chosen {
            ui.painter().circle_filled(
                p(base.left() + base.width() * progress, y + 15.),
                4.8,
                color,
            );
        }
        if q.clicked() {
            cmd = Some(Act::Step(n));
        }
        if compact {
            q.on_hover_text(caption);
        }
    }
    cmd
}
fn report(ui: &Ui, app: &mut App, area: Rect, t: f32) -> Option<Act> {
    let album = app.album.clone()?;
    let pass = album.rec.passed();
    let mut cmd = None;
    let left = area.left() + 32.;
    let right = area.right() - 32.;
    let y = area.top() + 43.;
    let (icon, status, c) = if pass {
        (i::CHECK_CIRCLE, "Visible on reload", PASS)
    } else {
        (i::X_CIRCLE, "Missing after reload", HEAT)
    };
    let y0 = y + 1.;
    symbol(ui, p(left + 16., y0), icon, 34., c);
    text(ui, left + 42., y0, status, "t", 32., PAPER, L);
    let file_at = left + 65. + size(ui, status, "t", 32.);
    let source = fit(ui, &album.rec.file, right - file_at - 339., "i", 14.);
    if !source.is_empty() {
        text(ui, file_at, y0, &source, "i", 14., QUIET, L);
    }
    if let Some(tgt) = &app.target {
        let fixed = matches!(tgt, Input::Example(false)) && !pass;
        let second = if fixed { 180. } else { 132. };
        let b2 = rect(right - second, y - 20., second, 40.);
        let b1 = rect(b2.left() - 129., y - 20., 122., 40.);
        let q = hit(ui, &mut app.controls, "rerun", b1, true);
        if ctl(
            ui,
            &q,
            b1,
            i::ARROW_CLOCKWISE,
            if app.file_changed {
                "Test edit"
            } else {
                "Run again"
            },
            if fixed { 0 } else { 1 },
            app.reduce,
        ) {
            cmd = Some(Act::Run);
        }
        let q = hit(
            ui,
            &mut app.controls,
            if fixed { "fixed" } else { "edit" },
            b2,
            true,
        );
        if ctl(
            ui,
            &q,
            b2,
            if fixed {
                i::ARROW_RIGHT
            } else {
                i::PENCIL_SIMPLE
            },
            if fixed {
                "Try fixed example"
            } else {
                "Edit check"
            },
            if fixed { 1 } else { 2 },
            app.reduce,
        ) {
            cmd = Some(if fixed { Act::Fixed } else { Act::Back });
        }
    } else {
        let b = rect(right - 158., y - 20., 158., 40.);
        let q = hit(ui, &mut app.controls, "reopen", b, true);
        if ctl(ui, &q, b, i::FOLDER_OPEN, "Reopen file", 1, app.reduce) {
            cmd = Some(Act::Open);
        }
    }
    let y2 = y + 56.;
    if let Some(q) = secondary_tabs(ui, app, left, y2) {
        cmd = Some(q);
    }
    let tip = match app.view {
        View::Replay => "",
        View::Difference => "Drag the divider",
        View::Receipt => "Original frames",
    };
    if app.file_changed {
        let cue = rect(right - 308., y2 - 18., 308., 36.);
        round(ui, cue, 11., C::from_rgb(53, 30, 24));
        label(
            ui,
            cue,
            i::FILE_HTML,
            "File edited outside Hardcase",
            HOT,
            14.,
        );
    } else if app.view == View::Replay {
        let b = rect(right - 123., y2 - 18., 123., 36.);
        let q = hit(ui, &mut app.controls, "zoom_tool", b, true);
        if ctl(
            ui,
            &q,
            b,
            if app.zoom {
                i::MAGNIFYING_GLASS_MINUS
            } else {
                i::MAGNIFYING_GLASS_PLUS
            },
            if app.zoom { "Zoom out" } else { "Zoom in" },
            0,
            app.reduce,
        ) {
            cmd = Some(Act::Zoom);
        }
    } else {
        text(ui, right, y2, tip, "i", 13., QUIET, R);
    }
    let canvas = Rect::from_min_max(p(left, area.top() + 133.), p(right, area.bottom() - 106.));
    let new = match app.view {
        View::Replay => film(ui, app, canvas, &album, pass, t),
        View::Difference => {
            difference(ui, app, canvas, &album, pass);
            None
        }
        View::Receipt => {
            receipt(ui, &album, canvas, pass);
            None
        }
    };
    if new.is_some() {
        cmd = new;
    }
    if let Some(a) = transport(
        ui,
        app,
        &album,
        Rect::from_min_max(p(left, area.top()), p(right, area.bottom())),
        pass,
    ) {
        cmd = Some(a);
    }
    cmd
}
impl App {
    pub(super) fn draw(&mut self, ui: &mut Ui, w: f32, h: f32) -> Option<Act> {
        self.controls.clear();
        let t = time(ui, self.reduce);
        let mut cmd = None;
        let sidebar = if w < 1260. { 209. } else { 217. };
        let side = if self.sidebar { sidebar } else { 0. };
        let header = 72.;
        round(ui, rect(0., 0., w, h), 0., BG);
        if self.sidebar {
            round(ui, rect(0., 0., side, h), 0., C::from_rgb(19, 19, 21));
            line(ui, side, 0., side, h, LINE, 1.);
        }
        let at = if self.sidebar { side - 41. } else { 171. };
        folded_h(ui, &self.mark, p(33., 36.), 23.);
        text(ui, 56., 36., "Hardcase", "t", 20., FG, L);
        let icon = rect(at - 7., 17., 38., 38.);
        let toggle = hit(
            ui,
            &mut self.controls,
            "sidebar",
            icon,
            self.worker.is_none(),
        );
        if ctl(
            ui,
            &toggle,
            icon,
            if self.sidebar {
                i::SIDEBAR_SIMPLE
            } else {
                i::SIDEBAR
            },
            "",
            0,
            self.reduce,
        ) {
            cmd = Some(Act::Sidebar);
        }
        if let Some(x) = tabs(ui, self, w) {
            cmd = Some(x);
        }
        let area = rect(side, header, w - side, h - header);
        line(ui, side, header, w, header, LINE, 1.);
        if self.sidebar {
            if let Some(a) = browse(ui, self, h, side, t) {
                cmd = Some(a);
            }
        }
        if self.worker.is_some() {
            loading(ui, self, area, t);
            return None;
        }
        let inner = match self.page {
            Page::Home => home(ui, self, area, t),
            Page::Choose => choose(ui, self, area, t),
            Page::Result => report(ui, self, area, t),
        };
        inner.or(cmd)
    }
}
