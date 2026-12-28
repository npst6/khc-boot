use eframe::egui;

pub struct ApplePalette {
    pub blue: egui::Color32,
    pub teal: egui::Color32,
    pub green: egui::Color32,
    pub yellow: egui::Color32,
    pub orange: egui::Color32,
    pub red: egui::Color32,
    pub purple: egui::Color32,
    pub card_bg: egui::Color32,
    pub card_stroke: egui::Stroke,
    pub sidebar_bg: egui::Color32,
    pub canvas_bg: egui::Color32,
    pub key_idle: egui::Color32,
}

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
            painter.circle_stroke(c, r * 0.88, st);
            painter.circle_filled(c + egui::vec2(0.0, r * 0.42), r * 0.14, color);
            painter.line_segment(
                [
                    c + egui::vec2(0.0, -r * 0.38),
                    c + egui::vec2(0.0, r * 0.12),
                ],
                st,
            );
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

/// Paints a mini macOS Sequoia desktop window preview thumbnail for Light/Dark Appearance picker.
#[inline(never)]
pub fn appearance_thumbnail_card(
    ui: &mut egui::Ui,
    preview_dark: bool,
    selected: bool,
    label: &str,
    accent: egui::Color32,
) -> bool {
    let mut clicked = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let (r, resp) = ui.allocate_exact_size(egui::vec2(84.0, 54.0), egui::Sense::click());
        clicked = resp.clicked();
        let bg = if preview_dark {
            egui::Color32::from_rgb(28, 28, 34)
        } else {
            egui::Color32::from_rgb(245, 245, 248)
        };
        let side = if preview_dark {
            egui::Color32::from_rgb(38, 38, 46)
        } else {
            egui::Color32::from_rgb(230, 230, 236)
        };
        let card = if preview_dark {
            egui::Color32::from_rgb(48, 48, 56)
        } else {
            egui::Color32::WHITE
        };
        let p = ui.painter();
        p.rect_filled(r, egui::Rounding::same(8.0), bg);
        // Mini sidebar
        let sb = egui::Rect::from_min_max(
            r.min + egui::vec2(3.0, 3.0),
            egui::pos2(r.left() + 24.0, r.bottom() - 3.0),
        );
        p.rect_filled(sb, egui::Rounding::same(5.0), side);
        // macOS traffic lights (red, yellow, green)
        for (i, c) in [
            egui::Color32::from_rgb(255, 95, 86),
            egui::Color32::from_rgb(255, 189, 46),
            egui::Color32::from_rgb(39, 201, 63),
        ]
        .iter()
        .enumerate()
        {
            p.circle_filled(sb.min + egui::vec2(4.5 + (i as f32) * 5.2, 5.0), 1.8, *c);
        }
        // Mini content cards + accent bar
        let c1 = egui::Rect::from_min_max(
            egui::pos2(r.left() + 28.0, r.top() + 8.0),
            egui::pos2(r.right() - 5.0, r.top() + 25.0),
        );
        p.rect_filled(c1, egui::Rounding::same(4.0), card);
        let pill = egui::Rect::from_min_size(c1.min + egui::vec2(4.0, 5.0), egui::vec2(20.0, 5.0));
        p.rect_filled(pill, egui::Rounding::same(2.5), accent);
        let c2 = egui::Rect::from_min_max(
            egui::pos2(r.left() + 28.0, r.top() + 29.0),
            egui::pos2(r.right() - 5.0, r.bottom() - 6.0),
        );
        p.rect_filled(c2, egui::Rounding::same(4.0), card);
        // Selection ring
        let stroke = if selected {
            egui::Stroke::new(2.0_f32, accent)
        } else {
            egui::Stroke::new(
                1.0_f32,
                if preview_dark {
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 30)
                } else {
                    egui::Color32::from_rgba_unmultiplied(0, 0, 0, 28)
                },
            )
        };
        p.rect_stroke(r, egui::Rounding::same(8.0), stroke);
        let mut lbl_rt = egui::RichText::new(label).size(11.0);
        if selected {
            lbl_rt = lbl_rt.strong().color(accent);
        } else {
            lbl_rt = lbl_rt.weak();
        }
        ui.label(lbl_rt);
    });
    clicked
}

/// Renders an Apple macOS System Settings outside-card section title (`12px` Semibold secondary label).
#[inline(never)]
pub fn apple_section_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title).size(12.0).strong().weak());
    ui.add_space(4.0);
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

use std::sync::atomic::{AtomicU8, Ordering};

static ACCENT_IDX: AtomicU8 = AtomicU8::new(0);

pub const ACCENT_PRESETS: [(&str, egui::Color32, egui::Color32); 5] = [
    (
        "Xanh dương",
        egui::Color32::from_rgb(10, 132, 255),
        egui::Color32::from_rgb(0, 113, 227),
    ),
    (
        "Tím Indigo",
        egui::Color32::from_rgb(142, 97, 255),
        egui::Color32::from_rgb(108, 66, 218),
    ),
    (
        "Xanh ngọc",
        egui::Color32::from_rgb(48, 196, 216),
        egui::Color32::from_rgb(18, 144, 166),
    ),
    (
        "Cam",
        egui::Color32::from_rgb(255, 149, 10),
        egui::Color32::from_rgb(218, 114, 0),
    ),
    (
        "Hồng Rose",
        egui::Color32::from_rgb(255, 79, 139),
        egui::Color32::from_rgb(214, 45, 106),
    ),
];

pub fn set_accent_idx(idx: u8) {
    ACCENT_IDX.store(idx % (ACCENT_PRESETS.len() as u8), Ordering::Relaxed);
}

pub fn get_accent_idx() -> u8 {
    ACCENT_IDX.load(Ordering::Relaxed)
}

