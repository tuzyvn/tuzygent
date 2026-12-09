use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    code_frame, empty_state, kpi_card, page_header, secondary_button, section_frame, soft_badge,
    status_color, status_tone,
};
use eframe::egui::{self, CornerRadius, Margin, Rect, RichText, Sense, Vec2};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    ui.horizontal_wrapped(|ui| {
        page_header(
            ui,
            &p,
            "Tổng quan Hệ thống & Live Event Bus",
            "Giám sát trạng thái workspace, chỉ số vận hành và luồng sự kiện thời gian thực.",
        );
        ui.add_space(12.0);
        if secondary_button(ui, &p, "Làm mới tất cả").clicked() {
            backend.send(BackendCommand::RefreshOverview);
        }
    });
    ui.add_space(8.0);

    ui.horizontal_wrapped(|ui| {
        let mode_lbl = state.mode.label();
        let ver = if state.overview.health_version.is_empty() {
            "Local In-Process"
        } else {
            &state.overview.health_version
        };
        kpi_card(ui, &p, "CHẾ ĐỘ HOẠT ĐỘNG", mode_lbl, ver, p.accent);
        kpi_card(
            ui,
            &p,
            "TỔNG TÁC VỤ",
            &state.overview.total_tasks.to_string(),
            &format!("{} engine khả dụng", state.overview.available_engines.len()),
            p.info,
        );
        kpi_card(
            ui,
            &p,
            "ENGINE MẶC ĐỊNH",
            if state.overview.engine_default.is_empty() {
                "auto"
            } else {
                &state.overview.engine_default
            },
            &state.overview.available_engines.join(", "),
            p.success,
        );
        kpi_card(
            ui,
            &p,
            "RIG / TARGETS",
            &format!("{} / {}", state.overview.seats_count, state.overview.targets_count),
            state.overview.rig_name.as_deref().unwrap_or("Workspace"),
            p.accent,
        );
        kpi_card(
            ui,
            &p,
            "TRÍ NHỚ & KỸ NĂNG",
            &format!("{} / {}", state.overview.lessons_count, state.overview.skills_count),
            "Lessons / Skills",
            p.info,
        );
    });

    ui.add_space(8.0);
    section_frame(&p).show(ui, |ui| {
        ui.label(RichText::new("Phân bố trạng thái Tác vụ").strong().color(p.foreground));
        if state.overview.task_counts.is_empty() {
            ui.label(RichText::new("Chưa có dữ liệu tác vụ trong SQLite.").size(12.0).color(p.muted));
        } else {
            let total: usize = state.overview.task_counts.values().sum();
            if total > 0 {
                let (bar_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width().max(120.0), 10.0),
                    Sense::hover(),
                );
                ui.painter().rect_filled(bar_rect, CornerRadius::same(5), p.surface_elevated);
                let mut cur_x = bar_rect.min.x;
                for (status, &count) in &state.overview.task_counts {
                    let seg_w = (count as f32 / total as f32) * bar_rect.width();
                    if seg_w >= 2.0 {
                        let seg = Rect::from_min_size(
                            egui::pos2(cur_x, bar_rect.min.y),
                            Vec2::new((seg_w - 1.5).max(2.0), bar_rect.height()),
                        );
                        ui.painter().rect_filled(seg, CornerRadius::same(3), status_color(&p, status));
                        cur_x += seg_w;
                    }
                }
                ui.add_space(6.0);
            }
            ui.horizontal_wrapped(|ui| {
                for (status, count) in &state.overview.task_counts {
                    let (fg, bg) = status_tone(&p, status);
                    soft_badge(ui, &format!("{status}: {count}"), fg, bg);
                }
            });
        }
    });

    ui.add_space(8.0);
    section_frame(&p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Luồng sự kiện InterAgentBus / WebSocket").strong().color(p.foreground));
            ui.label(RichText::new("Lọc:").color(p.text_secondary));
            ui.add(egui::TextEdit::singleline(&mut state.event_filter).hint_text("event, source...").desired_width(175.0));
            let pause_lbl = if state.event_paused { "Tiếp tục" } else { "Tạm dừng" };
            if ui.button(pause_lbl).clicked() {
                state.event_paused = !state.event_paused;
            }
            if ui.button("Xóa log").clicked() {
                state.event_bus.clear();
                state.selected_event_idx = None;
            }
            if ui.button("Kết nối lại WS").clicked() {
                backend.send(BackendCommand::ReconnectWs);
            }
            let (ev_fg, ev_bg) = if state.ws_connected { (p.success, p.success_soft) } else { (p.info, p.info_soft) };
            soft_badge(ui, &format!("{} sự kiện", state.event_bus.len()), ev_fg, ev_bg);
        });
        ui.separator();

        let filter = state.event_filter.trim().to_ascii_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("overview_event_bus")
            .max_height(250.0)
            .show(ui, |ui| {
                let mut shown = 0usize;
                for (orig_idx, ev) in state.event_bus.iter().enumerate().rev() {
                    if !filter.is_empty()
                        && !ev.event_type.to_ascii_lowercase().contains(&filter)
                        && !ev.source.to_ascii_lowercase().contains(&filter)
                        && !ev.summary.to_ascii_lowercase().contains(&filter)
                    {
                        continue;
                    }
                    let is_selected = state.selected_event_idx == Some(orig_idx);
                    let row_bg = if is_selected {
                        p.accent_soft
                    } else if shown.is_multiple_of(2) {
                        p.surface
                    } else {
                        p.surface_elevated
                    };
                    shown += 1;

                    let row_resp = egui::Frame::NONE
                        .fill(row_bg)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&ev.time).monospace().size(11.5).color(p.muted));
                                let (fg, bg) = status_tone(&p, &ev.event_type);
                                soft_badge(ui, &ev.event_type, fg, bg);
                                let route = format!(
                                    "{} -> {}",
                                    ev.from_agent,
                                    if ev.to_agent.is_empty() { "*" } else { &ev.to_agent }
                                );
                                ui.label(RichText::new(route).size(12.0).strong().color(p.info));
                                if ui.selectable_label(is_selected, RichText::new(&ev.summary).size(12.0).color(p.foreground)).clicked() {
                                    state.selected_event_idx = if is_selected { None } else { Some(orig_idx) };
                                }
                            });
                        });
                    if row_resp.response.interact(Sense::click()).clicked() {
                        state.selected_event_idx = if is_selected { None } else { Some(orig_idx) };
                    }
                }
                if shown == 0 {
                    empty_state(
                        ui,
                        &p,
                        "Chưa có sự kiện nào khớp bộ lọc",
                        "Hãy chạy OODA, điều phối Rig hoặc bật chế độ Daemon WS để quan sát sự kiện.",
                    );
                }
            });

        if let Some(ev) = state.selected_event_idx.and_then(|i| state.event_bus.get(i)).cloned() {
            ui.add_space(6.0);
            code_frame(&p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Payload JSON Inspector · {} ({})", ev.event_type, ev.time)).strong().color(p.accent));
                    if ui.small_button("Sao chép JSON").clicked() {
                        ui.ctx().copy_text(ev.payload_json.clone());
                    }
                    if ui.small_button("Đóng").clicked() {
                        state.selected_event_idx = None;
                    }
                });
                egui::ScrollArea::vertical().id_salt("event_payload_scroll").max_height(120.0).show(ui, |ui| {
                    ui.label(RichText::new(&ev.payload_json).monospace().size(11.5).color(p.text_secondary));
                });
            });
        }
    });
}