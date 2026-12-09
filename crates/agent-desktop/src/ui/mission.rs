use crate::backend::{daemon_mission, DesktopBackend};
use crate::messages::BackendCommand;
use crate::model::{ConnectionMode, MissionMessage, MissionMode};
use crate::state::UiState;
use crate::ui::components::{
    danger_button, page_header, primary_button, section_frame, soft_badge, subtab_button,
};
use crate::ui::mission_cards::{render_mission_card, render_welcome_cards};
use crate::ui::mission_rail::render_context_rail;
use chrono::Utc;
use eframe::egui::{self, Key, RichText};
use uuid::Uuid;

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    let total_w = ui.available_width();
    let left_w = (total_w * 0.68).max(460.0);
    let right_w = (total_w - left_w - 14.0).max(245.0);

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left_w);
            render_main_stream(ui, state, backend);
        });
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.set_width(right_w);
            render_context_rail(ui, state, backend, &p);
        });
    });
}

fn render_main_stream(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            page_header(
                ui,
                &p,
                "Trung tâm Giao việc (Mission Control)",
                &format!("Workspace: {}", state.workspace.display()),
            );
            let (conn_txt, conn_fg, conn_bg) = if state.mode == ConnectionMode::Local {
                ("LOCAL READY", p.success, p.success_soft)
            } else if state.ws_connected {
                ("DAEMON LIVE", p.success, p.success_soft)
            } else {
                ("DAEMON OFF", p.warning, p.warning_soft)
            };
            soft_badge(ui, conn_txt, conn_fg, conn_bg);
            if !state.missions.is_empty()
                && ui.small_button("Xóa lịch sử").clicked()
                && state.active_mission_id.is_none()
            {
                state.missions.clear();
                state.copied_mission_id = None;
                backend.send(BackendCommand::ClearMissions);
            }
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("mission_feed_scroll")
            .stick_to_bottom(true)
            .min_scrolled_height(300.0)
            .max_height(395.0)
            .show(ui, |ui| {
                if state.missions.is_empty() {
                    render_welcome_cards(ui, state, backend, dispatch_new_mission);
                } else {
                    let list = state.missions.clone();
                    for msg in &list {
                        render_mission_card(ui, state, msg);
                        ui.add_space(8.0);
                    }
                }
            });
    });

    if let Some(active_id) = state.active_mission_id.clone() {
        ui.add_space(8.0);
        section_frame(&p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                soft_badge(ui, "ĐANG CHẠY", p.accent, p.accent_soft);
                ui.add(
                    egui::TextEdit::singleline(&mut state.mission_supplement_input)
                        .hint_text("Nhập chỉ thị bổ sung giữa chừng (cho OODA)...")
                        .desired_width(340.0),
                );
                if ui.button("Bổ sung chỉ thị").clicked()
                    && !state.mission_supplement_input.trim().is_empty()
                {
                    backend.send(BackendCommand::SupplementMission {
                        mission_id: active_id.clone(),
                        content: state.mission_supplement_input.clone(),
                    });
                    state.mission_supplement_input.clear();
                }
                if danger_button(ui, &p, "Dừng ngay").clicked() {
                    backend.send(BackendCommand::CancelMission { mission_id: active_id });
                }
            });
        });
    }

    ui.add_space(8.0);
    render_composer(ui, state, backend);
}