/// Paints a smooth 140ms fade-in translucent macOS backdrop scrim behind floating modals.
/// Returns the eased progress (`0.0..=1.0`) so callers can synchronize a subtle slide-in offset.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn paint_modal_backdrop(ctx: &egui::Context, dark: bool) -> f32 {
    let rect = ctx.screen_rect();
    let scrim_id = egui::Id::new("khc_modal_scrim_anim");
    let now = ctx.input(|i| i.time);
    let (opened_at, last_seen): (f64, f64) = ctx
        .data(|d| d.get_temp::<(f64, f64)>(scrim_id))
        .unwrap_or((now, -1.0));
    let opened_at = if last_seen < 0.0 || (now - last_seen) > 0.25 {
        now
    } else {
        opened_at
    };
    ctx.data_mut(|d| d.insert_temp(scrim_id, (opened_at, now)));
    let t = ((now - opened_at) / 0.14).clamp(0.0, 1.0) as f32;
    if t < 1.0 {
        ctx.request_repaint();
    }
    let ease = 1.0 - (1.0 - t) * (1.0 - t);
    let scrim = if dark {
        egui::Color32::from_rgba_unmultiplied(0, 0, 0, (128.0 * ease).round() as u8)
    } else {
        egui::Color32::from_rgba_unmultiplied(15, 23, 42, (68.0 * ease).round() as u8)
    };
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("khc_modal_scrim"),
    ))
    .rect_filled(rect, 0.0, scrim);
    ease
}

pub fn palette(dark: bool) -> ApplePalette {
    let (_, accent_dark, accent_light) =
        ACCENT_PRESETS[(get_accent_idx() as usize) % ACCENT_PRESETS.len()];
    if dark {
        ApplePalette {
            blue: accent_dark,
            teal: egui::Color32::from_rgb(64, 200, 224), // #40C8E0
            green: egui::Color32::from_rgb(48, 209, 88), // #30D158
            yellow: egui::Color32::from_rgb(255, 214, 10), // #FFD60A
            orange: egui::Color32::from_rgb(255, 159, 10), // #FF9F0A
            red: egui::Color32::from_rgb(255, 69, 58),   // #FF453A
            purple: egui::Color32::from_rgb(191, 90, 242), // #BF5AF2
            card_bg: egui::Color32::from_rgb(40, 40, 46), // #28282E macOS Sequoia Surface
            card_stroke: egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            ),
            sidebar_bg: egui::Color32::from_rgb(33, 33, 38), // #212126 macOS Vibrancy Sidebar
            canvas_bg: egui::Color32::from_rgb(27, 27, 31),  // #1B1B1F macOS Window Canvas
            key_idle: egui::Color32::from_rgb(48, 48, 54),
        }
    } else {
        ApplePalette {
            blue: accent_light,
            teal: egui::Color32::from_rgb(16, 134, 160),
            green: egui::Color32::from_rgb(26, 154, 58),
            yellow: egui::Color32::from_rgb(184, 130, 0),
            orange: egui::Color32::from_rgb(212, 112, 0),
            red: egui::Color32::from_rgb(214, 38, 32),
            purple: egui::Color32::from_rgb(142, 54, 192),
            // Anti-glare macOS Light Mode: soft porcelain cards on calm stone canvas (no blinding #FFFFFF blowout)
            card_bg: egui::Color32::from_rgb(247, 248, 250), // #F7F8FA soft porcelain
            card_stroke: egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgba_unmultiplied(15, 23, 42, 36),
            ),
            sidebar_bg: egui::Color32::from_rgb(223, 225, 232), // #DFE1E8 frosted stone sidebar
            canvas_bg: egui::Color32::from_rgb(234, 235, 240),  // #EAEBF0 calm anti-glare canvas
            key_idle: egui::Color32::from_rgb(214, 216, 224),
        }
    }
}

pub fn apple_card(dark: bool) -> egui::Frame {
    let p = palette(dark);
    let mut frame = egui::Frame::none()
        .fill(p.card_bg)
        .stroke(p.card_stroke)
        .rounding(egui::Rounding::same(12.0))
        .inner_margin(egui::Margin::symmetric(16.0, 13.0));
    if !dark {
        frame = frame.shadow(egui::Shadow {
            offset: egui::vec2(0.0, 1.0),
            blur: 6.0,
            spread: 0.0,
            color: egui::Color32::from_rgba_unmultiplied(0, 0, 0, 14),
        });
    }
    frame
}

fn paint_top_specular(ui: &egui::Ui, rect: egui::Rect) {
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 12.0, rect.top() + 0.5),
            egui::pos2(rect.right() - 12.0, rect.top() + 0.5),
        ],
        egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        ),
    );
}

/// Non-generic Apple macOS card container (flat elevated surface + subtle Dark Mode top specular edge).
#[inline(never)]
pub fn show_card(ui: &mut egui::Ui, dark: bool, add_contents: &mut dyn FnMut(&mut egui::Ui)) {
    let r = apple_card(dark).show(ui, |ui| add_contents(ui));
    if dark {
        paint_top_specular(ui, r.response.rect);
    }
}

/// Apple macOS elevated card with smooth 140ms hover ease (zero idle repaint).
/// Returns `true` if any part of the card was clicked.
#[inline(never)]
pub fn show_hover_card(
    ui: &mut egui::Ui,
    dark: bool,
    accent: egui::Color32,
    add_contents: &mut dyn FnMut(&mut egui::Ui),
) -> bool {
    let r = apple_card(dark).show(ui, |ui| add_contents(ui));
    let hit = ui.interact(
        r.response.rect,
        ui.make_persistent_id(("khc_hcard", r.response.id)),
        egui::Sense::click(),
    );
    let hovered = r.response.hovered() || hit.hovered();
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(hit.id.with("hover_ease"), hovered, 0.14);
    if hit.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            r.response.rect,
            egui::Rounding::same(12.0),
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, if dark { 28 } else { 18 }),
        );
        ui.painter().rect_stroke(
            r.response.rect.shrink(0.8),
            egui::Rounding::same(11.2),
            egui::Stroke::new(
                1.2_f32,
                egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 150),
            ),
        );
    } else if hover_t > 0.01 {
        let tint_a = ((if dark { 10.0 } else { 8.0 }) * hover_t).round() as u8;
        let tint = if dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, tint_a)
        } else {
            egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), tint_a)
        };
        ui.painter()
            .rect_filled(r.response.rect, egui::Rounding::same(12.0), tint);
        let stroke_a = (110.0 * hover_t).round() as u8;
        let col =
            egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), stroke_a);
        ui.painter().rect_stroke(
            r.response.rect,
            egui::Rounding::same(12.0),
            egui::Stroke::new(1.0_f32, col),
        );
    } else if dark {
        paint_top_specular(ui, r.response.rect);
    }
    hit.clicked()
}

