use crate::theme::OmarchyPalette;
pub use crate::ui::dag_canvas::{compute_dag_layout, draw_dag_canvas, DagNodePos};
use eframe::egui::{self, Color32, CornerRadius, Margin, Rect, RichText, Shadow, Stroke, Vec2};

/// Blend `a` toward `b` by `t` (`0.0..=1.0`).
pub fn blend_ui(a: Color32, b: Color32, t: f32) -> Color32 {
    let inv = 1.0 - t;
    Color32::from_rgb(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
    )
}

/// Resolve semantic foreground + pastel background colors for a status string.
pub fn status_tone(p: &OmarchyPalette, status: &str) -> (Color32, Color32) {
    let lower = status.to_ascii_lowercase();
    if lower.contains("complete")
        || lower.contains("pass")
        || lower.contains("ready")
        || lower.contains("active")
        || lower.contains("allow")
        || lower.contains("clean")
        || lower.contains("valid")
        || lower.contains("accept")
        || lower.contains("hoàn tất")
        || lower.contains("sẵn sàng")
        || lower.contains("thành công")
        || lower == "ok"
        || lower == "true"
    {
        (p.success, p.success_soft)
    } else if lower.contains("fail")
        || lower.contains("error")
        || lower.contains("quarant")
        || lower.contains("reject")
        || lower.contains("block")
        || lower.contains("invalid")
        || lower.contains("revert")
        || lower.contains("thất bại")
        || lower.contains("lỗi")
        || lower.contains("bị chặn")
        || lower == "false"
    {
        (p.danger, p.danger_soft)
    } else if lower.contains("wait")
        || lower.contains("cooldown")
        || lower.contains("warn")
        || lower.contains("cancel")
        || lower.contains("miss")
        || lower.contains("idle")
        || lower.contains("secret")
        || lower.contains("chờ")
        || lower.contains("tạm dừng")
        || lower.contains("hủy")
        || lower.contains("thiếu")
    {
        (p.warning, p.warning_soft)
    } else if lower.contains("exec")
        || lower.contains("dispatch")
        || lower.contains("suppl")
        || lower.contains("đang chạy")
        || lower.contains("đang thực thi")
    {
        (p.accent, p.accent_soft)
    } else {
        (p.info, p.info_soft)
    }
}

pub fn status_color(p: &OmarchyPalette, status: &str) -> Color32 {
    status_tone(p, status).0
}

pub fn soft_badge(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    let border = blend_ui(fg, Color32::WHITE, 0.65);
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(11.5).strong());
        });
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let bg = blend_ui(color, Color32::WHITE, 0.87);
    soft_badge(ui, text, color, bg);
}

pub fn page_header(ui: &mut egui::Ui, p: &OmarchyPalette, title: &str, subtitle: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(title).size(18.0).strong().color(p.foreground));
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).size(12.0).color(p.muted));
        }
    });
}

pub fn section_frame(p: &OmarchyPalette) -> egui::Frame {
    let r = p.corner_radius.round().clamp(0.0, 20.0) as u8;
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(r))
        .inner_margin(Margin::same(14))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(10),
        })
}

pub fn inset_frame(p: &OmarchyPalette) -> egui::Frame {
    egui::Frame::NONE
        .fill(p.surface_elevated)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

pub fn code_frame(p: &OmarchyPalette) -> egui::Frame {
    inset_frame(p)
}

pub fn primary_button(
    ui: &mut egui::Ui,
    p: &OmarchyPalette,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let fill = if enabled { p.accent } else { p.border_strong };
    let text = RichText::new(label).color(p.on_accent).strong();
    let btn = egui::Button::new(text)
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8));
    ui.add_enabled(enabled, btn)
}

pub fn danger_button(ui: &mut egui::Ui, p: &OmarchyPalette, label: &str) -> egui::Response {
    let text = RichText::new(label).color(p.danger).strong();
    let btn = egui::Button::new(text)
        .fill(p.danger_soft)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xFC, 0xA5, 0xA5)))
        .corner_radius(CornerRadius::same(8));
    ui.add(btn)
}

pub fn secondary_button(ui: &mut egui::Ui, p: &OmarchyPalette, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(p.foreground))
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .corner_radius(CornerRadius::same(8));
    ui.add(btn)
}

pub fn subtab_button(ui: &mut egui::Ui, p: &OmarchyPalette, selected: bool, label: &str) -> bool {
    let txt = if selected {
        RichText::new(label).color(p.accent).strong()
    } else {
        RichText::new(label).color(p.text_secondary)
    };
    let btn = egui::Button::new(txt)
        .fill(if selected { p.accent_soft } else { p.surface })
        .stroke(Stroke::new(
            if selected { 1.3_f32 } else { 1.0_f32 },
            if selected { p.accent } else { p.border },
        ))
        .corner_radius(CornerRadius::same(8));
    ui.add(btn).clicked()
}

pub fn kpi_card(
    ui: &mut egui::Ui,
    p: &OmarchyPalette,
    title: &str,
    value: &str,
    sub: &str,
    accent: Color32,
) {
    let resp = section_frame(p).show(ui, |ui| {
        ui.set_min_width(155.0);
        ui.add_space(1.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(11.0).strong().color(p.muted));
                ui.label(RichText::new(value).size(22.0).color(p.foreground).strong());
                if !sub.is_empty() {
                    ui.label(RichText::new(sub).size(11.0).color(accent));
                }
            });
        });
    });
    let r = resp.response.rect;
    let bar = Rect::from_min_size(r.min + Vec2::new(1.0, 8.0), Vec2::new(3.5, (r.height() - 16.0).max(8.0)));
    ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
}

pub fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

pub fn empty_state(ui: &mut egui::Ui, p: &OmarchyPalette, title: &str, desc: &str) {
    inset_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong().color(p.text_secondary));
        ui.label(RichText::new(desc).size(12.0).color(p.muted));
    });
}