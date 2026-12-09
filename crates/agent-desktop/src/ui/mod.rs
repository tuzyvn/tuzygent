pub mod chrome;
pub mod components;
pub mod dag_canvas;
pub mod dashboard;
pub mod dir_picker;
pub mod engines;
pub mod markdown;
pub mod memory;
pub mod mission;
pub mod mission_cards;
pub mod mission_rail;
pub mod personas;
pub mod rig;
pub mod tasks;
pub mod tools_mcp;
pub mod workflows;

use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::model::NavTab;
use crate::state::UiState;
pub use chrome::{render_side_nav, render_top_bar};
use components::primary_button;
use eframe::egui::{self, Key, Margin, RichText};

pub fn handle_shortcuts(ctx: &egui::Context, state: &mut UiState, backend: &DesktopBackend) {
    if ctx.wants_keyboard_input() {
        return;
    }
    ctx.input(|i| {
        if i.modifiers.ctrl {
            let num_keys = [
                (Key::Num1, NavTab::Mission),
                (Key::Num2, NavTab::Overview),
                (Key::Num3, NavTab::Tasks),
                (Key::Num4, NavTab::Rig),
                (Key::Num5, NavTab::Workflows),
                (Key::Num6, NavTab::Engines),
                (Key::Num8, NavTab::Memory),
                (Key::Num9, NavTab::Personas),
                (Key::Num0, NavTab::Mcp),
            ];
            for (k, tab) in num_keys {
                if i.key_pressed(k) {
                    switch_tab(state, backend, tab);
                }
            }
            if i.key_pressed(Key::R) {
                refresh_active_tab(state, backend);
            }
        }
        if i.key_pressed(Key::Questionmark) || i.key_pressed(Key::F1) {
            state.show_help_modal = !state.show_help_modal;
        }
    });
}

pub fn switch_tab(state: &mut UiState, backend: &DesktopBackend, tab: NavTab) {
    state.active_tab = tab;
    refresh_active_tab(state, backend);
}

pub fn refresh_active_tab(state: &UiState, backend: &DesktopBackend) {
    match state.active_tab {
        NavTab::Mission => {
            backend.send(BackendCommand::RefreshOverview);
            backend.send(BackendCommand::RefreshMissions);
            backend.send(BackendCommand::RefreshTasks { filter_status: "all".into() });
            backend.send(BackendCommand::RefreshEngines);
            backend.send(BackendCommand::RefreshPersonas);
        }
        NavTab::Overview => backend.send(BackendCommand::RefreshOverview),
        NavTab::Tasks => {
            backend.send(BackendCommand::RefreshTasks { filter_status: state.task_filter.clone() });
        }
        NavTab::Rig => backend.send(BackendCommand::RefreshRig),
        NavTab::Workflows => {}
        NavTab::Engines => backend.send(BackendCommand::RefreshEngines),
        NavTab::Memory => backend.send(BackendCommand::RefreshMemory {
            project: state.mem_project.clone(),
            persona: state.mem_persona.clone(),
            query: state.mem_query.clone(),
        }),
        NavTab::Personas => backend.send(BackendCommand::RefreshPersonas),
        NavTab::Mcp => backend.send(BackendCommand::FetchDaemonDiagnostics),
    }
}

pub fn render_central_tab(ctx: &egui::Context, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    let panel_frame = egui::Frame::NONE
        .fill(p.background)
        .inner_margin(Margin::same(14));

    egui::CentralPanel::default().frame(panel_frame).show(ctx, |ui| {
        egui::ScrollArea::vertical().id_salt("main_tab_scroll").show(ui, |ui| match state.active_tab {
            NavTab::Mission => mission::render(ui, state, backend),
            NavTab::Overview => dashboard::render(ui, state, backend),
            NavTab::Tasks => tasks::render(ui, state, backend),
            NavTab::Rig => rig::render(ui, state, backend),
            NavTab::Workflows => workflows::render(ui, state, backend),
            NavTab::Engines => engines::render(ui, state, backend),
            NavTab::Memory => memory::render(ui, state, backend),
            NavTab::Personas => personas::render(ui, state, backend),
            NavTab::Mcp => tools_mcp::render(ui, state, backend),
        });
    });

    dir_picker::render_dir_picker_modal(ctx, state, backend);

    if state.show_help_modal {
        egui::Window::new("Phím tắt & Hướng dẫn Tuzygent Desktop")
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("Điều hướng nhanh").strong().color(p.accent));
                ui.label("• Ctrl + 1..0 : Chuyển nhanh giữa 10 màn hình điều khiển");
                ui.label("• Ctrl + R    : Làm mới dữ liệu màn hình hiện tại");
                ui.label("• Ctrl + Enter: Gửi yêu cầu ngay trong khung Giao việc");
                ui.label("• ? / F1      : Bật / Tắt bảng hướng dẫn");
                ui.separator();
                ui.label(RichText::new("Kiến trúc Hybrid").strong().color(p.accent));
                ui.label("• Local SDK   : Đọc/ghi trực tiếp SQLite, Rig, Workflow, Memory, MCP");
                ui.label("• Daemon      : Kết nối agent-server REST + WebSocket Live Bus");
                ui.add_space(6.0);
                if primary_button(ui, &p, "Đóng", true).clicked() {
                    state.show_help_modal = false;
                }
            });
    }
}