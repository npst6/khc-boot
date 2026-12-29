use super::theme::{palette, small_btn};
use eframe::egui;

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

pub(super) fn load_fonts_from_candidates(
    ctx: &egui::Context,
    prop_candidates: &[&str],
    mono_candidates: &[&str],
    symbol_candidates: &[&str],
) {
    // Keep egui's built-in emoji/symbol fallback fonts at the tail so Unicode symbols never render as broken tofu boxes
    let mut fonts = egui::FontDefinitions::default();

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
                .insert(0, "khc_prop".to_owned());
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
                .insert(0, "khc_mono".to_owned());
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
                let prop_fam = fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default();
                let pos = prop_fam.len().min(1);
                prop_fam.insert(pos, "khc_sym".to_owned());
                let mono_fam = fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default();
                let mpos = mono_fam.len().min(1);
                mono_fam.insert(mpos, "khc_sym".to_owned());
                break;
            }
        }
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
    visuals.widgets.inactive.rounding = egui::Rounding::same(8.0);
    visuals.widgets.hovered.rounding = egui::Rounding::same(8.0);
    visuals.widgets.active.rounding = egui::Rounding::same(8.0);
    visuals.widgets.open.rounding = egui::Rounding::same(8.0);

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
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(228, 230, 238));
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

    // Standard sub-pixel anti-aliasing for smooth vector icons, rings, and crisp HiDPI text
    ctx.tessellation_options_mut(|o| {
        o.feathering = true;
        o.feathering_size_in_pixels = 1.0;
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
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 5.5);
    style.spacing.window_margin = egui::Margin::same(16.0);
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    ctx.set_style(style);
}