/// Non-generic fixed-width `apple_progress` wrapper (avoids duplicating `allocate_ui_with_layout<F>`).
#[inline(never)]
pub fn apple_progress_sized(
    ui: &mut egui::Ui,
    width: f32,
    frac: f32,
    color: egui::Color32,
    label: Option<&str>,
) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 16.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| apple_progress(ui, frac, color, label),
    );
}

/// Non-generic wrapper around `ui.horizontal_wrapped` to eliminate 120+ monomorphized layout copies.
#[inline(never)]
pub fn hwrap(ui: &mut egui::Ui, add_contents: &mut dyn FnMut(&mut egui::Ui)) {
    ui.horizontal_wrapped(|ui| add_contents(ui));
}

/// Non-generic wrapper around `egui::ScrollArea::vertical` to eliminate monomorphized scroll copies.
#[inline(never)]
pub fn vscroll(
    ui: &mut egui::Ui,
    id: &str,
    max_h: f32,
    add_contents: &mut dyn FnMut(&mut egui::Ui),
) {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(max_h)
        .show(ui, |ui| add_contents(ui));
}

/// Translucent Apple HIG pill badge (e.g. "HEALTHY", "BAD: 2", "BITLOCKER").
#[inline(never)]
pub fn status_pill(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    let bg = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36);
    let border = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 95);
    egui::Frame::none()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .rounding(egui::Rounding::same(99.0))
        .inner_margin(egui::Margin::symmetric(9.0, 3.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.0).strong().color(color));
        });
}

/// Maps legacy icon glyphs to crisp SF-style vector icons so all 15 tabs stay 100% consistent.
fn icon_from_glyph(glyph: &str) -> UiIcon {
    match glyph {
        "⬇" => UiIcon::Download,
        "⚡" => UiIcon::Usb,
        "🔍" => UiIcon::Search,
        "🔐" => UiIcon::Lock,
        "🛡" => UiIcon::Shield,
        "🌐" => UiIcon::Window,
        "🩺" | "🔥" => UiIcon::Pulse,
        "💾" | "◔" => UiIcon::Disk,
        "⚙" => UiIcon::Gear,
        "?" => UiIcon::Help,
        _ => UiIcon::Home,
    }
}

/// Apple macOS Sequoia hero page header with solid elevated squircle icon badge, title, subtitle & optional pill.
#[inline(never)]
pub fn apple_page_header(
    ui: &mut egui::Ui,
    icon: &str,
    accent: egui::Color32,
    title: &str,
    subtitle: &str,
    pill: Option<(&str, egui::Color32)>,
) {
    ui.horizontal(|ui| {
        let (ic_r, _) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
        // Soft macOS Sequoia / Raycast ambient radial halo behind the hero squircle icon
        let dark = ui.visuals().dark_mode;
        for (rad, a_d, a_l) in [(36.0_f32, 14_u8, 10_u8), (28.0, 18, 13), (22.0, 22, 16)] {
            ui.painter().circle_filled(
                ic_r.center(),
                rad,
                egui::Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    if dark { a_d } else { a_l },
                ),
            );
        }
        paint_squircle_badge(ui.painter(), ic_r, icon_from_glyph(icon), accent);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).size(20.0).strong());
                if let Some((ptxt, pcol)) = pill {
                    ui.add_space(6.0);
                    status_pill(ui, ptxt, pcol);
                }
            });
            ui.label(egui::RichText::new(subtitle).size(12.0).weak());
        });
    });
    ui.add_space(12.0);
}

