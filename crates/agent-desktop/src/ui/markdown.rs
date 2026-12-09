use crate::theme::OmarchyPalette;
use eframe::egui::{
    self, text::LayoutJob, Color32, CornerRadius, FontId, Margin, Rect, RichText, Stroke,
    TextFormat, Vec2,
};

/// Parsed structural Markdown block for light-mode mission output cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading { level: u8, text: String },
    Code { lang: String, code: String },
    Quote(String),
    ListItem { bullet: String, text: String },
    Paragraph(String),
}

pub fn parse_markdown_blocks(input: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut para_buf: Vec<&str> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();

    let flush_para = |buf: &mut Vec<&str>, out: &mut Vec<MdBlock>| {
        if !buf.is_empty() {
            out.push(MdBlock::Paragraph(buf.join("\n")));
            buf.clear();
        }
    };

    for raw_line in input.lines() {
        let trimmed = raw_line.trim_start();
        if in_code {
            if trimmed.starts_with("```") {
                blocks.push(MdBlock::Code {
                    lang: code_lang.clone(),
                    code: code_lines.join("\n"),
                });
                code_lang.clear();
                code_lines.clear();
                in_code = false;
            } else {
                code_lines.push(raw_line);
            }
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("```") {
            flush_para(&mut para_buf, &mut blocks);
            in_code = true;
            code_lang = rest.trim().to_string();
            continue;
        }

        if trimmed.is_empty() {
            flush_para(&mut para_buf, &mut blocks);
            continue;
        }

        if let Some((level, heading)) = parse_heading(trimmed) {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Heading {
                level,
                text: heading.to_string(),
            });
        } else if let Some(q) = trimmed.strip_prefix("> ") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Quote(q.to_string()));
        } else if let Some((bullet, item)) = parse_list_item(trimmed) {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::ListItem {
                bullet,
                text: item.to_string(),
            });
        } else {
            para_buf.push(raw_line);
        }
    }

    if in_code {
        blocks.push(MdBlock::Code {
            lang: code_lang,
            code: code_lines.join("\n"),
        });
    } else {
        flush_para(&mut para_buf, &mut blocks);
    }
    blocks
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=4).contains(&hashes) && line.as_bytes().get(hashes) == Some(&b' ') {
        Some((hashes as u8, line[hashes + 1..].trim()))
    } else {
        None
    }
}

fn parse_list_item(line: &str) -> Option<(String, &str)> {
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some(("•".to_string(), rest));
    }
    let digits = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits <= 3 && line[digits..].starts_with(". ") {
        return Some((format!("{}.", &line[..digits]), &line[digits + 2..]));
    }
    None
}

pub fn render_markdown(
    ui: &mut egui::Ui,
    p: &OmarchyPalette,
    input: &str,
    scope_id: &str,
    copied_key: &mut Option<String>,
) {
    let blocks = parse_markdown_blocks(input);
    for (idx, block) in blocks.into_iter().enumerate() {
        match block {
            MdBlock::Heading { level, text } => {
                let sz = match level {
                    1 => 16.0,
                    2 => 14.5,
                    _ => 13.5,
                };
                ui.add_space(2.0);
                ui.label(RichText::new(text).size(sz).strong().color(p.foreground));
            }
            MdBlock::Code { lang, code } => {
                render_code_block(ui, p, &lang, &code, scope_id, idx, copied_key);
            }
            MdBlock::Quote(text) => {
                let resp = egui::Frame::NONE
                    .fill(p.surface_elevated)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(build_inline_job(&text, p, p.text_secondary, 12.5));
                    });
                let r = resp.response.rect;
                ui.painter().rect_filled(
                    Rect::from_min_size(r.min, Vec2::new(3.0, r.height())),
                    CornerRadius::same(2),
                    p.info,
                );
            }
            MdBlock::ListItem { bullet, text } => {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(bullet).strong().color(p.accent));
                    ui.label(build_inline_job(&text, p, p.text_secondary, 13.0));
                });
            }
            MdBlock::Paragraph(text) => {
                ui.label(build_inline_job(&text, p, p.text_secondary, 13.0));
            }
        }
        ui.add_space(3.0);
    }
}

fn render_code_block(
    ui: &mut egui::Ui,
    p: &OmarchyPalette,
    lang: &str,
    code: &str,
    scope_id: &str,
    idx: usize,
    copied_key: &mut Option<String>,
) {
    let key = format!("{scope_id}:code:{idx}");
    let is_copied = copied_key.as_deref() == Some(key.as_str());
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Frame::NONE
                .fill(p.surface_elevated)
                .corner_radius(CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 })
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let lang_lbl = if lang.is_empty() { "code" } else { lang };
                        ui.label(RichText::new(lang_lbl).monospace().size(11.0).strong().color(p.muted));
                        if ui.small_button(if is_copied { "Đã chép ✓" } else { "Sao chép" }).clicked() {
                            ui.ctx().copy_text(code.to_string());
                            *copied_key = Some(key);
                        }
                    });
                });
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt(("md_code_scroll", scope_id, idx))
                        .show(ui, |ui| {
                            ui.label(RichText::new(code).monospace().size(12.0).color(p.foreground));
                        });
                });
        });
}

fn build_inline_job(text: &str, p: &OmarchyPalette, base_color: Color32, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal_fmt = TextFormat::simple(FontId::proportional(size), base_color);
    let bold_fmt = TextFormat {
        font_id: FontId::proportional(size),
        color: p.foreground,
        ..Default::default()
    };
    let code_fmt = TextFormat {
        font_id: FontId::monospace((size - 0.5).max(11.0)),
        color: p.accent,
        background: p.accent_soft,
        ..Default::default()
    };

    let mut rest = text;
    while !rest.is_empty() {
        let next_bold = rest.find("**");
        let next_code = rest.find('`');
        match (next_bold, next_code) {
            (Some(b), c) if c.is_none_or(|ci| b < ci) => {
                if b > 0 {
                    job.append(&rest[..b], 0.0, normal_fmt.clone());
                }
                let after = &rest[b + 2..];
                if let Some(end) = after.find("**") {
                    job.append(&after[..end], 0.0, bold_fmt.clone());
                    rest = &after[end + 2..];
                } else {
                    job.append("**", 0.0, normal_fmt.clone());
                    rest = after;
                }
            }
            (_, Some(c)) => {
                if c > 0 {
                    job.append(&rest[..c], 0.0, normal_fmt.clone());
                }
                let after = &rest[c + 1..];
                if let Some(end) = after.find('`') {
                    job.append(&after[..end], 0.0, code_fmt.clone());
                    rest = &after[end + 1..];
                } else {
                    job.append("`", 0.0, normal_fmt.clone());
                    rest = after;
                }
            }
            _ => {
                job.append(rest, 0.0, normal_fmt.clone());
                break;
            }
        }
    }
    job
}