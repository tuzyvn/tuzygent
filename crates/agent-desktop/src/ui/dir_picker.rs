use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{inset_frame, primary_button, secondary_button, soft_badge};
use crate::ui::refresh_active_tab;
use eframe::egui::{self, RichText};
use std::path::Path;

pub fn open_dir_picker(state: &mut UiState) {
    let start = if state.workspace.is_dir() {
        state.workspace.clone()
    } else {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
    };
    state.dir_picker_path = start.clone();
    state.dir_picker_entries = list_subdirs(&start);
    state.show_dir_picker = true;
}

pub fn render_dir_picker_modal(ctx: &egui::Context, state: &mut UiState, backend: &DesktopBackend) {
    if !state.show_dir_picker {
        return;
    }
    let p = state.palette.clone();
    let mut keep_open = true;
    egui::Window::new("Chọn thư mục Workspace")
        .open(&mut keep_open)
        .resizable(true)
        .default_width(500.0)
        .show(ctx, |ui| {
            inset_frame(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if secondary_button(ui, &p, "↑ Lên 1 cấp").clicked() {
                        if let Some(parent) = state.dir_picker_path.parent() {
                            state.dir_picker_path = parent.to_path_buf();
                            state.dir_picker_entries = list_subdirs(&state.dir_picker_path);
                        }
                    }
                    ui.label(RichText::new(state.dir_picker_path.display().to_string()).strong().color(p.foreground));
                });
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("dir_picker_scroll").max_height(260.0).show(ui, |ui| {
                let entries = state.dir_picker_entries.clone();
                for sub in entries {
                    let name = sub
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("...")
                        .to_string();
                    let has_cfg = sub.join("tuzygent.toml").exists();
                    ui.horizontal(|ui| {
                        if ui.selectable_label(false, RichText::new(format!("📁 {name}")).color(p.foreground)).clicked() {
                            state.dir_picker_path = sub.clone();
                            state.dir_picker_entries = list_subdirs(&state.dir_picker_path);
                        }
                        if has_cfg {
                            soft_badge(ui, "PROJECT", p.success, p.success_soft);
                        }
                    });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if primary_button(ui, &p, "Chọn thư mục này", true).clicked() {
                    state.workspace = state.dir_picker_path.clone();
                    state.workspace_input = state.workspace.display().to_string();
                    state.workspace_editing = false;
                    backend.send(BackendCommand::SetConfig {
                        workspace: state.workspace.clone(),
                        mode: state.mode,
                        daemon: state.daemon.clone(),
                    });
                    refresh_active_tab(state, backend);
                    state.show_dir_picker = false;
                }
                if secondary_button(ui, &p, "Đóng").clicked() {
                    state.show_dir_picker = false;
                }
            });
        });
    if !keep_open {
        state.show_dir_picker = false;
    }
}

fn list_subdirs(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.starts_with('.')))
        .collect();
    dirs.sort();
    dirs
}