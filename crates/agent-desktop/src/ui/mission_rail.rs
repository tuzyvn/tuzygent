use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::model::NavTab;
use crate::state::UiState;
use crate::theme::OmarchyPalette;
use crate::ui::components::{
    badge, empty_state, inset_frame, section_frame, soft_badge, status_dot, status_tone,
};
use agent_domain::TaskStatus;
use eframe::egui::{self, RichText};

pub fn render_context_rail(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &DesktopBackend,
    p: &OmarchyPalette,
) {
    section_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Engines khả dụng").strong().color(p.foreground));
            soft_badge(ui, &format!("{}", state.engines.len()), p.accent, p.accent_soft);
        });
        ui.label(RichText::new("Bấm vào engine để chọn cố định hoặc để Auto.").size(11.5).color(p.muted));
        ui.separator();
        for eng in &state.engines {
            inset_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    status_dot(ui, if eng.available { p.success } else { p.warning });
                    if ui.selectable_label(state.mission_engine == eng.name, RichText::new(&eng.name).strong()).clicked() {
                        state.mission_engine = eng.name.clone();
                    }
                    soft_badge(
                        ui,
                        if eng.available { "READY" } else { "MISSING" },
                        if eng.available { p.success } else { p.warning },
                        if eng.available { p.success_soft } else { p.warning_soft },
                    );
                });
                ui.label(RichText::new(&eng.binary_hint).size(11.0).color(p.muted));
            });
            ui.add_space(4.0);
        }
        if state.engines.is_empty() {
            empty_state(ui, p, "Chưa phát hiện engine", "Bấm Làm mới hoặc kiểm tra tab Engine & Sandbox.");
        }
    });

    ui.add_space(8.0);
    section_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Lịch sử đã lưu ({})", state.missions.len())).strong().color(p.foreground));
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("mission_history_rail").max_height(155.0).show(ui, |ui| {
            let mut picked: Option<(crate::model::MissionMode, String)> = None;
            for m in state.missions.iter().rev().take(6) {
                inset_frame(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&m.started_at).size(10.5).color(p.muted));
                        soft_badge(ui, &m.engine, p.accent, p.accent_soft);
                        if !m.changed_files.is_empty() {
                            soft_badge(ui, &format!("{}f", m.changed_files.len()), p.warning, p.warning_soft);
                        }
                        if ui.small_button("Nạp").clicked() {
                            picked = Some((m.mode, m.prompt.clone()));
                        }
                    });
                    let snippet: String = m.prompt.chars().take(46).collect();
                    ui.label(RichText::new(snippet).size(11.5).color(p.text_secondary));
                });
                ui.add_space(3.0);
            }
            if let Some((mode, prompt)) = picked {
                state.mission_mode = mode;
                state.mission_prompt = prompt;
            }
            if state.missions.is_empty() {
                empty_state(ui, p, "Chưa có phiên đã lưu", "Lịch sử mỗi workspace tự động lưu sau khi chạy xong.");
            }
        });
    });

    ui.add_space(8.0);
    section_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Tác vụ gần đây ({})", state.tasks.len())).strong().color(p.foreground));
            if ui.small_button("Mở Tasks →").clicked() {
                state.active_tab = NavTab::Tasks;
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("mission_tasks_rail").max_height(145.0).show(ui, |ui| {
            for t in state.tasks.iter().take(6) {
                let st = format!("{:?}", t.status);
                let short_st = st.split('{').next().unwrap_or(&st).trim();
                let (fg, bg) = status_tone(p, &st);
                ui.horizontal(|ui| {
                    soft_badge(ui, short_st, fg, bg);
                    ui.label(RichText::new(t.title.chars().take(18).collect::<String>()).size(12.0).color(p.foreground));
                    if matches!(t.status, TaskStatus::Queued) && ui.small_button("Chạy ▶").clicked() {
                        backend.send(BackendCommand::DispatchQueuedTask { task_id: t.id.0.clone(), engine: None });
                    }
                });
                ui.add_space(2.0);
            }
            if state.tasks.is_empty() {
                empty_state(ui, p, "Chưa có tác vụ", "Gửi OODA Tự hành hoặc tạo task mới ở tab Tác vụ.");
            }
        });
    });

    ui.add_space(8.0);
    section_frame(p).show(ui, |ui| {
        ui.label(RichText::new("Sự kiện Bus gần nhất").strong().color(p.foreground));
        ui.separator();
        egui::ScrollArea::vertical().id_salt("mission_bus_rail").max_height(115.0).show(ui, |ui| {
            for ev in state.event_bus.iter().rev().take(6) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&ev.time).monospace().size(10.5).color(p.muted));
                    badge(ui, &ev.event_type, p.info);
                });
                ui.label(RichText::new(&ev.summary).size(11.5).color(p.text_secondary));
                ui.add_space(3.0);
            }
            if state.event_bus.is_empty() {
                ui.label(RichText::new("Chưa có sự kiện runtime.").size(11.5).color(p.muted));
            }
        });
    });
}