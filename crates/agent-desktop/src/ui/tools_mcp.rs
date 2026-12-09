use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    code_frame, page_header, primary_button, secondary_button, section_frame, soft_badge,
};
use eframe::egui::{self, RichText};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    page_header(
        ui,
        &p,
        "MCP JSON-RPC Console & Daemon Diagnostics",
        "Gửi JSON-RPC 2.0 tới tuzygent MCP server và theo dõi /health, /metrics của Daemon.",
    );
    ui.add_space(8.0);

    ui.columns(2, |cols| {
        section_frame(&p).show(&mut cols[0], |ui| {
            ui.label(RichText::new("MCP JSON-RPC 2.0 Console").strong().color(p.accent));
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("tools/list").clicked() {
                    state.mcp_request_json = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#.into();
                }
                if ui.small_button("rig_list_targets").clicked() {
                    state.mcp_request_json = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tuzygent_rig_list_targets","arguments":{}}}"#.into();
                }
                if ui.small_button("workflow_dry_run").clicked() {
                    state.mcp_request_json = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tuzygent_workflow_dry_run","arguments":{"workflow":{"id":"demo","name":"Demo","nodes":[{"id":"t1","type":"triggerNode","data":{"label":"Start"}}],"edges":[]}}}}"#.into();
                }
                if primary_button(ui, &p, "Gửi JSON-RPC ▶", !state.mcp_request_json.trim().is_empty()).clicked() {
                    backend.send(BackendCommand::McpSendRaw { json_rpc: state.mcp_request_json.clone() });
                }
            });
            ui.add(egui::TextEdit::multiline(&mut state.mcp_request_json).code_editor().desired_rows(5).desired_width(f32::INFINITY));
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Phản hồi MCP:").strong().color(p.foreground));
                if !state.mcp_response_json.is_empty() && ui.small_button("Sao chép").clicked() {
                    ui.ctx().copy_text(state.mcp_response_json.clone());
                }
            });
            egui::ScrollArea::vertical().id_salt("mcp_resp_scroll").max_height(195.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut state.mcp_response_json).code_editor().desired_rows(9).desired_width(f32::INFINITY));
            });
            if !state.mcp_tools.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for t in &state.mcp_tools {
                        soft_badge(ui, t, p.info, p.info_soft);
                    }
                });
            }
        });

        section_frame(&p).show(&mut cols[1], |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Daemon Health & Prometheus Metrics").strong().color(p.accent));
                if secondary_button(ui, &p, "Tải /health & /metrics").clicked() {
                    backend.send(BackendCommand::FetchDaemonDiagnostics);
                }
            });
            ui.label(RichText::new(format!("Endpoint: {}", state.daemon.base_url)).size(11.5).color(p.muted));
            ui.separator();
            ui.label(RichText::new("/health:").strong().color(p.foreground));
            code_frame(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let h = if state.daemon_health_json.is_empty() { "(Chưa tải)" } else { &state.daemon_health_json };
                ui.label(RichText::new(h).monospace().size(11.5).color(p.success));
            });
            ui.add_space(6.0);
            ui.label(RichText::new("/metrics:").strong().color(p.foreground));
            code_frame(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt("daemon_metrics_scroll").max_height(240.0).show(ui, |ui| {
                    let m = if state.daemon_metrics_text.is_empty() { "(Chưa tải)" } else { &state.daemon_metrics_text };
                    ui.label(RichText::new(m).monospace().size(11.0).color(p.text_secondary));
                });
            });
        });
    });
}