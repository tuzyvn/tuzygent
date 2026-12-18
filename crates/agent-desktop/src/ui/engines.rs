use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    code_frame, inset_frame, page_header, primary_button, secondary_button, section_frame,
    soft_badge, status_dot,
};
use agent_runtime::SandboxMutation;
use eframe::egui::{self, CornerRadius, Margin, RichText};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    ui.horizontal_wrapped(|ui| {
        page_header(
            ui,
            &p,
            "Engines, Model Routing & Sandbox Self-Check",
            "Kiểm tra tình trạng CLI cục bộ và kiểm định bảo mật Bubblewrap/Docker.",
        );
        ui.add_space(12.0);
        if secondary_button(ui, &p, "Làm mới").clicked() {
            backend.send(BackendCommand::RefreshEngines);
            backend.send(BackendCommand::RefreshAccounts { probe: false });
        }
        soft_badge(ui, &format!("Sandbox: {}", state.sandbox_driver), p.info, p.info_soft);
        let sb_toggle = if state.show_dev_tools { "Ẩn Sandbox Self-Check" } else { "Mở Sandbox Self-Check" };
        if ui.small_button(sb_toggle).clicked() {
            state.show_dev_tools = !state.show_dev_tools;
        }
    });
    ui.add_space(8.0);

    if state.show_dev_tools {
        ui.columns(2, |cols| {
            render_engines_panel(&mut cols[0], state, backend);
            render_sandbox_panel(&mut cols[1], state, backend);
        });
    } else {
        render_engines_panel(ui, state, backend);
    }
}

fn render_engines_panel(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
            render_accounts_switcher(ui, state, backend);
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new("Danh sách Engines & Model Routing").strong().color(p.accent));
            ui.separator();
            for eng in &state.engines {
                inset_frame(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        status_dot(ui, if eng.available { p.success } else { p.warning });
                        soft_badge(
                            ui,
                            if eng.available { "READY" } else { "MISSING" },
                            if eng.available { p.success } else { p.warning },
                            if eng.available { p.success_soft } else { p.warning_soft },
                        );
                        ui.label(RichText::new(&eng.name).strong().color(p.foreground));
                        if eng.is_default {
                            soft_badge(ui, "DEFAULT", p.info, p.info_soft);
                        }
                        if ui.small_button("Probe").clicked() {
                            state.probe_engine = eng.name.clone();
                        }
                        if ui.small_button("Dùng ở Mission").clicked() {
                            state.mission_engine = eng.name.clone();
                            state.status_banner = Some((true, format!("Đã đặt engine mặc định trên Mission: {}", eng.name)));
                        }
                    });
                    ui.label(RichText::new(format!("{}  ·  {}", eng.binary_hint, eng.detail)).size(11.5).color(p.muted));
                });
                ui.add_space(4.0);
            }

            ui.separator();
            ui.label(RichText::new("Thử nghiệm Probe Engine / Router").strong().color(p.foreground));
            ui.horizontal_wrapped(|ui| {
                ui.label("Engine:");
                ui.add(egui::TextEdit::singleline(&mut state.probe_engine).desired_width(110.0));
                ui.label("Route hint:");
                ui.add(egui::TextEdit::singleline(&mut state.probe_route_hint).desired_width(120.0));
            });
            ui.add(egui::TextEdit::multiline(&mut state.probe_prompt).desired_rows(2).desired_width(f32::INFINITY));
            ui.add_space(4.0);
            if primary_button(ui, &p, "Chạy Probe ▶", !state.probe_engine.trim().is_empty()).clicked() {
                backend.send(BackendCommand::ProbeEngine {
                    engine: state.probe_engine.clone(),
                    prompt: state.probe_prompt.clone(),
                    route_hint: state.probe_route_hint.clone(),
                });
            }
            if !state.probe_output.is_empty() {
                ui.add_space(6.0);
                code_frame(&p).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("probe_out_scroll").max_height(130.0).show(ui, |ui| {
                        ui.label(RichText::new(&state.probe_output).monospace().size(11.5).color(p.foreground));
                    });
                });
            }
        });
}