/// Apple macOS Sequoia `NSSegmentedControl` with true physics-gliding active pill (160ms X + width slide).
#[inline(never)]
pub fn apple_segmented_bar(ui: &mut egui::Ui, dark: bool, active: &mut u8, labels: &[&str]) {
    let p = palette(dark);
    let track = if dark {
        egui::Color32::from_rgb(31, 31, 36)
    } else {
        egui::Color32::from_rgb(228, 228, 234)
    };
    let bar_id = ui.make_persistent_id(("khc_seg_bar", labels.len(), labels.first().copied()));
    egui::Frame::none()
        .fill(track)
        .stroke(p.card_stroke)
        .rounding(egui::Rounding::same(9.0))
        .inner_margin(egui::Margin::same(3.0))
        .show(ui, |ui| {
            // Reserve background painter slots so the gliding pill renders BEHIND button text
            let pill_fill_slot = ui.painter().add(egui::Shape::Noop);
            let pill_sheen_slot = ui.painter().add(egui::Shape::Noop);
            let mut sel_rect: Option<egui::Rect> = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (i, lbl) in labels.iter().enumerate() {
                    let sel = *active == i as u8;
                    let fg = if sel {
                        if dark {
                            egui::Color32::WHITE
                        } else {
                            egui::Color32::from_rgb(18, 18, 22)
                        }
                    } else if dark {
                        egui::Color32::from_rgb(172, 172, 184)
                    } else {
                        egui::Color32::from_rgb(76, 76, 86)
                    };
                    let btn =
                        egui::Button::new(egui::RichText::new(*lbl).size(12.5).strong().color(fg))
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::NONE)
                            .rounding(egui::Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0));
                    let resp = ui.add(btn);
                    if sel {
                        sel_rect = Some(resp.rect);
                    }
                    if resp.clicked() {
                        *active = i as u8;
                    }
                }
            });
            if let Some(sr) = sel_rect {
                let gx = ui
                    .ctx()
                    .animate_value_with_time(bar_id.with("gx"), sr.left(), 0.16);
                let gy = ui
                    .ctx()
                    .animate_value_with_time(bar_id.with("gy"), sr.top(), 0.16);
                let gw = ui
                    .ctx()
                    .animate_value_with_time(bar_id.with("gw"), sr.width(), 0.16);
                let pr = egui::Rect::from_min_size(egui::pos2(gx, gy), egui::vec2(gw, sr.height()));
                let pill_fill = if dark {
                    egui::Color32::from_rgb(64, 64, 74)
                } else {
                    egui::Color32::from_rgb(249, 250, 252)
                };
                let pill_stroke = egui::Stroke::new(
                    1.0_f32,
                    if dark {
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 28)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(15, 23, 42, 26)
                    },
                );
                ui.painter().set(
                    pill_fill_slot,
                    egui::epaint::RectShape::new(
                        pr,
                        egui::Rounding::same(7.0),
                        pill_fill,
                        pill_stroke,
                    ),
                );
                if dark {
                    ui.painter().set(
                        pill_sheen_slot,
                        egui::Shape::line_segment(
                            [
                                egui::pos2(pr.left() + 6.0, pr.top() + 0.8),
                                egui::pos2(pr.right() - 6.0, pr.top() + 0.8),
                            ],
                            egui::Stroke::new(
                                1.0_f32,
                                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                            ),
                        ),
                    );
                }
            }
        });
    ui.add_space(10.0);
}

/// Apple HIG filled action button with generous padding & crisp rounded corners.
#[inline(never)]
pub fn apple_button(ui: &mut egui::Ui, label: &str, fill: egui::Color32) -> egui::Response {
    apple_button_enabled(ui, true, label, fill)
}

/// Apple HIG filled action button with macOS Sequoia top sheen, 100ms hover brighten & tactile press feedback.
#[inline(never)]
pub fn apple_button_enabled(
    ui: &mut egui::Ui,
    enabled: bool,
    label: &str,
    fill: egui::Color32,
) -> egui::Response {
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(
            egui::RichText::new(label)
                .size(13.0)
                .strong()
                .color(egui::Color32::WHITE),
        )
        .fill(fill)
        .stroke(egui::Stroke::NONE)
        .rounding(egui::Rounding::same(8.0))
        .min_size(egui::vec2(0.0, 28.0)),
    );
    if enabled {
        let r = resp.rect;
        let hover_t = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("ab_hov"), resp.hovered(), 0.10);
        if resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(
                r,
                egui::Rounding::same(8.0),
                egui::Color32::from_rgba_unmultiplied(0, 0, 0, 34),
            );
        } else if hover_t > 0.01 {
            ui.painter().rect_filled(
                r,
                egui::Rounding::same(8.0),
                egui::Color32::from_rgba_unmultiplied(
                    255,
                    255,
                    255,
                    (26.0 * hover_t).round() as u8,
                ),
            );
        }
        ui.painter().line_segment(
            [
                egui::pos2(r.left() + 7.0, r.top() + 0.8),
                egui::pos2(r.right() - 7.0, r.top() + 0.8),
            ],
            egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 58),
            ),
        );
    }
    resp
}

/// Non-generic plain label helper (eliminates 50+ inline `WidgetText::from` + `Label::new` copies).
#[inline(never)]
pub fn lbl(ui: &mut egui::Ui, text: &str) {
    ui.label(text);
}

/// Non-generic strong section heading helper (eliminates 70+ inline `WidgetText::strong` copies).
#[inline(never)]
pub fn strong(ui: &mut egui::Ui, text: &str) {
    ui.strong(text);
}

/// Secondary button (uniform 28px Apple height & 8px rounding; non-generic to keep binary lean).
#[inline(never)]
pub fn btn(ui: &mut egui::Ui, label: &str) -> bool {
    small_btn(ui, true, label)
}

/// Compact secondary button with explicit `enabled` state (uniform 28px Apple height).
#[inline(never)]
pub fn small_btn(ui: &mut egui::Ui, enabled: bool, label: &str) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(label).size(12.5))
            .rounding(egui::Rounding::same(8.0))
            .min_size(egui::vec2(0.0, 28.0)),
    )
    .clicked()
}

/// Animated Apple macOS pill Toggle Switch (`36×20px`, green `#30D158` when ON, uniform 28px row).
#[inline(never)]
pub fn apple_toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(36.0, 20.0), egui::Sense::click());
        if resp.clicked() {
            *on = !*on;
            changed = true;
            resp.mark_changed();
        }
        let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
        let dark = ui.visuals().dark_mode;
        let p = palette(dark);
        let off_bg = if dark {
            egui::Color32::from_rgb(62, 62, 70)
        } else {
            egui::Color32::from_rgb(200, 203, 212)
        };
        let lerp_u8 =
            |a: u8, b: u8| ((a as f32) + ((b as f32) - (a as f32)) * how_on).round() as u8;
        let track_bg = egui::Color32::from_rgb(
            lerp_u8(off_bg.r(), p.green.r()),
            lerp_u8(off_bg.g(), p.green.g()),
            lerp_u8(off_bg.b(), p.green.b()),
        );
        ui.painter()
            .rect_filled(rect, egui::Rounding::same(10.0), track_bg);
        let cx = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), how_on);
        // Subtle macOS knob drop shadow
        ui.painter().circle_filled(
            egui::pos2(cx, rect.center().y + 1.0),
            8.2,
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 36),
        );
        ui.painter()
            .circle_filled(egui::pos2(cx, rect.center().y), 8.0, egui::Color32::WHITE);
        if !label.is_empty() && ui.label(egui::RichText::new(label).size(13.0)).clicked() {
            *on = !*on;
            changed = true;
        }
    });
    changed
}

