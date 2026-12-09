use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    danger_button, empty_state, inset_frame, page_header, primary_button, secondary_button,
    section_frame, soft_badge, status_dot, status_tone,
};
use eframe::egui::{self, RichText};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let rig_title = if state.rig_name.is_empty() { "Workspace Roster" } else { &state.rig_name };
            page_header(
                ui,
                &p,
                &format!("Rig: {rig_title}"),
                "Quản lý Persistent Seats, @targets đa agent và KernelOperator coordination.",
            );
            soft_badge(ui, if state.rig_yaml_found { "rig.yaml" } else { "agents/*.md" }, p.info, p.info_soft);
            if secondary_button(ui, &p, "Làm mới").clicked() {
                backend.send(BackendCommand::RefreshRig);
            }
            if primary_button(ui, &p, "Boot Seats", true).clicked() {
                backend.send(BackendCommand::RigBootSeats);
            }
            if danger_button(ui, &p, "Shutdown Seats").clicked() {
                backend.send(BackendCommand::RigShutdownSeats);
            }
            if secondary_button(ui, &p, "Tạo Snapshot").clicked() {
                backend.send(BackendCommand::RigSnapshotCreate);
            }
        });
        if !state.rig_snapshot_path.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Snapshot path:").color(p.text_secondary));
                ui.add(egui::TextEdit::singleline(&mut state.rig_snapshot_path).desired_width(360.0));
                if secondary_button(ui, &p, "Restore Snapshot").clicked() {
                    backend.send(BackendCommand::RigSnapshotRestore { path: state.rig_snapshot_path.clone() });
                }
            });
        }
    });

    ui.add_space(8.0);
    ui.columns(2, |cols| {
        section_frame(&p).show(&mut cols[0], |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Persistent Seats").strong().color(p.foreground));
                soft_badge(ui, &state.rig_seats.len().to_string(), p.accent, p.accent_soft);
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("rig_seats_scroll").max_height(190.0).show(ui, |ui| {
                for seat in &state.rig_seats {
                    inset_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            status_dot(ui, if seat.is_active { p.success } else { p.muted });
                            soft_badge(
                                ui,
                                if seat.is_active { "ACTIVE" } else { "IDLE" },
                                if seat.is_active { p.success } else { p.warning },
                                if seat.is_active { p.success_soft } else { p.warning_soft },
                            );
                            ui.label(RichText::new(&seat.name).strong().color(p.foreground));
                            ui.label(RichText::new(format!("[{}] {} ({})", seat.seat_id, seat.role, seat.engine)).size(11.5).color(p.muted));
                        });
                    });
                    ui.add_space(4.0);
                }
                if state.rig_seats.is_empty() {
                    empty_state(ui, &p, "Chưa có seats hoạt động", "Nhấn 'Làm mới' hoặc 'Boot Seats' để khởi tạo roster.");
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Subagent Targets (@targets)").strong().color(p.foreground));
                soft_badge(ui, &state.rig_targets.len().to_string(), p.info, p.info_soft);
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("rig_targets_scroll").max_height(190.0).show(ui, |ui| {
                for tgt in &state.rig_targets {
                    inset_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            let is_picked = state.rig_coord_target == tgt.id;
                            if ui.selectable_label(is_picked, RichText::new(&tgt.name).strong().color(p.foreground)).clicked() {
                                state.rig_coord_target = tgt.id.clone();
                            }
                            soft_badge(ui, &tgt.snapshot_ref, p.accent, p.accent_soft);
                            if ui.small_button("Chọn phối hợp").clicked() {
                                state.rig_coord_target = tgt.id.clone();
                            }
                        });
                        ui.label(RichText::new(&tgt.description).size(11.5).color(p.text_secondary));
                        if !tgt.capabilities.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for cap in &tgt.capabilities {
                                    soft_badge(ui, cap, p.info, p.info_soft);
                                }
                            });
                        }
                    });
                    ui.add_space(4.0);
                }
            });
        });

        section_frame(&p).show(&mut cols[1], |ui| {
            ui.label(RichText::new("Điều phối KernelOperator & coordinate_bots").strong().color(p.accent));
            ui.horizontal_wrapped(|ui| {
                ui.label("Engine override:");
                let eng_lbl = if state.rig_engine_override.trim().is_empty() { "Tự động".into() } else { state.rig_engine_override.clone() };
                egui::ComboBox::from_id_salt("rig_eng_override_combo")
                    .selected_text(eng_lbl)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut state.rig_engine_override, String::new(), "Tự động");
                        for eng in &state.engines {
                            ui.selectable_value(&mut state.rig_engine_override, eng.name.clone(), &eng.name);
                        }
                    });
                ui.label("Max hops:");
                ui.add(egui::DragValue::new(&mut state.rig_coord_hops).range(1..=8));
                ui.label("Target ID:");
                ui.add(egui::TextEdit::singleline(&mut state.rig_coord_target).hint_text("bot-id").desired_width(130.0));
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Mục tiêu Rig / Hướng dẫn coordination:").color(p.text_secondary));
            ui.add(egui::TextEdit::multiline(&mut state.rig_goal).desired_rows(3).desired_width(f32::INFINITY));
            ui.add_space(4.0);
            let eng = (!state.rig_engine_override.trim().is_empty()).then(|| state.rig_engine_override.clone());
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, &p, "Chạy Rig Goal ▶", !state.rig_goal.trim().is_empty()).clicked() {
                    backend.send(BackendCommand::RigExecuteGoal { goal: state.rig_goal.clone(), engine: eng.clone() });
                }
                if secondary_button(ui, &p, "Coordinate Bot →").clicked() && !state.rig_coord_target.trim().is_empty() {
                    backend.send(BackendCommand::RigCoordinate {
                        target_id: state.rig_coord_target.clone(),
                        goal: state.rig_goal.clone(),
                        max_hops: state.rig_coord_hops,
                        engine: eng,
                    });
                }
            });

            ui.separator();
            egui::ScrollArea::vertical().id_salt("rig_output_scroll").max_height(255.0).show(ui, |ui| {
                if let Some(coord) = &state.rig_last_coord {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("Thread {} ({} hops)", coord.thread_id, coord.hops)).strong());
                        soft_badge(
                            ui,
                            if coord.cycle_detected { "CYCLE GUARD" } else { "NO CYCLE" },
                            if coord.cycle_detected { p.danger } else { p.success },
                            if coord.cycle_detected { p.danger_soft } else { p.success_soft },
                        );
                    });
                    for step in &coord.steps {
                        inset_frame(&p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let (fg, bg) = status_tone(&p, &step.status);
                            ui.horizontal_wrapped(|ui| {
                                soft_badge(ui, &format!("Hop {}", step.hop_index), p.info, p.info_soft);
                                ui.label(RichText::new(&step.target_id).strong());
                                soft_badge(ui, &step.status, fg, bg);
                            });
                            if !step.output_preview.is_empty() {
                                ui.label(RichText::new(&step.output_preview).size(11.5).color(p.text_secondary));
                            }
                        });
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new(&coord.final_summary).color(p.foreground));
                }
                if let Some(sum) = &state.rig_last_summary {
                    ui.add_space(6.0);
                    inset_frame(&p).show(ui, |ui| {
                        ui.label(RichText::new(format!("Rig Synthesis ({}): {}", sum.status, sum.operator_synthesis)).color(p.success).strong());
                    });
                }
            });
        });
    });
}