fn render_accounts_switcher(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Chuyển đổi tài khoản Subscription (Codex & Claude Code)")
                .strong()
                .color(p.accent),
        );
        if secondary_button(ui, &p, "Kiểm tra đăng nhập").clicked() {
            backend.send(BackendCommand::RefreshAccounts { probe: true });
        }
    });
    ui.label(
        RichText::new(
            "Mỗi tài khoản dùng thư mục cấu hình tách biệt (CODEX_HOME / CLAUDE_CONFIG_DIR). Antigravity dùng OS keyring nên đổi qua `agy logout && agy login`.",
        )
        .size(11.5)
        .color(p.muted),
    );
    ui.add_space(4.0);

    let views = state.accounts.clone();
    for view in &views {
        inset_frame(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let selected_label = view
                .active
                .as_deref()
                .unwrap_or("Mặc định hệ thống")
                .to_string();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{}:", view.provider)).strong().color(p.foreground));
                egui::ComboBox::from_id_salt(format!("acc_combo_{}", view.provider))
                    .selected_text(&selected_label)
                    .show_ui(ui, |ui| {
                        let is_default = view.active.is_none();
                        if ui.selectable_label(is_default, "Mặc định hệ thống").clicked() && !is_default {
                            backend.send(BackendCommand::SwitchAccount {
                                provider: view.provider.clone(),
                                name: None,
                            });
                        }
                        for acc in &view.accounts {
                            let label = match &acc.label {
                                Some(l) if !l.is_empty() => format!("{} ({l})", acc.name),
                                _ => acc.name.clone(),
                            };
                            if ui.selectable_label(acc.is_active, label).clicked() && !acc.is_active {
                                backend.send(BackendCommand::SwitchAccount {
                                    provider: view.provider.clone(),
                                    name: Some(acc.name.clone()),
                                });
                            }
                        }
                    });
                if let Some(def_dir) = &view.default_dir {
                    ui.label(RichText::new(format!("default: {def_dir}")).size(11.0).color(p.muted));
                }
            });

            if view.accounts.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "Chưa có profile riêng. Thêm ở form bên dưới hoặc `agent-ctl accounts add {} <tên> --activate`.",
                        view.provider
                    ))
                    .size(11.5)
                    .color(p.muted),
                );
            } else {
                for acc in &view.accounts {
                    ui.horizontal_wrapped(|ui| {
                        let ready = acc.logged_in.unwrap_or(acc.has_local_credentials);
                        soft_badge(
                            ui,
                            if ready { "READY" } else { "CHƯA ĐĂNG NHẬP" },
                            if ready { p.success } else { p.warning },
                            if ready { p.success_soft } else { p.warning_soft },
                        );
                        ui.label(RichText::new(&acc.name).strong().color(p.foreground));
                        if let Some(lbl) = &acc.label {
                            ui.label(RichText::new(format!("({lbl})")).size(11.5).color(p.muted));
                        }
                        if acc.is_active {
                            soft_badge(ui, "ACTIVE", p.info, p.info_soft);
                        } else if ui.small_button("Dùng").clicked() {
                            backend.send(BackendCommand::SwitchAccount {
                                provider: view.provider.clone(),
                                name: Some(acc.name.clone()),
                            });
                        }
                        if ui.small_button("Xóa").clicked() {
                            backend.send(BackendCommand::RemoveAccount {
                                provider: view.provider.clone(),
                                name: acc.name.clone(),
                            });
                        }
                        let mut meta = acc.config_dir.clone();
                        if let Some(email) = &acc.email {
                            meta.push_str(&format!(" · {email}"));
                        }
                        if let Some(status) = &acc.cli_status {
                            if !status.is_empty() {
                                meta.push_str(&format!(" · {status}"));
                            }
                        }
                        ui.label(RichText::new(meta).size(11.0).color(p.muted));
                    });
                }
            }
        });
        ui.add_space(4.0);
    }

    let providers = ["codex", "claude"];
    let selected_provider = providers[state.new_account_provider_idx.min(providers.len() - 1)];
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("new_account_provider")
            .selected_text(selected_provider)
            .show_ui(ui, |ui| {
                for (i, label) in providers.iter().enumerate() {
                    ui.selectable_value(&mut state.new_account_provider_idx, i, *label);
                }
            });
        ui.label("Tên:");
        ui.add(egui::TextEdit::singleline(&mut state.new_account_name).desired_width(100.0).hint_text("work"));
        ui.label("Nhãn:");
        ui.add(egui::TextEdit::singleline(&mut state.new_account_label).desired_width(110.0).hint_text("tùy chọn"));
        ui.label("Thư mục:");
        ui.add(egui::TextEdit::singleline(&mut state.new_account_dir).desired_width(140.0).hint_text("mặc định"));
        let can_add = !state.new_account_name.trim().is_empty();
        if primary_button(ui, &p, "Thêm tài khoản", can_add).clicked() {
            backend.send(BackendCommand::AddAccount {
                provider: selected_provider.to_string(),
                name: state.new_account_name.trim().to_string(),
                config_dir: (!state.new_account_dir.trim().is_empty())
                    .then(|| state.new_account_dir.trim().to_string()),
                label: (!state.new_account_label.trim().is_empty())
                    .then(|| state.new_account_label.trim().to_string()),
                activate: true,
            });
            state.new_account_name.clear();
            state.new_account_label.clear();
            state.new_account_dir.clear();
        }
    });
    if !state.new_account_name.trim().is_empty() {
        ui.label(
            RichText::new(format!(
                "Đăng nhập trong terminal: agent-ctl accounts login {selected_provider} {}",
                state.new_account_name.trim()
            ))
            .size(11.0)
            .color(p.muted),
        );
    }
}

