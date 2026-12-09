use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, TextStyle, Visuals,
};

/// Semantic color palette for `tuzygent-desktop`, with AI Studio Light preset and TOML parsing.
#[derive(Debug, Clone, PartialEq)]
pub struct OmarchyPalette {
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub background: Color32,
    pub sidebar_bg: Color32,
    pub surface: Color32,
    pub surface_elevated: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub foreground: Color32,
    pub text_secondary: Color32,
    pub muted: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub info: Color32,
    pub info_soft: Color32,
    pub corner_radius: f32,
    pub source_label: String,
}

impl Default for OmarchyPalette {
    fn default() -> Self {
        Self {
            accent: Color32::from_rgb(0xFF, 0xD6, 0x0A),
            accent_hover: Color32::from_rgb(0xE6, 0xC0, 0x00),
            accent_soft: Color32::from_rgb(0x2B, 0x29, 0x1A),
            on_accent: Color32::from_rgb(0x0D, 0x11, 0x17),
            background: Color32::from_rgb(0x0D, 0x11, 0x17),
            sidebar_bg: Color32::from_rgb(0x12, 0x17, 0x1E),
            surface: Color32::from_rgb(0x16, 0x1B, 0x22),
            surface_elevated: Color32::from_rgb(0x1F, 0x26, 0x30),
            input_bg: Color32::from_rgb(0x0D, 0x11, 0x17),
            border: Color32::from_rgb(0x30, 0x36, 0x3D),
            border_strong: Color32::from_rgb(0x48, 0x4F, 0x58),
            foreground: Color32::from_rgb(0xE6, 0xED, 0xF3),
            text_secondary: Color32::from_rgb(0xC9, 0xD1, 0xD9),
            muted: Color32::from_rgb(0x8B, 0x94, 0x9E),
            success: Color32::from_rgb(0x3F, 0xB9, 0x50),
            success_soft: Color32::from_rgb(0x1A, 0x2E, 0x20),
            warning: Color32::from_rgb(0xD2, 0x99, 0x22),
            warning_soft: Color32::from_rgb(0x30, 0x27, 0x16),
            danger: Color32::from_rgb(0xF8, 0x51, 0x49),
            danger_soft: Color32::from_rgb(0x36, 0x1C, 0x1E),
            info: Color32::from_rgb(0x58, 0xA6, 0xFF),
            info_soft: Color32::from_rgb(0x1A, 0x29, 0x3D),
            corner_radius: 8.0,
            source_label: "Dark Fallback".to_string(),
        }
    }
}

impl OmarchyPalette {
    /// Fixed WCAG AA+ calibrated AI Studio Light theme (Slate canvas, crisp white cards, Indigo accent).
    pub fn ai_studio_light() -> Self {
        Self {
            accent: Color32::from_rgb(0x4F, 0x46, 0xE5),
            accent_hover: Color32::from_rgb(0x43, 0x38, 0xCA),
            accent_soft: Color32::from_rgb(0xEE, 0xF2, 0xFF),
            on_accent: Color32::WHITE,
            background: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            sidebar_bg: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            surface: Color32::WHITE,
            surface_elevated: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            input_bg: Color32::WHITE,
            border: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            border_strong: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            foreground: Color32::from_rgb(0x0F, 0x17, 0x2A),
            text_secondary: Color32::from_rgb(0x33, 0x41, 0x55),
            muted: Color32::from_rgb(0x64, 0x74, 0x8B),
            success: Color32::from_rgb(0x15, 0x80, 0x3D),
            success_soft: Color32::from_rgb(0xDC, 0xFC, 0xE7),
            warning: Color32::from_rgb(0xB4, 0x53, 0x09),
            warning_soft: Color32::from_rgb(0xFE, 0xF3, 0xC7),
            danger: Color32::from_rgb(0xB9, 0x1C, 0x1C),
            danger_soft: Color32::from_rgb(0xFE, 0xE2, 0xE2),
            info: Color32::from_rgb(0x03, 0x69, 0xA1),
            info_soft: Color32::from_rgb(0xE0, 0xF2, 0xFE),
            corner_radius: 10.0,
            source_label: "AI Studio Light".to_string(),
        }
    }
}

/// Compute WCAG 2.1 contrast ratio between two opaque sRGB colors (`1.0..=21.0`).
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn relative_luminance(c: Color32) -> f32 {
    let channel = |v: u8| -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// Parse `#RRGGBB`, `RRGGBB`, `0xRRGGBB`, or `#RRGGBBAA` into an egui `Color32`.
pub fn parse_hex_color(raw: &str) -> Option<Color32> {
    let hex = raw
        .trim()
        .trim_start_matches('#')
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(Color32::from_rgba_unmultiplied(r, g, b, a))
        }
        _ => None,
    }
}

fn find_toml_color(table: &toml::value::Table, keys: &[&str]) -> Option<Color32> {
    for &key in keys {
        if let Some(toml::Value::String(val)) = table.get(key) {
            if let Some(c) = parse_hex_color(val) {
                return Some(c);
            }
        }
    }
    None
}

fn blend_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let inv = 1.0 - t;
    Color32::from_rgb(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
    )
}

