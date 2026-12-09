use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    code_frame, empty_state, inset_frame, page_header, primary_button, secondary_button,
    section_frame, soft_badge,
};
use eframe::egui::{self, CornerRadius, Margin, RichText};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    ui.horizontal_wrapped(|ui| {
        page_header(
            ui,
            &p,
            "Personas & Enterprise Guardrails",
            "Duyệt hồ sơ nhân vật trong personas/ và kiểm định chính sách Guardrail, Redact, Provenance.",
        );
        ui.add_space(12.0);
        if secondary_button(ui, &p, "Làm mới Personas").clicked() {
            backend.send(BackendCommand::RefreshPersonas);
        }
        let guard_toggle = if state.show_dev_tools { "Ẩn Guardrail Lab" } else { "Mở Guardrail Tester" };
        if ui.small_button(guard_toggle).clicked() {
            state.show_dev_tools = !state.show_dev_tools;
        }
    });
    ui.add_space(8.0);

    if state.show_dev_tools {
        ui.columns(2, |cols| {
            render_personas_panel(&mut cols[0], state);
            render_guardrail_panel(&mut cols[1], state, backend);
        });
    } else {
        render_personas_panel(ui, state);
    }
}

fn render_personas_panel(ui: &mut egui::Ui, state: &mut UiState) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Danh bạ Personas").strong().color(p.accent));
                soft_badge(ui, &state.personas.len().to_string(), p.accent, p.accent_soft);
            });
            ui.separator();
            for (idx, per) in state.personas.iter().enumerate() {
                let selected = state.selected_persona_idx == idx;
                inset_frame(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        if ui.selectable_label(selected, RichText::new(&per.name).strong().color(p.foreground)).clicked() {
                            state.selected_persona_idx = idx;
                            state.new_task_persona = per.folder.clone();
                        }
                        soft_badge(ui, &per.autonomy, p.info, p.info_soft);
                        ui.label(RichText::new(&per.title).size(11.5).color(p.muted));
                    });
                });
                ui.add_space(4.0);
            }
            if let Some(per) = state.personas.get(state.selected_persona_idx).cloned() {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("ID: {} · Domain: {}", per.id, per.domain)).strong().color(p.foreground));
                    if ui.small_button("Áp dụng cho Mission").clicked() {
                        state.mission_persona = per.folder.clone();
                        state.new_task_persona = per.folder.clone();
                        state.status_banner = Some((true, format!("Đã chọn Persona '{}' cho Mission & Tasks.", per.name)));
                    }
                });
                ui.label(RichText::new(format!("Voice: {}", per.voice_summary)).size(12.0).color(p.info));
                ui.horizontal_wrapped(|ui| {
                    for cap in &per.capabilities {
                        soft_badge(ui, cap, p.accent, p.accent_soft);
                    }
                });
                ui.add_space(4.0);
                code_frame(&p).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("persona_prompt_scroll").max_height(185.0).show(ui, |ui| {
                        ui.label(RichText::new(&per.system_prompt).monospace().size(11.5).color(p.foreground));
                    });
                });
            } else {
                empty_state(ui, &p, "Không tìm thấy Persona", "Kiểm tra thư mục personas/ trong workspace.");
            }
        });
}

fn render_guardrail_panel(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
            ui.label(RichText::new("Kiểm thử Guardrail, Redact & Provenance").strong().color(p.accent));
            ui.label("Lệnh cần kiểm tra với Enterprise Guardrail:");
            ui.add(egui::TextEdit::singleline(&mut state.guard_command).desired_width(f32::INFINITY));
            ui.label("Văn bản kiểm tra che giấu bí mật (Secret Redact):");
            ui.add(egui::TextEdit::multiline(&mut state.guard_redact_input).desired_rows(2).desired_width(f32::INFINITY));
            ui.horizontal_wrapped(|ui| {
                ui.label("Who:");
                ui.add(egui::TextEdit::singleline(&mut state.guard_prov_who).desired_width(120.0));
                ui.label("Authority:");
                egui::ComboBox::from_id_salt("prov_auth_combo")
                    .selected_text(&state.guard_prov_auth)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut state.guard_prov_auth, "information_only".into(), "information_only");
                        ui.selectable_value(&mut state.guard_prov_auth, "on_behalf".into(), "on_behalf");
                        ui.selectable_value(&mut state.guard_prov_auth, "own_request".into(), "own_request");
                    });
            });
            ui.add(egui::TextEdit::singleline(&mut state.guard_prov_what).hint_text("Mô tả nguồn dữ liệu").desired_width(f32::INFINITY));
            ui.add_space(4.0);
            if primary_button(ui, &p, "Kiểm tra An toàn & Redact", true).clicked() {
                backend.send(BackendCommand::RunGuardrailCheck {
                    command: state.guard_command.clone(),
                    text_to_redact: state.guard_redact_input.clone(),
                    provenance_who: state.guard_prov_who.clone(),
                    provenance_what: state.guard_prov_what.clone(),
                    authority: state.guard_prov_auth.clone(),
                });
            }
            if let Some(res) = &state.guard_result {
                ui.add_space(6.0);
                let (cmd_fg, cmd_bg) = if res.command_allowed { (p.success, p.success_soft) } else { (p.danger, p.danger_soft) };
                egui::Frame::NONE.fill(cmd_bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        soft_badge(ui, if res.command_allowed { "ALLOWED" } else { "BLOCKED" }, cmd_fg, p.surface);
                        ui.label(RichText::new(&res.command_message).strong().color(cmd_fg));
                    });
                });
                ui.add_space(4.0);
                let (sec_fg, sec_bg) = if res.holds_credential { (p.warning, p.warning_soft) } else { (p.success, p.success_soft) };
                egui::Frame::NONE.fill(sec_bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        soft_badge(ui, if res.holds_credential { "SECRET DETECTED" } else { "CLEAN" }, sec_fg, p.surface);
                        ui.label(RichText::new(&res.redacted_text).monospace().size(11.5).color(p.foreground));
                    });
                });
                ui.add_space(4.0);
                code_frame(&p).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("prov_out_scroll").max_height(130.0).show(ui, |ui| {
                        ui.label(RichText::new(&res.provenance_wrapped).monospace().size(11.0).color(p.text_secondary));
                    });
                });
            }
        });
}