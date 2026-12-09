use crate::theme::OmarchyPalette;
use agent_runtime::{WorkflowDefinition, WorkflowPortType};
use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use std::collections::{BTreeMap, HashMap};

/// Computed 2D canvas coordinates for a single workflow DAG node.
#[derive(Debug, Clone, PartialEq)]
pub struct DagNodePos {
    pub id: String,
    pub layer: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub node_type: String,
    pub label: String,
    pub tags: Vec<&'static str>,
}

/// Deterministic layered DAG layout computation (suitable for unit tests and canvas rendering).
pub fn compute_dag_layout(def: &WorkflowDefinition) -> Vec<DagNodePos> {
    if def.nodes.is_empty() {
        return Vec::new();
    }
    let mut layer_of: HashMap<&str, usize> = def.nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
    let max_passes = def.nodes.len();
    for _ in 0..max_passes {
        let mut changed = false;
        for edge in &def.edges {
            if let (Some(&src_l), Some(&dst_l)) =
                (layer_of.get(edge.source.as_str()), layer_of.get(edge.target.as_str()))
            {
                if dst_l <= src_l && src_l < max_passes {
                    layer_of.insert(edge.target.as_str(), src_l + 1);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    let mut buckets: BTreeMap<usize, Vec<&agent_runtime::WorkflowNode>> = BTreeMap::new();
    for node in &def.nodes {
        let l = *layer_of.get(node.id.as_str()).unwrap_or(&0);
        buckets.entry(l).or_default().push(node);
    }

    let mut positions = Vec::with_capacity(def.nodes.len());
    for (layer, mut nodes_in_layer) in buckets {
        nodes_in_layer.sort_by(|a, b| a.id.cmp(&b.id));
        for (row, node) in nodes_in_layer.into_iter().enumerate() {
            let mut tags = Vec::new();
            if node.node_type == "groundingGateNode" {
                tags.push("GROUND");
            }
            if node.node_type == "refinementNode" {
                tags.push("REFINE");
            }
            if matches!(node.data.output_contract, Some(WorkflowPortType::JsonObject { .. })) {
                tags.push("JSON");
            }
            positions.push(DagNodePos {
                id: node.id.clone(),
                layer,
                x: 32.0 + (layer as f32) * 238.0,
                y: 28.0 + (row as f32) * 98.0,
                w: 192.0,
                h: 68.0,
                node_type: node.node_type.clone(),
                label: node.data.label.clone().unwrap_or_else(|| node.id.clone()),
                tags,
            });
        }
    }
    positions
}

pub fn node_accent(p: &OmarchyPalette, node_type: &str) -> Color32 {
    match node_type {
        "triggerNode" => p.info,
        "groundingGateNode" => p.success,
        "refinementNode" => p.accent,
        "toolNode" => p.warning,
        _ => p.text_secondary,
    }
}

pub fn draw_dag_canvas(ui: &mut egui::Ui, p: &OmarchyPalette, def: &WorkflowDefinition) {
    let nodes = compute_dag_layout(def);
    if nodes.is_empty() {
        ui.label(RichText::new("Chưa có DAG nào được nạp.").color(p.muted));
        return;
    }
    let max_x = nodes.iter().map(|n| n.x + n.w).fold(440.0_f32, f32::max) + 40.0;
    let max_y = nodes.iter().map(|n| n.y + n.h).fold(240.0_f32, f32::max) + 40.0;
    let pos_map: HashMap<&str, &DagNodePos> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let wire_muted = Color32::from_rgb(0x94, 0xA3, 0xB8);

    egui::ScrollArea::both()
        .id_salt("dag_canvas_scroll")
        .min_scrolled_height(260.0)
        .max_height(330.0)
        .show(ui, |ui| {
            let (resp, painter) = ui.allocate_painter(Vec2::new(max_x, max_y), Sense::hover());
            let origin = resp.rect.min.to_vec2();
            painter.rect(
                resp.rect,
                CornerRadius::same(8),
                p.surface_elevated,
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );

            // Subtle dot-grid background for visual depth on light canvas.
            let mut gx = 16.0_f32;
            while gx < resp.rect.width() - 8.0 {
                let mut gy = 16.0_f32;
                while gy < resp.rect.height() - 8.0 {
                    painter.circle_filled(resp.rect.min + Vec2::new(gx, gy), 1.0, p.border_strong);
                    gy += 20.0;
                }
                gx += 20.0;
            }

            for edge in &def.edges {
                if let (Some(src), Some(dst)) =
                    (pos_map.get(edge.source.as_str()), pos_map.get(edge.target.as_str()))
                {
                    let from = Pos2::new(src.x + src.w, src.y + src.h * 0.5) + origin;
                    let to = Pos2::new(dst.x - 1.0, dst.y + dst.h * 0.5) + origin;
                    let mid_x = (from.x + to.x) * 0.5;
                    painter.line_segment([from, Pos2::new(mid_x, from.y)], Stroke::new(1.8_f32, wire_muted));
                    painter.line_segment([Pos2::new(mid_x, from.y), Pos2::new(mid_x, to.y)], Stroke::new(1.8_f32, wire_muted));
                    painter.line_segment([Pos2::new(mid_x, to.y), to], Stroke::new(1.8_f32, p.accent));
                    painter.add(Shape::convex_polygon(
                        vec![
                            to,
                            Pos2::new(to.x - 7.0, to.y - 4.0),
                            Pos2::new(to.x - 7.0, to.y + 4.0),
                        ],
                        p.accent,
                        Stroke::NONE,
                    ));
                }
            }

            for n in &nodes {
                let rect = Rect::from_min_size(Pos2::new(n.x, n.y) + origin, Vec2::new(n.w, n.h));
                let accent = node_accent(p, &n.node_type);
                painter.rect_filled(
                    rect.translate(Vec2::new(0.0, 2.0)),
                    CornerRadius::same(10),
                    Color32::from_black_alpha(12),
                );
                painter.rect(
                    rect,
                    CornerRadius::same(10),
                    p.surface,
                    Stroke::new(1.0_f32, p.border),
                    StrokeKind::Inside,
                );
                let accent_bar = Rect::from_min_size(rect.min, Vec2::new(4.0, rect.height()));
                painter.rect_filled(
                    accent_bar,
                    CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 },
                    accent,
                );
                let title = if n.label.chars().count() > 21 {
                    format!("{}…", n.label.chars().take(20).collect::<String>())
                } else {
                    n.label.clone()
                };
                painter.text(
                    rect.min + Vec2::new(14.0, 12.0),
                    egui::Align2::LEFT_TOP,
                    title,
                    egui::FontId::proportional(13.0),
                    p.foreground,
                );
                let sub = if n.tags.is_empty() {
                    n.node_type.clone()
                } else {
                    format!("{} · {}", n.node_type, n.tags.join(" · "))
                };
                painter.text(
                    rect.min + Vec2::new(14.0, 38.0),
                    egui::Align2::LEFT_TOP,
                    sub,
                    egui::FontId::monospace(10.5),
                    accent,
                );
            }
        });
}