/// Parse Omarchy `colors.toml` text into `OmarchyPalette`, falling back per key to defaults.
pub fn parse_colors_toml(content: &str) -> OmarchyPalette {
    let mut palette = OmarchyPalette::default();
    let Ok(parsed) = content.parse::<toml::Value>() else {
        return palette;
    };
    let Some(root) = parsed.as_table() else {
        return palette;
    };
    let colors_tbl = root.get("colors").and_then(|v| v.as_table()).unwrap_or(root);
    let normal_tbl = colors_tbl
        .get("normal")
        .and_then(|v| v.as_table())
        .or_else(|| root.get("normal").and_then(|v| v.as_table()));

    if let Some(c) = find_toml_color(root, &["accent", "active", "cursor"])
        .or_else(|| find_toml_color(colors_tbl, &["accent", "active"]))
    {
        palette.accent = c;
    }
    if let Some(c) = find_toml_color(root, &["background", "bg"])
        .or_else(|| find_toml_color(colors_tbl, &["background", "bg"]))
    {
        palette.background = c;
        palette.surface = blend_color(c, Color32::WHITE, 0.06);
        palette.surface_elevated = blend_color(c, Color32::WHITE, 0.11);
        palette.border = blend_color(c, Color32::WHITE, 0.18);
    }
    if let Some(c) = find_toml_color(root, &["surface", "panel"])
        .or_else(|| find_toml_color(colors_tbl, &["surface", "panel"]))
    {
        palette.surface = c;
        palette.surface_elevated = blend_color(c, Color32::WHITE, 0.07);
    }
    if let Some(c) = find_toml_color(root, &["foreground", "fg"])
        .or_else(|| find_toml_color(colors_tbl, &["foreground", "fg"]))
    {
        palette.foreground = c;
        palette.muted = blend_color(c, palette.background, 0.42);
    }
    if let Some(c) = find_toml_color(root, &["border", "selection_background"])
        .or_else(|| find_toml_color(colors_tbl, &["border"]))
    {
        palette.border = c;
    }
    let lookup_ansi = |names: &[&str]| -> Option<Color32> {
        find_toml_color(root, names)
            .or_else(|| find_toml_color(colors_tbl, names))
            .or_else(|| normal_tbl.and_then(|t| find_toml_color(t, names)))
    };
    if let Some(c) = lookup_ansi(&["color2", "green", "success"]) { palette.success = c; }
    if let Some(c) = lookup_ansi(&["color3", "yellow", "warning"]) { palette.warning = c; }
    if let Some(c) = lookup_ansi(&["color1", "red", "danger"]) { palette.danger = c; }
    if let Some(c) = lookup_ansi(&["color4", "blue", "info"]) { palette.info = c; }
    palette
}

/// Apply `OmarchyPalette` onto the `egui::Context` style using a clean Light theme baseline.
pub fn apply_palette(ctx: &egui::Context, p: &OmarchyPalette) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = Visuals::light();
    let radius = CornerRadius::same(p.corner_radius.round().clamp(0.0, 20.0) as u8);
    let btn_radius = CornerRadius::same(8);

    visuals.window_fill = p.surface;
    visuals.panel_fill = p.background;
    visuals.faint_bg_color = p.surface_elevated;
    visuals.extreme_bg_color = p.input_bg;
    visuals.code_bg_color = p.surface_elevated;
    visuals.window_corner_radius = radius;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.window_shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(18) };
    visuals.popup_shadow = Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(16) };
    visuals.override_text_color = Some(p.foreground);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 38);
    visuals.selection.stroke = Stroke::new(1.5_f32, p.accent);

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.foreground);
    visuals.widgets.noninteractive.corner_radius = btn_radius;

    visuals.widgets.inactive.bg_fill = p.surface;
    visuals.widgets.inactive.weak_bg_fill = p.surface;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.foreground);
    visuals.widgets.inactive.corner_radius = btn_radius;

    let active_tint = Color32::from_rgb(0xE0, 0xE7, 0xFF);
    visuals.widgets.hovered.bg_fill = p.accent_soft;
    visuals.widgets.hovered.weak_bg_fill = p.accent_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.1_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.corner_radius = btn_radius;

    visuals.widgets.active.bg_fill = active_tint;
    visuals.widgets.active.weak_bg_fill = active_tint;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.2_f32, p.accent);
    visuals.widgets.active.corner_radius = btn_radius;

    visuals.widgets.open.bg_fill = p.accent_soft;
    visuals.widgets.open.weak_bg_fill = p.accent_soft;
    visuals.widgets.open.bg_stroke = Stroke::new(1.2_f32, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.corner_radius = btn_radius;

    style.visuals = visuals;
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(18.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.interact_size = egui::vec2(36.0, 28.0);
    ctx.set_style(style);
}

/// Register system TTF fonts supporting crisp Vietnamese Unicode and monospace rendering.
pub fn install_unicode_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = FontDefinitions::default();
    let prop_candidates = [
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ];
    let mono_candidates = [
        "/usr/share/fonts/Adwaita/AdwaitaMono-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    ];

    let mut installed = false;
    if let Some((path, bytes)) = prop_candidates.iter().find_map(|p| std::fs::read(p).ok().map(|b| (*p, b))) {
        fonts.font_data.insert(format!("ui_sans:{path}"), FontData::from_owned(bytes).into());
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, format!("ui_sans:{path}"));
        installed = true;
    }
    if let Some((path, bytes)) = mono_candidates.iter().find_map(|p| std::fs::read(p).ok().map(|b| (*p, b))) {
        fonts.font_data.insert(format!("ui_mono:{path}"), FontData::from_owned(bytes).into());
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, format!("ui_mono:{path}"));
        installed = true;
    }
    if installed {
        ctx.set_fonts(fonts);
    }
    installed
}