use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    danger_button, empty_state, inset_frame, page_header, primary_button, secondary_button,
    section_frame, soft_badge, status_tone,
};
use agent_domain::{Priority, Task, TaskStatus};
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    ui.horizontal_wrapped(|ui| {
        page_header(
            ui,
            &p,
            "Tác vụ & Vòng lặp OODA",
            "Quản lý hàng đợi tác vụ SQLite, phê duyệt thực thi và Checkpoint Replay/Fork.",
        );
        ui.add_space(12.0);
        let toggle_lbl = if state.tasks_show_create { "Thu gọn Form tạo" } else { "+ Tạo tác vụ mới" };
        if secondary_button(ui, &p, toggle_lbl).clicked() {
            state.tasks_show_create = !state.tasks_show_create;
        }
    });

    if state.tasks_show_create {
        ui.add_space(8.0);
        render_create_form(ui, state, backend);
    }

    ui.add_space(8.0);
    let total_w = ui.available_width();
    let left_w = (total_w * 0.42).max(280.0);
    let right_w = (total_w - left_w - 14.0).max(320.0);

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left_w);
            render_task_list(ui, state, backend);
        });
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.set_width(right_w);
            render_task_inspector(ui, state, backend);
        });
    });
}

fn render_create_form(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.label(RichText::new("Khởi tạo Tác vụ mới").strong().color(p.accent));
        ui.horizontal_wrapped(|ui| {
            ui.label("Tiêu đề:");
            ui.add(egui::TextEdit::singleline(&mut state.new_task_title).hint_text("Tên ngắn gọn...").desired_width(220.0));
            ui.label("Ưu tiên:");
            egui::ComboBox::from_id_salt("new_task_prio")
                .selected_text(format!("{:?}", state.new_task_priority))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.new_task_priority, Priority::Low, "Low");
                    ui.selectable_value(&mut state.new_task_priority, Priority::Normal, "Normal");
                    ui.selectable_value(&mut state.new_task_priority, Priority::High, "High");
                    ui.selectable_value(&mut state.new_task_priority, Priority::Critical, "Critical");
                });
            ui.label("Engine:");
            let eng_lbl = if state.new_task_engine.trim().is_empty() { "Mặc định".into() } else { state.new_task_engine.clone() };
            egui::ComboBox::from_id_salt("new_task_eng_combo")
                .selected_text(eng_lbl)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.new_task_engine, String::new(), "Mặc định (Tự chọn)");
                    for eng in &state.engines {
                        ui.selectable_value(&mut state.new_task_engine, eng.name.clone(), &eng.name);
                    }
                });
            ui.label("Persona:");
            let per_lbl = if state.new_task_persona.trim().is_empty() { "(Mặc định)".into() } else { state.new_task_persona.clone() };
            egui::ComboBox::from_id_salt("new_task_per_combo")
                .selected_text(per_lbl)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.new_task_persona, String::new(), "(Mặc định)");
                    for per in &state.personas {
                        ui.selectable_value(&mut state.new_task_persona, per.folder.clone(), &per.name);
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::multiline(&mut state.new_task_goal)
                    .hint_text("Mô tả mục tiêu cần agent phân rã OODA...")
                    .desired_rows(2)
                    .desired_width(470.0),
            );
            ui.vertical(|ui| {
                ui.add(egui::TextEdit::singleline(&mut state.new_task_idempotency).hint_text("Idempotency-Key (tùy chọn)").desired_width(200.0));
                ui.checkbox(&mut state.new_task_run_immediately, "Chạy OODA ngay lập tức");
                let can_submit = !state.new_task_title.trim().is_empty();
                if primary_button(ui, &p, "Gửi Tác vụ ▶", can_submit).clicked() {
                    let eng = (!state.new_task_engine.trim().is_empty()).then(|| state.new_task_engine.trim().to_string());
                    let per = (!state.new_task_persona.trim().is_empty()).then(|| state.new_task_persona.trim().to_string());
                    let idem = (!state.new_task_idempotency.trim().is_empty()).then(|| state.new_task_idempotency.trim().to_string());
                    backend.send(BackendCommand::SubmitTask {
                        title: state.new_task_title.clone(),
                        goal: state.new_task_goal.clone(),
                        priority: state.new_task_priority.clone(),
                        engine: eng,
                        persona_id: per,
                        idempotency_key: idem,
                        run_immediately: state.new_task_run_immediately,
                    });
                }
            });
        });
    });
}

