use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::model::{ConnectionMode, NavGroup, NavTab};
use crate::state::UiState;
use crate::ui::components::{
    blend_ui, danger_button, inset_frame, primary_button, soft_badge, status_dot, subtab_button,
};
use crate::ui::{dir_picker, refresh_active_tab, switch_tab};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Stroke, Vec2};
use std::path::PathBuf;

pub fn render_top_bar(ctx: &egui::Context, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    let frame = egui::Frame::NONE
        .fill(p.surface)
        .inner_margin(Margin::symmetric(14, 8))
        .stroke(Stroke::new(1.0_f32, p.border));

    egui::TopBottomPanel::top("top_control_bar")
        .frame(frame)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                // Brand emblem + title
                let (brand_rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                ui.painter().rect_filled(brand_rect, CornerRadius::same(6), p.accent);
                ui.painter().text(
                    brand_rect.center(),
                    Align2::CENTER_CENTER,
                    "T",
                    FontId::proportional(14.0),
                    p.on_accent,
                );
                ui.label(RichText::new("TUZYGENT").color(p.foreground).strong().size(15.5));
                soft_badge(ui, &p.source_label, p.accent, p.accent_soft);
                ui.separator();

                // Compact workspace breadcrumb pill or inline path editor
                if !state.workspace_editing {
                    let ws_name = state
                        .workspace
                        .file_name()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| state.workspace.display().to_string());
                    let ws_btn = egui::Button::new(
                        RichText::new(format!("📁 {ws_name}")).color(p.foreground).strong(),
                    )
                    .fill(p.surface_elevated)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(8));
                    if ui
                        .add(ws_btn)
                        .on_hover_text(format!("{}\n(Bấm để chọn thư mục)", state.workspace.display()))
                        .clicked()
                    {
                        dir_picker::open_dir_picker(state);
                    }
                    if ui.small_button("Sửa đường dẫn").clicked() {
                        state.workspace_input = state.workspace.display().to_string();
                        state.workspace_editing = true;
                    }
                } else {
                    ui.add(egui::TextEdit::singleline(&mut state.workspace_input).desired_width(220.0));
                    if primary_button(ui, &p, "Áp dụng", true).clicked() {
                        state.workspace = PathBuf::from(state.workspace_input.trim());
                        state.workspace_editing = false;
                        backend.send(BackendCommand::SetConfig {
                            workspace: state.workspace.clone(),
                            mode: state.mode,
                            daemon: state.daemon.clone(),
                        });
                        refresh_active_tab(state, backend);
                    }
                    if ui.small_button("Hủy").clicked() {
                        state.workspace_input = state.workspace.display().to_string();
                        state.workspace_editing = false;
                    }
                }

                ui.separator();
                for mode in [ConnectionMode::Local, ConnectionMode::Daemon] {
                    if subtab_button(ui, &p, state.mode == mode, mode.label()) && state.mode != mode {
                        state.mode = mode;
                        backend.send(BackendCommand::SetConfig {
                            workspace: state.workspace.clone(),
                            mode: state.mode,
                            daemon: state.daemon.clone(),
                        });
                        refresh_active_tab(state, backend);
                    }
                }

                if state.managed_daemon_running {
                    if danger_button(ui, &p, "Dừng Daemon").clicked() {
                        backend.send(BackendCommand::StopManagedDaemon);
                    }
                } else if ui.small_button("Khởi động Daemon").clicked() {
                    backend.send(BackendCommand::StartManagedDaemon);
                }

                if state.mode == ConnectionMode::Local {
                    soft_badge(ui, "LOCAL READY", p.success, p.success_soft);
                } else if state.ws_connected {
                    soft_badge(ui, "DAEMON LIVE", p.success, p.success_soft);
                } else {
                    soft_badge(ui, "DAEMON OFF", p.danger, p.danger_soft);
                }

                if ui.button("?").on_hover_text("Phím tắt & Hướng dẫn (F1)").clicked() {
                    state.show_help_modal = !state.show_help_modal;
                }
            });

            if state.mode == ConnectionMode::Daemon {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Endpoint:").size(12.0).color(p.muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut state.daemon.base_url)
                            .hint_text("http://127.0.0.1:8080")
                            .desired_width(180.0),
                    );
                    ui.label(RichText::new("Token:").size(12.0).color(p.muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut state.daemon.api_token)
                            .password(true)
                            .hint_text("API Token")
                            .desired_width(120.0),
                    );
                    if primary_button(ui, &p, "Kết nối", true).clicked() {
                        backend.send(BackendCommand::SetConfig {
                            workspace: state.workspace.clone(),
                            mode: state.mode,
                            daemon: state.daemon.clone(),
                        });
                        backend.send(BackendCommand::ReconnectWs);
                    }
                });
            }

            if let Some((ok, msg)) = state.status_banner.clone() {
                ui.add_space(4.0);
                let (fg, bg) = if ok { (p.success, p.success_soft) } else { (p.danger, p.danger_soft) };
                let border = blend_ui(fg, Color32::WHITE, 0.68);
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            soft_badge(ui, if ok { "OK" } else { "LỖI" }, fg, p.surface);
                            ui.label(RichText::new(&msg).size(12.5).color(fg));
                            if ui.small_button("×").on_hover_text("Đóng thông báo").clicked() {
                                state.status_banner = None;
                            }
                        });
                    });
            }
        });
}