fn render_composer(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for m in MissionMode::ALL {
                if subtab_button(ui, &p, state.mission_mode == m, m.label()) {
                    state.mission_mode = m;
                }
            }
            let eng_opt = (!state.mission_engine.trim().is_empty()).then_some(state.mission_engine.trim());
            let (route_txt, r_fg, r_bg) = if state.mode == ConnectionMode::Local {
                ("Route: Local SDK", p.info, p.info_soft)
            } else if daemon_mission::should_route_via_daemon(state.mission_mode, eng_opt) {
                ("Route: Daemon HTTP", p.success, p.success_soft)
            } else {
                ("Route: Local SDK (Daemon chưa hỗ trợ)", p.warning, p.warning_soft)
            };
            soft_badge(ui, route_txt, r_fg, r_bg);
        });
        ui.label(RichText::new(state.mission_mode.hint()).size(11.5).color(p.muted));
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Engine:").color(p.text_secondary));
            let cur_eng = if state.mission_engine.trim().is_empty() {
                "Tự chọn (Khả dụng)".to_string()
            } else {
                state.mission_engine.clone()
            };
            egui::ComboBox::from_id_salt("mission_eng_sel")
                .selected_text(cur_eng)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.mission_engine, String::new(), "Tự chọn (Ưu tiên sẵn sàng)");
                    for eng in &state.engines {
                        let mark = if eng.available { "●" } else { "○" };
                        let label = format!("{mark} {} ({})", eng.name, eng.binary_hint);
                        ui.selectable_value(&mut state.mission_engine, eng.name.clone(), label);
                    }
                });
            ui.label(RichText::new("Persona:").color(p.text_secondary));
            let cur_per = if state.mission_persona.trim().is_empty() {
                "(Mặc định)".to_string()
            } else {
                state.mission_persona.clone()
            };
            egui::ComboBox::from_id_salt("mission_per_sel")
                .selected_text(cur_per)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.mission_persona, String::new(), "(Mặc định)");
                    for per in &state.personas {
                        ui.selectable_value(&mut state.mission_persona, per.folder.clone(), &per.name);
                    }
                });
            if state.mission_mode == MissionMode::AutonomousOoda {
                ui.checkbox(&mut state.mission_auto_approve, "Auto-approve");
            }
            ui.checkbox(&mut state.mission_use_sandbox, "Cách ly Sandbox (bwrap/docker)");
        });

        let edit_resp = ui.add(
            egui::TextEdit::multiline(&mut state.mission_prompt)
                .hint_text("Nhập yêu cầu giao việc cho agent... (Ctrl+Enter để gửi ngay)")
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        let ctrl_enter =
            edit_resp.has_focus() && ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Enter));

        ui.horizontal(|ui| {
            let can_send = state.active_mission_id.is_none() && !state.mission_prompt.trim().is_empty();
            if primary_button(ui, &p, "Giao việc ▶", can_send).clicked() || (ctrl_enter && can_send) {
                dispatch_new_mission(state, backend);
            }
            ui.label(RichText::new("Ctrl+Enter để gửi nhanh").size(11.5).color(p.muted));
        });
    });
}

fn dispatch_new_mission(state: &mut UiState, backend: &DesktopBackend) {
    let prompt = state.mission_prompt.trim().to_string();
    if prompt.is_empty() || state.active_mission_id.is_some() {
        return;
    }
    let id = Uuid::new_v4().simple().to_string();
    let engine_label = if state.mission_engine.trim().is_empty() {
        "auto".to_string()
    } else {
        state.mission_engine.trim().to_string()
    };
    let history_context = state
        .missions
        .iter()
        .rev()
        .take(4)
        .rev()
        .map(|m| {
            format!(
                "User: {}\nAssistant: {}",
                m.prompt,
                m.output.chars().take(400).collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\n---\n");

    let eng_opt = (!state.mission_engine.trim().is_empty()).then_some(state.mission_engine.trim());
    let role = if state.mode == ConnectionMode::Daemon
        && daemon_mission::should_route_via_daemon(state.mission_mode, eng_opt)
    {
        "daemon"
    } else {
        "mission"
    };
    state.missions.push(MissionMessage {
        id: id.clone(),
        role: role.into(),
        mode: state.mission_mode,
        engine: engine_label,
        prompt: prompt.clone(),
        output: String::new(),
        status: "Đang thực thi...".into(),
        running: true,
        elapsed_ms: None,
        started_at: Utc::now().format("%Y-%m-%d %H:%M").to_string(),
        changed_files: Vec::new(),
        diff_summary: String::new(),
    });
    state.active_mission_id = Some(id.clone());
    state.mission_prompt.clear();

    backend.send(BackendCommand::SendMission {
        mission_id: id,
        mode: state.mission_mode,
        prompt,
        engine: (!state.mission_engine.trim().is_empty())
            .then(|| state.mission_engine.trim().to_string()),
        persona_id: (!state.mission_persona.trim().is_empty())
            .then(|| state.mission_persona.trim().to_string()),
        auto_approve: state.mission_auto_approve,
        use_sandbox: state.mission_use_sandbox,
        history_context,
    });
}