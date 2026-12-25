use crate::models::{AccessStatus, HighlightColor};
use egui::{Color32, CornerRadius, Margin, Stroke, Style, Visuals};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_subtle: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub answer_bg: Color32,
    pub answer_border: Color32,
    pub answer_text: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg_canvas: Color32::from_rgb(248, 249, 252),
            bg_sidebar: Color32::from_rgb(241, 244, 249),
            bg_card: Color32::from_rgb(255, 255, 255),
            bg_card_hover: Color32::from_rgb(245, 247, 255),
            bg_subtle: Color32::from_rgb(238, 242, 248),
            border: Color32::from_rgb(220, 226, 236),
            text_primary: Color32::from_rgb(22, 28, 45),
            text_secondary: Color32::from_rgb(66, 77, 102),
            text_muted: Color32::from_rgb(112, 124, 148),
            accent: Color32::from_rgb(67, 56, 202),
            accent_soft: Color32::from_rgb(233, 236, 255),
            answer_bg: Color32::from_rgb(255, 247, 214),
            answer_border: Color32::from_rgb(230, 162, 24),
            answer_text: Color32::from_rgb(74, 48, 4),
            success: Color32::from_rgb(15, 138, 95),
            warning: Color32::from_rgb(196, 120, 14),
            danger: Color32::from_rgb(194, 48, 66),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg_canvas: Color32::from_rgb(15, 19, 28),
            bg_sidebar: Color32::from_rgb(20, 25, 37),
            bg_card: Color32::from_rgb(26, 32, 46),
            bg_card_hover: Color32::from_rgb(33, 41, 60),
            bg_subtle: Color32::from_rgb(34, 41, 58),
            border: Color32::from_rgb(51, 61, 84),
            text_primary: Color32::from_rgb(237, 241, 249),
            text_secondary: Color32::from_rgb(186, 196, 218),
            text_muted: Color32::from_rgb(132, 145, 172),
            accent: Color32::from_rgb(129, 140, 248),
            accent_soft: Color32::from_rgb(43, 48, 86),
            answer_bg: Color32::from_rgb(68, 52, 16),
            answer_border: Color32::from_rgb(234, 179, 8),
            answer_text: Color32::from_rgb(254, 243, 199),
            success: Color32::from_rgb(52, 211, 153),
            warning: Color32::from_rgb(251, 191, 36),
            danger: Color32::from_rgb(248, 113, 113),
        }
    }

    pub fn highlight_colors(&self, color: HighlightColor) -> (Color32, Color32) {
        if self.dark {
            match color {
                HighlightColor::Answer => (Color32::from_rgb(82, 62, 18), Color32::from_rgb(254, 240, 138)),
                HighlightColor::Finding => (Color32::from_rgb(16, 72, 58), Color32::from_rgb(167, 243, 208)),
                HighlightColor::Method => (Color32::from_rgb(20, 62, 92), Color32::from_rgb(186, 230, 253)),
                HighlightColor::Caveat => (Color32::from_rgb(86, 28, 42), Color32::from_rgb(254, 205, 211)),
            }
        } else {
            match color {
                HighlightColor::Answer => (Color32::from_rgb(254, 240, 166), Color32::from_rgb(66, 42, 4)),
                HighlightColor::Finding => (Color32::from_rgb(209, 250, 229), Color32::from_rgb(6, 78, 59)),
                HighlightColor::Method => (Color32::from_rgb(224, 242, 254), Color32::from_rgb(12, 74, 110)),
                HighlightColor::Caveat => (Color32::from_rgb(255, 228, 230), Color32::from_rgb(136, 19, 55)),
            }
        }
    }

    pub fn access_badge_colors(&self, status: AccessStatus) -> (Color32, Color32) {
        if self.dark {
            match status {
                AccessStatus::OpenAccess | AccessStatus::GreenOaFound => {
                    (Color32::from_rgb(16, 72, 52), Color32::from_rgb(134, 239, 172))
                }
                AccessStatus::InstitutionalProxy => {
                    (Color32::from_rgb(35, 52, 96), Color32::from_rgb(191, 219, 254))
                }
                AccessStatus::Subscription => {
                    (Color32::from_rgb(78, 52, 18), Color32::from_rgb(253, 230, 138))
                }
                AccessStatus::LocalFile => {
                    (Color32::from_rgb(58, 42, 86), Color32::from_rgb(221, 214, 254))
                }
            }
        } else {
            match status {
                AccessStatus::OpenAccess | AccessStatus::GreenOaFound => {
                    (Color32::from_rgb(220, 252, 231), Color32::from_rgb(21, 128, 61))
                }
                AccessStatus::InstitutionalProxy => {
                    (Color32::from_rgb(219, 234, 254), Color32::from_rgb(29, 78, 216))
                }
                AccessStatus::Subscription => {
                    (Color32::from_rgb(254, 243, 199), Color32::from_rgb(146, 64, 14))
                }
                AccessStatus::LocalFile => {
                    (Color32::from_rgb(237, 233, 254), Color32::from_rgb(109, 40, 217))
                }
            }
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) -> Palette {
    let palette = if dark { Palette::dark() } else { Palette::light() };
    let mut style = Style::default();
    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };

    visuals.window_fill = palette.bg_canvas;
    visuals.panel_fill = palette.bg_canvas;
    visuals.faint_bg_color = palette.bg_subtle;
    visuals.extreme_bg_color = palette.bg_card;
    visuals.widgets.noninteractive.bg_fill = palette.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.bg_fill = palette.bg_subtle;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    visuals.widgets.hovered.bg_fill = palette.bg_card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, palette.accent);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    visuals.widgets.active.bg_fill = palette.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.4_f32, palette.accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);
    visuals.selection.bg_fill = palette.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = Margin::same(12);

    ctx.set_style(style);
    palette
}

pub fn parse_hex_color(hex: &str) -> Color32 {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return Color32::from_rgb(r, g, b);
        }
    }
    Color32::from_rgb(79, 70, 229)
}

pub fn render_pill(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.5).strong().color(fg));
        });
}
