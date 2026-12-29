use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UiIcon {
    Home,
    Window,
    Download,
    Usb,
    Search,
    Lock,
    Pulse,
    Disk,
    Shield,
    Gear,
    Help,
    Sun,
    Moon,
}

/// Renders crisp SF-Symbols-style vector icons via `egui::Painter` (zero broken Unicode emojis).
#[inline(never)]
pub fn paint_icon(painter: &egui::Painter, rect: egui::Rect, icon: UiIcon, color: egui::Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let st = egui::Stroke::new((r * 0.24).clamp(1.3, 2.0), color);
    match icon {
        UiIcon::Home | UiIcon::Window => {
            let g = r * 0.16;
            let s = r - g;
            let rnd = egui::Rounding::same(if icon == UiIcon::Home { 2.0 } else { 1.0 });
            for (dx, dy) in [(-r, -r), (g, -r), (-r, g), (g, g)] {
                let b = egui::Rect::from_min_size(c + egui::vec2(dx, dy), egui::vec2(s, s));
                if icon == UiIcon::Window {
                    painter.rect_filled(b, rnd, color);
                } else {
                    painter.rect_stroke(b, rnd, st);
                }
            }
        }
        UiIcon::Download => {
            painter.line_segment([c + egui::vec2(0.0, -r), c + egui::vec2(0.0, r * 0.45)], st);
            painter.line_segment(
                [c + egui::vec2(-r * 0.45, 0.0), c + egui::vec2(0.0, r * 0.5)],
                st,
            );
            painter.line_segment(
                [c + egui::vec2(r * 0.45, 0.0), c + egui::vec2(0.0, r * 0.5)],
                st,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-r * 0.75, r * 0.85),
                    c + egui::vec2(r * 0.75, r * 0.85),
                ],
                st,
            );
        }
        UiIcon::Usb => {
            let body = egui::Rect::from_center_size(
                c + egui::vec2(0.0, r * 0.18),
                egui::vec2(r * 1.15, r * 1.25),
            );
            painter.rect_stroke(body, egui::Rounding::same(2.5), st);
            let plug = egui::Rect::from_center_size(
                c + egui::vec2(0.0, -r * 0.72),
                egui::vec2(r * 0.65, r * 0.48),
            );
            painter.rect_stroke(plug, egui::Rounding::same(1.0), st);
        }
        UiIcon::Search => {
            let lc = c + egui::vec2(-r * 0.18, -r * 0.18);
            painter.circle_stroke(lc, r * 0.62, st);
            painter.line_segment(
                [
                    lc + egui::vec2(r * 0.44, r * 0.44),
                    c + egui::vec2(r * 0.88, r * 0.88),
                ],
                st,
            );
        }
        UiIcon::Lock => {
            let body = egui::Rect::from_center_size(
                c + egui::vec2(0.0, r * 0.25),
                egui::vec2(r * 1.35, r * 1.05),
            );
            painter.rect_stroke(body, egui::Rounding::same(2.5), st);
            painter.circle_stroke(c + egui::vec2(0.0, -r * 0.35), r * 0.42, st);
        }
        UiIcon::Pulse => {
            let pts = [
                c + egui::vec2(-r, 0.0),
                c + egui::vec2(-r * 0.45, 0.0),
                c + egui::vec2(-r * 0.18, -r * 0.75),
                c + egui::vec2(r * 0.2, r * 0.7),
                c + egui::vec2(r * 0.5, 0.0),
                c + egui::vec2(r, 0.0),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
        }
        UiIcon::Disk => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 1.65, r * 1.15));
            painter.rect_stroke(box_r, egui::Rounding::same(3.0), st);
            painter.circle_filled(c + egui::vec2(r * 0.45, 0.0), r * 0.18, color);
            painter.line_segment(
                [c + egui::vec2(-r * 0.5, 0.0), c + egui::vec2(r * 0.1, 0.0)],
                st,
            );
        }
        UiIcon::Shield => {
            let pts = [
                c + egui::vec2(0.0, -r * 0.9),
                c + egui::vec2(r * 0.78, -r * 0.5),
                c + egui::vec2(r * 0.65, r * 0.35),
                c + egui::vec2(0.0, r * 0.92),
                c + egui::vec2(-r * 0.65, r * 0.35),
                c + egui::vec2(-r * 0.78, -r * 0.5),
                c + egui::vec2(0.0, -r * 0.9),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
        }
        UiIcon::Gear => {
            painter.circle_stroke(c, r * 0.55, st);
            painter.circle_filled(c, r * 0.18, color);
            for i in 0..6 {
                let a = (i as f32) * std::f32::consts::TAU / 6.0;
                let dir = egui::vec2(a.cos(), a.sin());
                painter.line_segment([c + dir * (r * 0.6), c + dir * (r * 0.92)], st);
            }
        }
        UiIcon::Help => {
            // Crisp circled question mark '?'
            painter.circle_stroke(c, r * 0.88, st);
            let mut hook = Vec::with_capacity(9);
            let hc = c + egui::vec2(0.0, -r * 0.24);
            let hr = r * 0.28;
            for i in 0..=8 {
                let a = std::f32::consts::PI * (1.05 - (i as f32 / 8.0) * 1.45);
                hook.push(hc + egui::vec2(a.cos(), -a.sin()) * hr);
            }
            hook.push(c + egui::vec2(0.0, r * 0.14));
            painter.add(egui::Shape::line(hook, st));
            painter.circle_filled(c + egui::vec2(0.0, r * 0.46), r * 0.13, color);
        }
        UiIcon::Sun => {
            painter.circle_stroke(c, r * 0.42, st);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::TAU / 8.0;
                let dir = egui::vec2(a.cos(), a.sin());
                painter.line_segment([c + dir * (r * 0.66), c + dir * (r * 0.96)], st);
            }
        }
        UiIcon::Moon => {
            // Mathematically clean crescent moon (exact circle-circle intersection, zero self-crossing)
            // Outer circle: center (0,0), R = 0.85*r; Inner cutout: center (0.45*r, -0.35*r), r2 = 0.72*r
            let outer_r = r * 0.85;
            let ic = c + egui::vec2(r * 0.45, -r * 0.35);
            let inner_r = r * 0.72;
            let mut pts = Vec::with_capacity(30);
            // Outer arc from ~0.18 rad (right-bottom horn) clockwise through bottom/left to ~-1.50 rad (top horn)
            for i in 0..=16 {
                let a = 0.18 + (i as f32 / 16.0) * (std::f32::consts::TAU - 1.68);
                pts.push(c + egui::vec2(a.cos(), a.sin()) * outer_r);
            }
            // Inner arc back from top horn (~2.35 rad around ic) to right-bottom horn (~1.15 rad around ic)
            for i in 0..=12 {
                let a = 2.35 - (i as f32 / 12.0) * 1.20;
                pts.push(ic + egui::vec2(a.cos(), a.sin()) * inner_r);
            }
            painter.add(egui::Shape::closed_line(pts, st));
        }
    }
}