fn render_task_list(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Danh sách ({})", state.tasks.len())).strong().color(p.foreground));
            egui::ComboBox::from_id_salt("task_filter_combo")
                .selected_text(&state.task_filter)
                .show_ui(ui, |ui| {
                    for st in ["all", "queued", "executing", "waiting_approval", "completed", "failed", "canceled", "quarantined"] {
                        if ui.selectable_value(&mut state.task_filter, st.to_string(), st).clicked() {
                            backend.send(BackendCommand::RefreshTasks { filter_status: st.to_string() });
                        }
                    }
                });
            if ui.button("Tải lại").clicked() {
                backend.send(BackendCommand::RefreshTasks { filter_status: state.task_filter.clone() });
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("tasks_list_scroll").max_height(410.0).show(ui, |ui| {
            for task in &state.tasks {
                let st_label = format!("{:?}", task.status);
                let short_st = st_label.split('{').next().unwrap_or(&st_label).trim();
                let selected = state.selected_task.as_ref().is_some_and(|t| t.id == task.id);
                let (fg, bg) = status_tone(&p, &st_label);
                egui::Frame::NONE
                    .fill(if selected { p.accent_soft } else { p.surface_elevated })
                    .stroke(Stroke::new(if selected { 1.3_f32 } else { 1.0_f32 }, if selected { p.accent } else { p.border }))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if ui.selectable_label(selected, RichText::new(&task.title).strong().color(p.foreground)).clicked() {
                                backend.send(BackendCommand::InspectTask { task_id: task.id.0.clone() });
                            }
                            soft_badge(ui, short_st, fg, bg);
                            if matches!(task.status, TaskStatus::Queued) && ui.small_button("Chạy ▶").clicked() {
                                backend.send(BackendCommand::DispatchQueuedTask { task_id: task.id.0.clone(), engine: task.engine_name.clone() });
                            }
                        });
                        ui.label(
                            RichText::new(format!("{} · {:?} · {} subtasks", &task.id.0[..task.id.0.len().min(8)], task.priority, task.subtasks.len()))
                                .monospace()
                                .size(11.0)
                                .color(p.muted),
                        );
                    });
                ui.add_space(4.0);
            }
            if state.tasks.is_empty() {
                empty_state(ui, &p, "Chưa có tác vụ nào", "Tạo tác vụ mới ở trên hoặc chọn bộ lọc khác.");
            }
        });
    });
}