fn render_sandbox_panel(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
            ui.label(RichText::new("Sandbox Self-Check & Kiểm thử cách ly").strong().color(p.accent));
            ui.label(RichText::new("Kiểm định plan Bubblewrap / Docker trước khi chạy công cụ.").size(12.0).color(p.muted));
            let labels = [
                "Sạch (Không đột biến)",
                "BindRoot (--ro-bind / /)",
                "SharePid (Mất --unshare-pid)",
                "ExposeNeverEnv (TUZYGENT_MASTER_KEY)",
                "SharedTmp (Chia sẻ /tmp host)",
            ];
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("sandbox_mutation_combo")
                    .selected_text(labels[state.sandbox_mutation_idx.min(labels.len() - 1)])
                    .show_ui(ui, |ui| {
                        for (i, lbl) in labels.iter().enumerate() {
                            ui.selectable_value(&mut state.sandbox_mutation_idx, i, *lbl);
                        }
                    });
                if primary_button(ui, &p, "Chạy verify_sandbox_plan", true).clicked() {
                    let mutation = match state.sandbox_mutation_idx {
                        1 => Some(SandboxMutation::BindRoot),
                        2 => Some(SandboxMutation::SharePid),
                        3 => Some(SandboxMutation::ExposeNeverEnv),
                        4 => Some(SandboxMutation::SharedTmp),
                        _ => None,
                    };
                    backend.send(BackendCommand::RunSandboxCheck { mutation });
                }
            });
            ui.separator();
            if let Some(rep) = &state.sandbox_report {
                ui.horizontal_wrapped(|ui| {
                    soft_badge(ui, &rep.driver, p.info, p.info_soft);
                    soft_badge(
                        ui,
                        if rep.passed { "PASSED" } else { "FAILED" },
                        if rep.passed { p.success } else { p.danger },
                        if rep.passed { p.success_soft } else { p.danger_soft },
                    );
                });
                ui.add_space(6.0);
                if !rep.checks.is_empty() {
                    egui::Frame::NONE
                        .fill(p.success_soft)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("Checks đạt chuẩn:").strong().color(p.success));
                            for c in &rep.checks {
                                ui.label(RichText::new(format!("✓ {c}")).size(12.0).color(p.success));
                            }
                        });
                }
                if !rep.failures.is_empty() {
                    ui.add_space(6.0);
                    egui::Frame::NONE
                        .fill(p.danger_soft)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("Vi phạm phát hiện:").strong().color(p.danger));
                            for f in &rep.failures {
                                ui.label(RichText::new(format!("✗ {f}")).size(12.0).color(p.danger));
                            }
                        });
                }
            } else {
                inset_frame(&p).show(ui, |ui| {
                    ui.label(RichText::new("Nhấn nút để kiểm tra cấu hình Bubblewrap / Docker / Host sandbox.").color(p.muted));
                });
            }
        });
}