/// Calm Apple-style centered empty state with muted vector icon and guidance text.
#[inline(never)]
pub fn empty_state(ui: &mut egui::Ui, icon: UiIcon, title: &str, subtitle: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(10.0);
        let muted = ui.visuals().weak_text_color();
        let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
        paint_icon(ui.painter(), r, icon, muted);
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).strong().size(13.5));
        ui.label(egui::RichText::new(subtitle).size(12.0).weak());
        ui.add_space(10.0);
    });
}

/// Smooth macOS / Linear skeleton shimmer loading bars (only repaints while rendered on screen).
#[inline(never)]
pub fn apple_skeleton_shimmer(ui: &mut egui::Ui, rows: usize) {
    let dark = ui.visuals().dark_mode;
    let base = if dark {
        egui::Color32::from_rgb(48, 48, 56)
    } else {
        egui::Color32::from_rgb(218, 221, 230)
    };
    let sheen = if dark {
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    } else {
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 130)
    };
    let phase = ((ui.ctx().input(|i| i.time) * 1.15) % 1.0) as f32;
    let widths = [0.92_f32, 0.78, 0.86, 0.64];
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 7.0;
        let max_w = ui.available_width().max(120.0);
        for i in 0..rows.clamp(1, 6) {
            let w = max_w * widths[i % widths.len()];
            let (r, _) = ui.allocate_exact_size(egui::vec2(w, 12.0), egui::Sense::hover());
            ui.painter().rect_filled(r, egui::Rounding::same(6.0), base);
            let sw = (w * 0.28).clamp(28.0, 96.0);
            let sx = r.left() + (w - sw) * phase;
            let sr = egui::Rect::from_min_size(egui::pos2(sx, r.top()), egui::vec2(sw, r.height()));
            ui.painter()
                .rect_filled(sr, egui::Rounding::same(6.0), sheen);
        }
    });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
}

/// Sleek Apple macOS rounded progress bar (`8px` pill track + smooth 220ms interpolated fill + optional right label).
#[inline(never)]
pub fn apple_progress(ui: &mut egui::Ui, frac: f32, color: egui::Color32, label: Option<&str>) {
    let f = frac.clamp(0.0, 1.0);
    let anim_id = ui.next_auto_id().with("khc_prog");
    let f_anim = ui.ctx().animate_value_with_time(anim_id, f, 0.22);
    ui.horizontal(|ui| {
        let lbl_w = if label.is_some() { 52.0 } else { 0.0 };
        let bar_w = (ui.available_width() - lbl_w).max(80.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_w, 8.0), egui::Sense::hover());
        let track = if ui.visuals().dark_mode {
            egui::Color32::from_rgb(52, 52, 60)
        } else {
            egui::Color32::from_rgb(212, 215, 224)
        };
        ui.painter()
            .rect_filled(rect, egui::Rounding::same(4.0), track);
        if f_anim > 0.005 {
            let fill_r = egui::Rect::from_min_size(
                rect.min,
                egui::vec2((rect.width() * f_anim).max(8.0), rect.height()),
            );
            ui.painter()
                .rect_filled(fill_r, egui::Rounding::same(4.0), color);
            // Subtle top specular gleam on filled capsule
            ui.painter().line_segment(
                [
                    egui::pos2(fill_r.left() + 3.0, fill_r.top() + 1.5),
                    egui::pos2(fill_r.right() - 3.0, fill_r.top() + 1.5),
                ],
                egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 65),
                ),
            );
            // Active shimmer highlight sweep (ONLY while value is actively animating — 0% idle CPU)
            if (f_anim - f).abs() > 0.002 && fill_r.width() > 24.0 {
                let phase = ((ui.ctx().input(|i| i.time) * 1.6) % 1.0) as f32;
                let sw = (fill_r.width() * 0.28).clamp(14.0, 42.0);
                let sx = fill_r.left() + (fill_r.width() - sw) * phase;
                let shim = egui::Rect::from_min_size(
                    egui::pos2(sx, fill_r.top()),
                    egui::vec2(sw, fill_r.height()),
                );
                ui.painter().rect_filled(
                    shim,
                    egui::Rounding::same(4.0),
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 52),
                );
            }
        }
        if let Some(txt) = label {
            ui.label(egui::RichText::new(txt).size(11.5).weak());
        }
    });
}

/// Apple System Settings Grouped Inset List row: left label, right-aligned control, optional bottom divider.
#[inline(never)]
pub fn setting_row(
    ui: &mut egui::Ui,
    label: &str,
    divider: bool,
    add_right: &mut dyn FnMut(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(egui::RichText::new(label).size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            add_right(ui);
        });
    });
    if divider {
        ui.separator();
    }
}