fn render_task_inspector(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        let Some(task) = state.selected_task.clone() else {
            empty_state(
                ui,
                &p,
                "Chưa chọn tác vụ",
                "Bấm vào một tác vụ bên trái để xem chi tiết thực thi, duyệt bước hoặc replay/fork checkpoint.",
            );
            return;
        };
        render_inspector_header(ui, state, backend, &task);
        ui.separator();
        ui.label(RichText::new(format!("Subtask Execution Timeline ({})", task.subtasks.len())).strong().color(p.foreground));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("task_subtasks_scroll").max_height(215.0).show(ui, |ui| {
            if let Some(res) = &state.selected_task_result {
                egui::Frame::NONE
                    .fill(p.success_soft)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("Kết quả ({} ms): {}", res.duration_ms, res.summary)).color(p.success).strong());
                    });
                ui.add_space(6.0);
            }
            for (idx, sub) in task.subtasks.iter().enumerate() {
                inset_frame(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let st_s = format!("{:?}", sub.status);
                    let (fg, bg) = status_tone(&p, &st_s);
                    ui.horizontal_wrapped(|ui| {
                        soft_badge(ui, &format!("#{}", idx + 1), p.accent, p.accent_soft);
                        ui.label(RichText::new(&sub.title).strong().color(p.foreground));
                        soft_badge(ui, &st_s, fg, bg);
                    });
                    if let Some(out) = &sub.output_excerpt {
                        ui.label(RichText::new(out.chars().take(220).collect::<String>()).monospace().size(11.5).color(p.text_secondary));
                    }
                });
                ui.add_space(4.0);
            }
            if task.subtasks.is_empty() {
                ui.label(RichText::new("Tác vụ chưa phát sinh subtask nào.").size(12.0).color(p.muted));
            }
        });

        ui.add_space(6.0);
        egui::CollapsingHeader::new(RichText::new("Checkpoint Replay & Fork").strong().color(p.accent))
            .default_open(false)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Từ bước (1..):");
                    ui.add(egui::TextEdit::singleline(&mut state.fork_from_step).desired_width(60.0));
                    let step = state.fork_from_step.trim().parse::<usize>().ok();
                    if ui.button("Chuẩn bị Replay").clicked() {
                        backend.send(BackendCommand::ReplayTask { task_id: task.id.0.clone(), from_step: step, dispatch: false });
                    }
                    if primary_button(ui, &p, "Replay & Chạy ▶", true).clicked() {
                        backend.send(BackendCommand::ReplayTask { task_id: task.id.0.clone(), from_step: step, dispatch: true });
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut state.fork_title).hint_text("Tiêu đề nhánh fork").desired_width(160.0));
                    ui.add(egui::TextEdit::singleline(&mut state.fork_goal).hint_text("Mục tiêu mới (tùy chọn)").desired_width(190.0));
                    let step = state.fork_from_step.trim().parse::<usize>().ok();
                    let new_t = (!state.fork_title.trim().is_empty()).then(|| state.fork_title.clone());
                    let new_g = (!state.fork_goal.trim().is_empty()).then(|| state.fork_goal.clone());
                    if ui.button("Fork").clicked() {
                        backend.send(BackendCommand::ForkTask {
                            task_id: task.id.0.clone(), from_step: step, new_title: new_t.clone(), new_goal: new_g.clone(), dispatch: false,
                        });
                    }
                    if primary_button(ui, &p, "Fork & Chạy ▶", true).clicked() {
                        backend.send(BackendCommand::ForkTask {
                            task_id: task.id.0.clone(), from_step: step, new_title: new_t, new_goal: new_g, dispatch: true,
                        });
                    }
                });
            });
    });
}

fn render_inspector_header(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend, task: &Task) {
    let p = &state.palette;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&task.title).size(16.0).strong().color(p.foreground));
        let st_str = format!("{:?}", task.status);
        let (fg, bg) = status_tone(p, &st_str);
        soft_badge(ui, st_str.split('{').next().unwrap_or(&st_str).trim(), fg, bg);
    });
    ui.label(
        RichText::new(format!(
            "ID: {}  ·  Engine: {}  ·  Cập nhật: {}",
            task.id.0,
            task.engine_name.as_deref().unwrap_or("default"),
            task.updated_at.format("%Y-%m-%d %H:%M:%S")
        ))
        .size(11.5)
        .color(p.muted),
    );
    ui.label(RichText::new(&task.goal_description).color(p.text_secondary));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if matches!(task.status, TaskStatus::Queued)
            && primary_button(ui, p, "Chạy ngay ▶", true).clicked()
        {
            backend.send(BackendCommand::DispatchQueuedTask { task_id: task.id.0.clone(), engine: task.engine_name.clone() });
        }
        if matches!(task.status, TaskStatus::WaitingApproval { .. }) {
            if primary_button(ui, p, "Approve", true).clicked() {
                backend.send(BackendCommand::ApproveTask { task_id: task.id.0.clone() });
            }
            if let Some(rev) = state.selected_review_revision.clone() {
                ui.add(egui::TextEdit::singleline(&mut state.reviewer_name).desired_width(90.0));
                if ui.button("Review OK").clicked() {
                    backend.send(BackendCommand::ReviewTask { task_id: task.id.0.clone(), revision: rev.clone(), reviewer: state.reviewer_name.clone(), approved: true });
                }
                if danger_button(ui, p, "Từ chối").clicked() {
                    backend.send(BackendCommand::ReviewTask { task_id: task.id.0.clone(), revision: rev, reviewer: state.reviewer_name.clone(), approved: false });
                }
            }
        }
        if !matches!(task.status, TaskStatus::Completed | TaskStatus::Canceled { .. })
            && danger_button(ui, p, "Hủy tác vụ").clicked()
        {
            backend.send(BackendCommand::CancelTask { task_id: task.id.0.clone() });
        }
    });
}