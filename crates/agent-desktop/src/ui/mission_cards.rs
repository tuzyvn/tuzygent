use crate::backend::DesktopBackend;
use crate::model::{MissionMessage, MissionMode};
use crate::state::UiState;
use crate::ui::components::{
    code_frame, inset_frame, primary_button, soft_badge, status_tone,
};
use crate::ui::markdown::render_markdown;
use eframe::egui::{self, CornerRadius, Margin, Rect, RichText, Stroke, Vec2};

pub fn render_welcome_cards<F>(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &DesktopBackend,
    dispatch_fn: F,
) where
    F: Fn(&mut UiState, &DesktopBackend),
{
    let p = state.palette.clone();
    ui.label(
        RichText::new("Chọn chế độ thực thi bên dưới hoặc thử ngay một tác vụ mẫu:")
            .strong()
            .color(p.foreground),
    );
    ui.add_space(6.0);
    let starters = [
        (
            "Chào thử FastEcho",
            "Kiểm tra kết nối engine & stream tức thì từ workspace.",
            MissionMode::QuickChat,
            "Xin chào Tuzygent! Kiểm tra phản hồi nhanh từ workspace.",
        ),
        (
            "Điều phối Nhóm Rig",
            "Phân tích cấu trúc dự án qua các subagent theo capability.",
            MissionMode::RigTeam,
            "Khảo sát workspace và tóm tắt cấu trúc thư mục hiện tại.",
        ),
        (
            "Chạy PaperOrchestra DAG",
            "Tạo & chạy pipeline 5 giai đoạn kèm kiểm chứng nguồn.",
            MissionMode::PaperOrchestra,
            "Tổng hợp báo cáo ngắn về kiến trúc Tuzygent có kiểm chứng nguồn.",
        ),
    ];
    ui.columns(3, |cols| {
        for (idx, (title, desc, mode, prompt)) in starters.into_iter().enumerate() {
            inset_frame(&p).show(&mut cols[idx], |ui| {
                ui.set_min_height(110.0);
                soft_badge(ui, mode.label(), p.accent, p.accent_soft);
                ui.add_space(4.0);
                ui.label(RichText::new(title).strong().color(p.foreground));
                ui.label(RichText::new(desc).size(11.5).color(p.muted));
                ui.add_space(6.0);
                if primary_button(ui, &p, "Chạy mẫu ▶", state.active_mission_id.is_none()).clicked() {
                    state.mission_mode = mode;
                    state.mission_prompt = prompt.to_string();
                    dispatch_fn(state, backend);
                }
            });
        }
    });
}

pub fn render_mission_card(ui: &mut egui::Ui, state: &mut UiState, msg: &MissionMessage) {
    let p = state.palette.clone();
    let border_col = if msg.running { p.accent } else { p.border };
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(if msg.running { 1.3_f32 } else { 1.0_f32 }, border_col))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                soft_badge(ui, msg.mode.label(), p.info, p.info_soft);
                if msg.role == "daemon" {
                    soft_badge(ui, "DAEMON", p.success, p.success_soft);
                }
                soft_badge(ui, &msg.engine, p.accent, p.accent_soft);
                let (st_fg, st_bg) = status_tone(&p, &msg.status);
                soft_badge(ui, &msg.status, st_fg, st_bg);
                if !msg.changed_files.is_empty() {
                    soft_badge(
                        ui,
                        &format!("{} file đổi", msg.changed_files.len()),
                        p.warning,
                        p.warning_soft,
                    );
                }
                if let Some(ms) = msg.elapsed_ms {
                    ui.label(RichText::new(format!("{ms} ms")).size(11.5).color(p.muted));
                }
                ui.label(RichText::new(&msg.started_at).size(11.5).color(p.muted));
                if ui.small_button("Dùng lại").clicked() {
                    state.mission_mode = msg.mode;
                    state.mission_prompt = msg.prompt.clone();
                }
                if !msg.output.trim().is_empty() {
                    let copied = state.copied_mission_id.as_deref() == Some(msg.id.as_str());
                    let lbl = if copied { "Đã chép ✓" } else { "Sao chép" };
                    if ui.small_button(lbl).clicked() {
                        ui.ctx().copy_text(msg.output.clone());
                        state.copied_mission_id = Some(msg.id.clone());
                    }
                }
            });
            ui.add_space(6.0);

            let prompt_resp = egui::Frame::NONE
                .fill(p.accent_soft)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&msg.prompt).strong().color(p.foreground));
                });
            let pr = prompt_resp.response.rect;
            ui.painter().rect_filled(
                Rect::from_min_size(pr.min, Vec2::new(3.5, pr.height())),
                CornerRadius::same(2),
                p.accent,
            );

            if !msg.output.is_empty() {
                ui.add_space(6.0);
                inset_frame(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    render_markdown(ui, &p, &msg.output, &msg.id, &mut state.copied_code_key);
                });
            }

            if !msg.changed_files.is_empty() {
                ui.add_space(6.0);
                egui::CollapsingHeader::new(
                    RichText::new(format!("Thay đổi trong workspace ({}) & Git Diff", msg.changed_files.len()))
                        .strong()
                        .color(p.warning),
                )
                .id_salt(("mission_diff", &msg.id))
                .default_open(false)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for line in &msg.changed_files {
                            let trimmed = line.trim_start();
                            let (fg, bg) = if trimmed.starts_with('D') {
                                (p.danger, p.danger_soft)
                            } else if trimmed.starts_with('A') || trimmed.starts_with("??") {
                                (p.success, p.success_soft)
                            } else {
                                (p.warning, p.warning_soft)
                            };
                            soft_badge(ui, line.trim(), fg, bg);
                        }
                    });
                    if !msg.diff_summary.trim().is_empty() {
                        ui.add_space(4.0);
                        code_frame(&p).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Git diff preview:").size(11.5).strong().color(p.muted));
                                if ui.small_button("Sao chép Diff").clicked() {
                                    ui.ctx().copy_text(msg.diff_summary.clone());
                                }
                            });
                            egui::ScrollArea::vertical()
                                .id_salt(("mission_diff_scroll", &msg.id))
                                .max_height(150.0)
                                .show(ui, |ui| {
                                    ui.label(RichText::new(&msg.diff_summary).monospace().size(11.0).color(p.text_secondary));
                                });
                        });
                    }
                });
            }
        });
}