/// Floating Apple macOS HUD Toast pill at bottom-center with smooth slide-up,
/// fade-in/out, semantic accent icon, and quick dismiss (`×`). Returns `true` if dismissed.
#[inline(never)]
pub fn apple_hud_toast(ctx: &egui::Context, dark: bool, msg: &str, elapsed_secs: f32) -> bool {
    let p = palette(dark);
    let fade_in = (elapsed_secs / 0.18).clamp(0.0, 1.0);
    let fade_out = ((4.0 - elapsed_secs) / 0.45).clamp(0.0, 1.0);
    let alpha = (fade_in * fade_out).clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return false;
    }
    if !(0.18..=3.55).contains(&elapsed_secs) {
        ctx.request_repaint();
    }
    let slide_y = -24.0 + (1.0 - fade_in) * 14.0;
    let lower = msg.to_lowercase();
    let (accent, glyph) = if lower.contains("lỗi")
        || lower.contains("thất bại")
        || lower.contains("chặn")
        || lower.contains("error")
        || lower.contains("fail")
    {
        (p.red, "✕")
    } else if lower.contains("cảnh báo") || lower.contains("warn") || lower.contains("chú ý") {
        (p.orange, "⚠")
    } else if lower.contains("đã ")
        || lower.contains("xong")
        || lower.contains("thành công")
        || lower.contains("saved")
        || lower.contains("hoàn tất")
        || lower.contains("ok")
    {
        (p.green, "✓")
    } else {
        (p.blue, "ℹ")
    };
    let a = |base: u8| ((base as f32) * alpha).round() as u8;
    let (bg, fg) = if dark {
        (
            egui::Color32::from_rgba_unmultiplied(40, 42, 50, a(244)),
            egui::Color32::from_rgba_unmultiplied(245, 245, 247, a(255)),
        )
    } else {
        (
            egui::Color32::from_rgba_unmultiplied(26, 28, 34, a(238)),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, a(255)),
        )
    };
    let accent_a =
        egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), a(255));
    let mut dismissed = false;
    egui::Area::new(egui::Id::new("khc_hud_toast"))
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, slide_y])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(bg)
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(
                        accent.r(),
                        accent.g(),
                        accent.b(),
                        a(130),
                    ),
                ))
                .rounding(egui::Rounding::same(99.0))
                .inner_margin(egui::Margin::symmetric(14.0, 8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(glyph)
                                .size(13.0)
                                .strong()
                                .color(accent_a),
                        );
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new(msg).size(12.5).strong().color(fg));
                        ui.add_space(6.0);
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("×").size(13.0).color(
                                    egui::Color32::from_rgba_unmultiplied(200, 205, 215, a(210)),
                                ))
                                .frame(false),
                            )
                            .clicked()
                        {
                            dismissed = true;
                        }
                    });
                });
        });
    dismissed
}

/// Compact labeled single-line text input (uniform 28px Apple control height).
#[inline(never)]
pub fn labeled_input(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    width: f32,
) -> egui::Response {
    ui.label(label);
    ui.add_sized(
        [width, 28.0],
        egui::TextEdit::singleline(value).vertical_align(egui::Align::Center),
    )
}

/// Compact labeled single-line text input with placeholder hint text (uniform 28px height).
#[inline(never)]
pub fn labeled_input_hint(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    width: f32,
    hint: &str,
) -> egui::Response {
    ui.label(label);
    ui.add_sized(
        [width, 28.0],
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .vertical_align(egui::Align::Center),
    )
}

/// Labeled file path input with a native OS `Chọn...` file picker button (uniform 28px height).
#[inline(never)]
pub fn file_input_browse(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    width: f32,
    hint: &str,
) -> bool {
    ui.label(label);
    ui.add_sized(
        [width, 28.0],
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .vertical_align(egui::Align::Center),
    );
    if small_btn(ui, true, "Chọn...") {
        if let Some(p) = crate::modules::platform::pick_file_dialog(label) {
            *value = p;
            return true;
        }
    }
    false
}

/// Labeled folder path input with a native OS `Chọn...` folder picker button (uniform 28px height).
#[inline(never)]
pub fn dir_input_browse(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    width: f32,
    hint: &str,
) -> bool {
    if !label.is_empty() {
        ui.label(label);
    }
    ui.add_sized(
        [width, 28.0],
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .vertical_align(egui::Align::Center),
    );
    if small_btn(ui, true, "Chọn...") {
        if let Some(p) = crate::modules::platform::pick_folder_dialog(label) {
            *value = p;
            return true;
        }
    }
    false
}

/// Numbered circular stepper header (`[1] Title`) for clean multi-step workflows.
#[inline(never)]
pub fn step_header(ui: &mut egui::Ui, step: u8, accent: egui::Color32, title: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 9.5, accent);
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            format!("{step}"),
            egui::FontId::proportional(11.5),
            egui::Color32::WHITE,
        );
        ui.add_space(2.0);
        ui.label(egui::RichText::new(title).strong().size(13.5));
    });
}

/// Translucent macOS / Linear notification & callout banner with crisp 3.5px left accent stripe.
#[inline(never)]
pub fn status_banner(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    if text.trim().is_empty() {
        return;
    }
    let bg = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 24);
    let border = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 72);
    let resp = egui::Frame::none()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin {
            left: 15.0,
            right: 12.0,
            top: 8.0,
            bottom: 8.0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).size(12.5).color(color));
        });
    let r = resp.response.rect;
    let bar = egui::Rect::from_min_max(
        egui::pos2(r.left() + 1.5, r.top() + 5.0),
        egui::pos2(r.left() + 5.0, r.bottom() - 5.0),
    );
    ui.painter()
        .rect_filled(bar, egui::Rounding::same(2.0), color);
}