pub fn render_side_nav(ctx: &egui::Context, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    let frame = egui::Frame::NONE
        .fill(p.sidebar_bg)
        .inner_margin(Margin::symmetric(10, 12))
        .stroke(Stroke::new(1.0_f32, p.border));

    egui::SidePanel::left("nav_rail")
        .default_width(226.0)
        .min_width(204.0)
        .frame(frame)
        .show(ctx, |ui| {
            for (g_idx, group) in NavGroup::PRIMARY.iter().enumerate() {
                if g_idx > 0 {
                    ui.add_space(10.0);
                }
                ui.label(RichText::new(group.title()).size(10.5).strong().color(p.muted));
                ui.add_space(3.0);
                for &tab in group.tabs() {
                    render_nav_item(ui, state, backend, &p, tab);
                }
            }

            ui.add_space(10.0);
            let dev_open = state.show_dev_tools || state.active_tab == NavTab::Mcp;
            let arrow = if dev_open { "▾" } else { "▸" };
            let dev_btn = egui::Button::new(
                RichText::new(format!("{arrow} Công cụ phát triển"))
                    .size(11.0)
                    .strong()
                    .color(if dev_open { p.accent } else { p.muted }),
            )
            .fill(if dev_open { p.accent_soft } else { Color32::TRANSPARENT })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6));
            if ui
                .add(dev_btn)
                .on_hover_text("Bật/ẩn MCP & Daemon cùng các bảng kiểm thử Labs")
                .clicked()
            {
                state.show_dev_tools = !state.show_dev_tools;
            }
            if dev_open {
                ui.add_space(3.0);
                for &tab in NavGroup::DevTools.tabs() {
                    render_nav_item(ui, state, backend, &p, tab);
                }
                ui.label(
                    RichText::new("Grounding · Refinement · Sandbox · Guardrail đang bật")
                        .size(10.0)
                        .color(p.muted),
                );
            }

            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                inset_frame(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let dot_col = if state.ws_connected || state.mode == ConnectionMode::Local {
                            p.success
                        } else {
                            p.danger
                        };
                        status_dot(ui, dot_col);
                        let st_txt = if state.ws_detail.is_empty() {
                            state.mode.label().to_string()
                        } else {
                            state.ws_detail.clone()
                        };
                        ui.label(RichText::new(st_txt).size(11.5).strong().color(p.text_secondary));
                    });
                    ui.label(RichText::new("Ctrl+1..0 Đổi tab · Ctrl+R Làm mới · ?").size(10.5).color(p.muted));
                });
            });
        });
}

fn render_nav_item(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &DesktopBackend,
    p: &crate::theme::OmarchyPalette,
    tab: NavTab,
) {
    let selected = state.active_tab == tab;
    let avail_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, 31.0), egui::Sense::click());
    let bg = if selected {
        p.accent_soft
    } else if resp.hovered() {
        blend_ui(p.sidebar_bg, p.accent_soft, 0.75)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    if selected {
        let bar = Rect::from_min_size(
            rect.min + Vec2::new(0.0, 5.0),
            Vec2::new(3.5, rect.height() - 10.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
    }
    let txt_color = if selected { p.accent } else { p.text_secondary };
    ui.painter().text(
        rect.min + Vec2::new(12.0, rect.height() * 0.5),
        Align2::LEFT_CENTER,
        tab.short_label(),
        FontId::proportional(13.0),
        txt_color,
    );

    if let Some(badge_txt) = nav_live_counter(state, tab) {
        let pill_bg = if selected { p.surface } else { p.border };
        let pill_fg = if selected { p.accent } else { p.text_secondary };
        let pill_rect = Rect::from_center_size(
            egui::pos2(rect.max.x - 22.0, rect.center().y),
            Vec2::new(34.0, 18.0),
        );
        ui.painter().rect_filled(pill_rect, CornerRadius::same(6), pill_bg);
        ui.painter().text(
            pill_rect.center(),
            Align2::CENTER_CENTER,
            badge_txt,
            FontId::proportional(10.5),
            pill_fg,
        );
    } else if tab == NavTab::Mission && state.active_mission_id.is_some() {
        ui.painter().circle_filled(
            egui::pos2(rect.max.x - 14.0, rect.center().y),
            4.0,
            p.accent,
        );
    }

    let clicked = resp
        .on_hover_text(format!("{} (Ctrl+{})", tab.short_label(), tab.shortcut_key()))
        .clicked();
    if clicked {
        switch_tab(state, backend, tab);
    }
}

fn nav_live_counter(state: &UiState, tab: NavTab) -> Option<String> {
    match tab {
        NavTab::Overview if !state.event_bus.is_empty() => Some(state.event_bus.len().to_string()),
        NavTab::Tasks if !state.tasks.is_empty() => Some(state.tasks.len().to_string()),
        NavTab::Rig if !state.rig_seats.is_empty() => Some(state.rig_seats.len().to_string()),
        NavTab::Engines if !state.engines.is_empty() => {
            let ready = state.engines.iter().filter(|e| e.available).count();
            Some(format!("{ready}/{}", state.engines.len()))
        }
        _ => None,
    }
}