/// Renders an Apple macOS System Settings solid-colored squircle icon badge (`22×22` or larger)
/// with a crisp white SF-Symbols-style vector icon inside.
#[inline(never)]
pub fn paint_squircle_badge(
    painter: &egui::Painter,
    rect: egui::Rect,
    icon: UiIcon,
    bg_color: egui::Color32,
) {
    let rnd = egui::Rounding::same(rect.width().min(rect.height()) * 0.27);
    painter.rect_filled(rect, rnd, bg_color);
    // Subtle top specular highlight inside the squircle (macOS Sequoia icon sheen)
    painter.line_segment(
        [
            egui::pos2(rect.left() + 4.0, rect.top() + 0.8),
            egui::pos2(rect.right() - 4.0, rect.top() + 0.8),
        ],
        egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 65),
        ),
    );
    paint_icon(
        painter,
        rect.shrink(rect.width() * 0.21),
        icon,
        egui::Color32::WHITE,
    );
}

/// Renders an Apple macOS tinted squircle icon badge with a crisp vector icon inside.
#[inline(never)]
pub fn vector_icon_badge(ui: &mut egui::Ui, icon: UiIcon, accent: egui::Color32, box_sz: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(box_sz, box_sz), egui::Sense::hover());
    let bg = egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 34);
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(box_sz * 0.28), bg);
    paint_icon(ui.painter(), rect.shrink(box_sz * 0.2), icon, accent);
}

pub fn build_app_window_icon() -> egui::IconData {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 - 15.5;
            let fy = y as f32 - 15.5;
            let qx = fx.abs() - 9.5;
            let qy = fy.abs() - 9.5;
            let dist =
                (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 5.5;
            if dist <= 0.0 {
                let idx = (y * size + x) * 4;
                let t = y as f32 / size as f32;
                let mut r = (10.0 * (1.0 - t)) as u8;
                let mut g = (132.0 * (1.0 - t) + 85.0 * t) as u8;
                let mut b = (255.0 * (1.0 - t) + 212.0 * t) as u8;
                if dist > -1.3 && y < 16 {
                    r = r.saturating_add(55);
                    g = g.saturating_add(55);
                    b = b.saturating_add(25);
                }
                let in_box = (9..=22).contains(&x) && (9..=22).contains(&y);
                let border = in_box && (x <= 10 || x >= 21 || y <= 10 || y >= 21);
                let pin_h = ((6..=8).contains(&x) || (23..=25).contains(&x))
                    && (y == 12 || y == 16 || y == 19);
                let pin_v = ((6..=8).contains(&y) || (23..=25).contains(&y))
                    && (x == 12 || x == 16 || x == 19);
                let core = (fx * fx + fy * fy) <= 10.5;
                if border || pin_h || pin_v {
                    r = 255;
                    g = 255;
                    b = 255;
                } else if core {
                    r = 100;
                    g = 210;
                    b = 255;
                }
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