/// Renders a macOS-terminal style monospace diagnostic block with embedded header (line count +
/// 1-click Copy button with 2-second "Đã sao chép ✓" feedback), capped 280px vertical scroll,
/// and semantic line coloring (OK/PASS green, WARN orange, ERR/FAIL red).
#[inline(never)]
pub fn copyable_log(ui: &mut egui::Ui, id_salt: &str, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let id = ui.make_persistent_id(id_salt);
    let now = ui.ctx().input(|i| i.time);
    let copied_until: f64 = ui.ctx().data(|d| d.get_temp::<f64>(id)).unwrap_or(0.0);
    let just_copied = now < copied_until;
    let dark = ui.visuals().dark_mode;
    let p = palette(dark);
    let code_bg = if dark {
        egui::Color32::from_rgb(22, 23, 28)
    } else {
        egui::Color32::from_rgb(242, 243, 248)
    };
    let hdr_bg = if dark {
        egui::Color32::from_rgb(31, 33, 40)
    } else {
        egui::Color32::from_rgb(231, 233, 240)
    };
    let line_count = text.lines().count();
    egui::Frame::none()
        .fill(code_bg)
        .stroke(p.card_stroke)
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::same(0.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Embedded terminal header bar
            egui::Frame::none()
                .fill(hdr_bg)
                .rounding(egui::Rounding {
                    nw: 10.0,
                    ne: 10.0,
                    sw: 0.0,
                    se: 0.0,
                })
                .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("LOG · {line_count} dòng"))
                                .size(10.5)
                                .strong()
                                .weak(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let lbl = if just_copied {
                                "Đã sao chép ✓"
                            } else {
                                "Sao chép"
                            };
                            if small_btn(ui, true, lbl) {
                                ui.ctx().copy_text(text.to_string());
                                ui.ctx().data_mut(|d| d.insert_temp(id, now + 2.0));
                            }
                        });
                    });
                });
            // Scrollable semantic-colored log body (capped at 280px so long logs never blow out page layout)
            egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt((id_salt, "log_scroll"))
                        .max_height(280.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.5;
                            for line in text.lines() {
                                let up = line.to_uppercase();
                                let col = if up.contains("FAIL")
                                    || up.contains("ERROR")
                                    || up.contains("ERR:")
                                    || up.contains("LỖI")
                                    || up.contains("NGUY HIỂM")
                                    || up.contains("CHẶN")
                                {
                                    Some(p.red)
                                } else if up.contains("WARN")
                                    || up.contains("CẢNH BÁO")
                                    || up.contains("CHÚ Ý")
                                {
                                    Some(p.orange)
                                } else if up.contains("PASS")
                                    || up.contains("[OK]")
                                    || up.contains("THÀNH CÔNG")
                                    || up.contains("HOÀN TẤT")
                                    || line.contains('✓')
                                {
                                    Some(p.green)
                                } else {
                                    None
                                };
                                let mut rt = egui::RichText::new(line).monospace().size(12.0);
                                if let Some(c) = col {
                                    rt = rt.color(c);
                                }
                                ui.label(rt);
                            }
                        });
                });
        });
}

pub fn load_vietnamese_fonts(ctx: &egui::Context) {
    // CRITICAL for sharpness: Avoid variable fonts (SegUIVar.ttf) with egui's ab_glyph rasterizer,
    // which renders variable fonts at their thin/fuzzy default master. Prefer static hinted Segoe UI /
    // SF Pro / Noto Sans Regular for razor-sharp Vietnamese glyphs & crisp stems.
    let prop_candidates = [
        // macOS (Apple San Francisco / Helvetica Neue)
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        // Windows 11/10 & WinPE (Static hinted Segoe UI first — NOT SegUIVar.ttf!)
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "X:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\seguisb.ttf",
        "C:\\Windows\\Fonts\\tahoma.ttf",
        "X:\\Windows\\Fonts\\tahoma.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        // Linux
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ];
    let mono_candidates = [
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
        "C:\\Windows\\Fonts\\consola.ttf",
        "X:\\Windows\\Fonts\\consola.ttf",
        "C:\\Windows\\Fonts\\lucon.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ];
    let symbol_candidates = [
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "X:\\Windows\\Fonts\\seguisym.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    load_fonts_from_candidates(ctx, &prop_candidates, &mono_candidates, &symbol_candidates);
}

fn load_fonts_from_candidates(
    ctx: &egui::Context,
    prop_candidates: &[&str],
    mono_candidates: &[&str],
    symbol_candidates: &[&str],
) {
    let mut fonts = egui::FontDefinitions::empty();

    let mut loaded_prop = false;
    for path in prop_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("khc_prop".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("khc_prop".to_owned());
            loaded_prop = true;
            break;
        }
    }

    let mut loaded_mono = false;
    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("khc_mono".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("khc_mono".to_owned());
            loaded_mono = true;
            break;
        }
    }

    if loaded_prop {
        for path in symbol_candidates {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert("khc_sym".to_owned(), egui::FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("khc_sym".to_owned());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push("khc_sym".to_owned());
                break;
            }
        }
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("khc_prop".to_owned());
        if !loaded_mono {
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "khc_prop".to_owned());
        }
        ctx.set_fonts(fonts);
    }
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

