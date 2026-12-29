pub use super::theme_forms::*;
use eframe::egui;
use std::sync::atomic::{AtomicU8, Ordering};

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

pub use super::theme_icons::*;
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
        let stroke_a = (130.0 * hover_t).round() as u8;
        let col =
            egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), stroke_a);
        // Subtle macOS Sequoia top-edge accent sheen on hover
        let top_sheen = egui::Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            ((if dark { 110.0 } else { 75.0 }) * hover_t).round() as u8,
        );
        ui.painter().line_segment(
            [
                egui::pos2(r.response.rect.left() + 14.0, r.response.rect.top() + 1.0),
                egui::pos2(r.response.rect.right() - 14.0, r.response.rect.top() + 1.0),
            ],
            egui::Stroke::new(1.5_f32, top_sheen),
        );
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

/// Calm Apple-style centered empty state with circular vector icon badge and guidance text.
#[inline(never)]
pub fn empty_state(ui: &mut egui::Ui, icon: UiIcon, title: &str, subtitle: &str) {
    let dark = ui.visuals().dark_mode;
    let p = palette(dark);
    egui::Frame::none()
        .fill(if dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 6)
        } else {
            egui::Color32::from_rgba_unmultiplied(15, 23, 42, 6)
        })
        .stroke(p.card_stroke)
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(16.0, 14.0))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                ui.painter().circle_filled(
                    r.center(),
                    22.0,
                    egui::Color32::from_rgba_unmultiplied(
                        p.blue.r(),
                        p.blue.g(),
                        p.blue.b(),
                        if dark { 24 } else { 18 },
                    ),
                );
                paint_icon(ui.painter(), r.shrink(11.0), icon, p.blue);
                ui.add_space(6.0);
                ui.label(egui::RichText::new(title).strong().size(13.5));
                ui.label(egui::RichText::new(subtitle).size(12.0).weak());
            });
        });
}

/// Vector circular Ring Gauge (Apple Watch / iStat Menus style) with smooth anti-aliased arc.
#[inline(never)]
pub fn apple_ring_gauge(
    ui: &mut egui::Ui,
    size: f32,
    frac: f32,
    color: egui::Color32,
    center_val: &str,
    title: &str,
    sub: &str,
) {
    let dark = ui.visuals().dark_mode;
    let frac = frac.clamp(0.0, 1.0);
    let anim = ui
        .ctx()
        .animate_value_with_time(ui.id().with(("ring", title)), frac, 0.28);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
        let center = r.center();
        let stroke_w = (size * 0.105).clamp(4.2, 6.2);
        let radius = (size * 0.5) - stroke_w * 0.85;
        let track_col = if dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22)
        } else {
            egui::Color32::from_rgba_unmultiplied(15, 23, 42, 22)
        };
        ui.painter()
            .circle_stroke(center, radius, egui::Stroke::new(stroke_w, track_col));
        let segs = ((anim * 64.0).ceil() as usize).max(4);
        if anim > 0.005 {
            let start = -std::f32::consts::FRAC_PI_2;
            let sweep = std::f32::consts::TAU * anim;
            let pts: Vec<egui::Pos2> = (0..=segs)
                .map(|i| {
                    let a = start + sweep * (i as f32 / segs as f32);
                    egui::pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
                })
                .collect();
            ui.painter().add(egui::Shape::line(
                pts.clone(),
                egui::Stroke::new(
                    stroke_w + 2.5,
                    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 30),
                ),
            ));
            ui.painter()
                .add(egui::Shape::line(pts, egui::Stroke::new(stroke_w, color)));
        }
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            center_val,
            egui::FontId::proportional((size * 0.215).clamp(10.5, 13.0)),
            ui.visuals().text_color(),
        );
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.5;
            ui.label(egui::RichText::new(title).strong().size(12.5));
            ui.label(egui::RichText::new(sub).size(11.0).weak());
        });
    });
}

/// Visually isolated Danger Zone container (soft 6% red surface + red stroke) for destructive actions.
#[inline(never)]
pub fn show_danger_zone(
    ui: &mut egui::Ui,
    dark: bool,
    title: &str,
    add_contents: &mut dyn FnMut(&mut egui::Ui),
) {
    let p = palette(dark);
    egui::Frame::none()
        .fill(egui::Color32::from_rgba_unmultiplied(
            p.red.r(),
            p.red.g(),
            p.red.b(),
            if dark { 18 } else { 14 },
        ))
        .stroke(egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgba_unmultiplied(p.red.r(), p.red.g(), p.red.b(), 88),
        ))
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                status_pill(ui, "DANGER ZONE", p.red);
                ui.label(egui::RichText::new(title).strong().size(12.0).color(p.red));
            });
            ui.add_space(6.0);
            add_contents(ui);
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
        let lbl_w = label
            .map(|t| {
                ((t.chars().count() as f32) * 6.6 + 14.0).clamp(42.0, ui.available_width() * 0.55)
            })
            .unwrap_or(0.0);
        let bar_w = (ui.available_width() - lbl_w - 8.0).max(52.0);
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
            let fr = egui::Frame::none()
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
            // Sleek 2px Sonner-style countdown bar along bottom edge + click-to-dismiss
            let remain = (1.0 - elapsed_secs / 4.0).clamp(0.0, 1.0);
            if remain > 0.01 {
                let inset = 16.0;
                let bar_w = ((fr.response.rect.width() - inset * 2.0) * remain).max(0.0);
                let bar_r = egui::Rect::from_min_size(
                    egui::pos2(
                        fr.response.rect.left() + inset,
                        fr.response.rect.bottom() - 2.5,
                    ),
                    egui::vec2(bar_w, 2.0),
                );
                ui.painter()
                    .rect_filled(bar_r, egui::Rounding::same(1.0), accent_a);
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            if ui
                .interact(
                    fr.response.rect,
                    ui.id().with("khc_toast_click"),
                    egui::Sense::click(),
                )
                .clicked()
            {
                dismissed = true;
            }
        });
    dismissed
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn theme_widgets_render_cleanly_in_dark_and_light_modes() {
        let ctx = egui::Context::default();
        load_vietnamese_fonts(&ctx);
        crate::ui::theme_forms::load_fonts_from_candidates(
            &ctx,
            &["C:\\Windows\\Fonts\\segoeui.ttf"],
            &[],
            &["Z:\\no_sym_999.ttf"],
        );
        crate::ui::theme_forms::load_fonts_from_candidates(
            &ctx,
            &["Z:\\no_font_999.ttf"],
            &[],
            &[],
        );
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
                        apple_ring_gauge(ui, 48.0, 0.42, p.green, "42%", "CPU", "3200 MHz");
                        show_danger_zone(ui, dark, "Danger op", &mut |ui| {
                            let _ = small_btn(ui, true, "Wipe");
                        });
                        // Regression guard (Lesson #41): apple_progress with long label must not overflow narrow container
                        let resp_prog = ui.allocate_ui(egui::vec2(360.0, 24.0), |ui| {
                            apple_progress(ui, 0.67, p.teal, Some("317/476 GB (159 GB trống)"));
                        });
                        assert!(
                            resp_prog.response.rect.width() <= 380.0,
                            "apple_progress overflowed 360px container: width={}",
                            resp_prog.response.rect.width()
                        );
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