pub fn apply_app_style(ctx: &egui::Context, dark: bool) {
    ctx.options_mut(|o| {
        o.theme_preference = if dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        };
    });
    let p = palette(dark);
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.window_rounding = egui::Rounding::same(14.0);
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(12.0);
    visuals.widgets.inactive.rounding = egui::Rounding::same(9.0);
    visuals.widgets.hovered.rounding = egui::Rounding::same(9.0);
    visuals.widgets.active.rounding = egui::Rounding::same(9.0);
    visuals.widgets.open.rounding = egui::Rounding::same(9.0);

    visuals.selection.bg_fill = p.blue;
    visuals.selection.stroke = egui::Stroke::new(1.5_f32, p.blue);

    if dark {
        visuals.panel_fill = p.canvas_bg;
        visuals.window_fill = egui::Color32::from_rgb(26, 26, 30);
        visuals.extreme_bg_color = egui::Color32::from_rgb(20, 20, 24);
        visuals.faint_bg_color = egui::Color32::from_rgb(34, 34, 38);
        visuals.override_text_color = Some(egui::Color32::from_rgb(250, 250, 252)); // Pure crisp Apple white (>15:1)
        visuals.widgets.noninteractive.bg_fill = p.card_bg;
        visuals.widgets.noninteractive.bg_stroke = p.card_stroke;
        visuals.widgets.noninteractive.fg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(235, 235, 240));
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(42, 42, 48);
        visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(38, 38, 44);
        visuals.widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(60, 60, 68));
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(52, 52, 60);
        visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(52, 52, 60);
        visuals.widgets.hovered.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(84, 84, 96));
        visuals.widgets.active.bg_fill = p.blue;
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    } else {
        visuals.panel_fill = p.canvas_bg;
        visuals.window_fill = egui::Color32::from_rgb(244, 245, 248);
        visuals.extreme_bg_color = egui::Color32::from_rgb(252, 252, 254);
        visuals.faint_bg_color = egui::Color32::from_rgb(228, 230, 236);
        visuals.override_text_color = Some(egui::Color32::from_rgb(28, 30, 38)); // Deep slate ink (>14:1, zero glare)
        visuals.widgets.noninteractive.bg_fill = p.card_bg;
        visuals.widgets.noninteractive.bg_stroke = p.card_stroke;
        visuals.widgets.noninteractive.fg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(76, 80, 92));
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(236, 238, 243);
        visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(230, 232, 239);
        visuals.widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(196, 200, 212));
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(224, 229, 238);
        visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(220, 226, 236);
        visuals.widgets.hovered.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(156, 164, 182));
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(210, 224, 244);
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, p.blue);
    }
    ctx.set_visuals(visuals);

    // Pixel-aligned crisp rendering for sharp Retina/HiDPI edges and text
    ctx.tessellation_options_mut(|o| {
        o.feathering = true;
        o.feathering_size_in_pixels = 0.75;
        o.round_text_to_pixels = true;
    });

    let mut style = (*ctx.style()).clone();
    for (k, sz, fam) in [
        (
            egui::TextStyle::Heading,
            21.5,
            egui::FontFamily::Proportional,
        ),
        (egui::TextStyle::Body, 13.5, egui::FontFamily::Proportional),
        (
            egui::TextStyle::Button,
            13.0,
            egui::FontFamily::Proportional,
        ),
        (egui::TextStyle::Small, 11.5, egui::FontFamily::Proportional),
        (
            egui::TextStyle::Monospace,
            12.5,
            egui::FontFamily::Monospace,
        ),
    ] {
        style.text_styles.insert(k, egui::FontId::new(sz, fam));
    }
    style.spacing.interact_size = egui::vec2(40.0, 28.0);
    style.spacing.item_spacing = egui::vec2(8.0, 9.0);
    style.spacing.button_padding = egui::vec2(12.0, 5.5);
    style.spacing.window_margin = egui::Margin::same(16.0);
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    ctx.set_style(style);
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn theme_widgets_render_cleanly_in_dark_and_light_modes() {
        let ctx = egui::Context::default();
        load_vietnamese_fonts(&ctx);
        load_fonts_from_candidates(
            &ctx,
            &["C:\\Windows\\Fonts\\segoeui.ttf"],
            &[],
            &["Z:\\no_sym_999.ttf"],
        );
        load_fonts_from_candidates(&ctx, &["Z:\\no_font_999.ttf"], &[], &[]);
        let icon = build_app_window_icon();
        assert_eq!(icon.width, 32);
        assert_eq!(icon.height, 32);
        assert_eq!(icon.rgba.len(), 32 * 32 * 4);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 768.0),
            )),
            ..Default::default()
        };
        let mut copy_btn_pos: Option<egui::Pos2> = None;
        for dark in [true, false] {
            apply_app_style(&ctx, dark);
            let p = palette(dark);
            let _ = ctx.run(raw.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let y0 = ui.cursor().min.y;
                    apple_page_header(ui, "★", p.blue, "Title", "Sub", Some(("OK", p.green)));
                    assert!(
                        ui.cursor().min.y - y0 < 120.0,
                        "apple_page_header must not expand to full panel height"
                    );
                    apple_page_header(ui, "★", p.blue, "NoPill", "Sub", None);
                    status_banner(ui, "   ", p.blue);
                    status_banner(ui, "Status line", p.blue);
                    apple_card(dark).show(ui, |ui| {
                        let _ = apple_button(ui, "Primary", p.blue);
                        let _ = apple_button(ui, "Disabled", p.red);
                        let y1 = ui.cursor().min.y;
                        let mut tog = dark;
                        let _ = apple_toggle(ui, &mut tog, "Toggle");
                        apple_progress(ui, 0.65, p.blue, Some("65%"));
                        setting_row(ui, "Setting", true, &mut |ui| {
                            let _ = small_btn(ui, true, "OK");
                        });
                        assert!(
                            ui.cursor().min.y - y1 < 200.0,
                            "apple_toggle/apple_progress/setting_row must stay compact vertically"
                        );
                        empty_state(ui, UiIcon::Usb, "Empty", "Hint");
                        let _ = apple_hud_toast(ctx, dark, "Saved", 0.5);
                        copyable_log(ui, "empty_log", "   ");
                        let top = ui.cursor().min;
                        copyable_log(ui, "log1", "Line 1\nLine 2");
                        copy_btn_pos = Some(top + egui::vec2(40.0, 10.0));
                    });
                });
            });
        }
        if let Some(pos) = copy_btn_pos {
            for pressed in [true, false] {
                let mut click = raw.clone();
                click.time = Some(1.0);
                click.events.push(egui::Event::PointerMoved(pos));
                click.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                let _ = ctx.run(click, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let p = palette(false);
                        apple_page_header(ui, "★", p.blue, "Title", "Sub", Some(("OK", p.green)));
                        apple_page_header(ui, "★", p.blue, "NoPill", "Sub", None);
                        status_banner(ui, "   ", p.blue);
                        status_banner(ui, "Status line", p.blue);
                        apple_card(false).show(ui, |ui| {
                            let _ = apple_button(ui, "Primary", p.blue);
                            let _ = apple_button(ui, "Disabled", p.red);
                            copyable_log(ui, "empty_log", "   ");
                            copyable_log(ui, "log1", "Line 1\nLine 2");
                        });
                    });
                });
            }
            let mut after = raw.clone();
            after.time = Some(1.5);
            let _ = ctx.run(after, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.make_persistent_id("log1");
                    ui.ctx().data_mut(|d| d.insert_temp(id, 10.0_f64));
                    copyable_log(ui, "log1", "Line 1\nLine 2");
                });
            });
        }
    }
}
