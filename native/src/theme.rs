//! 统一视觉主题：深色玻璃质感配色、圆角与间距，以及常用控件样式。

use eframe::egui;
use egui::{
    Color32, Context, CornerRadius, FontId, Frame, Mesh, Pos2, Rect, Stroke, TextStyle, Ui, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(13, 16, 22);
pub const BG_SOFT: Color32 = Color32::from_rgb(17, 21, 29);
pub const PANEL: Color32 = Color32::from_rgb(20, 25, 34);
pub const SURFACE: Color32 = Color32::from_rgb(27, 34, 46);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(35, 44, 59);
pub const BORDER: Color32 = Color32::from_rgb(45, 56, 73);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(33, 41, 54);
pub const TEXT: Color32 = Color32::from_rgb(231, 235, 243);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(141, 151, 168);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(104, 114, 132);
pub const ACCENT: Color32 = Color32::from_rgb(110, 168, 254);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(59, 130, 246);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(30, 49, 76);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(22, 46, 40);
pub const WARN: Color32 = Color32::from_rgb(251, 191, 36);
pub const WARN_SOFT: Color32 = Color32::from_rgb(52, 42, 24);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub const DANGER_STRONG: Color32 = Color32::from_rgb(153, 47, 47);

/// 应用全局样式。可重复调用，保持幂等。
pub fn apply(ctx: &Context) {
    // 固定深色主题，避免跟随系统浅色导致控件与画布不一致。
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = PANEL;
    visuals.window_fill = Color32::from_rgb(24, 30, 40);
    visuals.extreme_bg_color = BG;
    visuals.faint_bg_color = Color32::from_rgb(25, 31, 42);
    visuals.code_bg_color = Color32::from_rgb(19, 24, 32);
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARN;
    visuals.error_fg_color = DANGER;
    visuals.text_cursor.stroke = Stroke::new(1.5, ACCENT);

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(25, 31, 42);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = SURFACE_HOVER;
    visuals.widgets.open.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER);

    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.spacing.scroll.bar_width = 7.0;
        style.text_styles = [
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
    });
}

/// 首次使用时应用主题，之后保持豁免，避免覆盖运行时样式。
pub fn ensure_applied(ctx: &Context) {
    let id = egui::Id::new("glass-canvas-theme-applied");
    if ctx.data(|data| data.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    apply(ctx);
    ctx.data_mut(|data| data.insert_temp(id, true));
}

/// 应用背景：从深到浅的竖向渐变，替代纯色底。
pub fn paint_backdrop(ui: &Ui) {
    let rect = ui.max_rect();
    let mut mesh = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    let indices = [
        (rect.left_top(), BG),
        (rect.right_top(), BG),
        (rect.right_bottom(), BG_SOFT),
        (rect.left_bottom(), BG_SOFT),
    ];
    for (pos, color) in indices {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// 卡片柔和投影：几层半透明圆角矩形叠加，避免生硬的单层阴影。
pub fn paint_shadow(painter: &egui::Painter, rect: Rect, radius: f32) {
    for step in 1..=3 {
        let grow = step as f32 * 1.6;
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, 2.0)).expand(grow),
            CornerRadius::same((radius + grow) as u8),
            Color32::from_black_alpha(14),
        );
    }
}

/// 顶栏分段切换按钮。
pub fn tab_button(text: &str, selected: bool) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_string())
            .size(13.5)
            .color(if selected { TEXT } else { TEXT_MUTED }),
    )
    .fill(if selected {
        ACCENT_SOFT
    } else {
        Color32::TRANSPARENT
    })
    .stroke(if selected {
        Stroke::new(1.0, ACCENT.gamma_multiply(0.55))
    } else {
        Stroke::NONE
    })
    .corner_radius(15.0)
    .min_size(Vec2::new(86.0, 30.0))
}

/// 主操作按钮。
pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_string())
            .size(13.5)
            .color(Color32::WHITE),
    )
    .fill(ACCENT_STRONG)
    .stroke(Stroke::NONE)
    .corner_radius(8.0)
}

/// 次级操作按钮。
#[allow(dead_code)]
pub fn soft_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).size(13.0).color(TEXT))
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(8.0)
}

/// 侧栏列表项背景色。
pub fn row_fill(selected: bool, hovered: bool) -> Color32 {
    if selected {
        ACCENT_SOFT
    } else if hovered {
        Color32::from_rgb(26, 33, 44)
    } else {
        Color32::TRANSPARENT
    }
}

/// 画布区域底色。
pub const CANVAS: Color32 = Color32::from_rgb(15, 19, 26);

/// 分隔线 / 弱边框。
pub fn hairline() -> Stroke {
    Stroke::new(1.0, BORDER_SOFT)
}

/// 小号灰色说明文字。
pub fn hint(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into())
        .size(12.0)
        .color(TEXT_FAINT)
}

/// 卡片描边。
pub fn card_stroke(selected: bool) -> Stroke {
    if selected {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, BORDER)
    }
}

/// 在矩形上绘制细边框。
pub fn outline(painter: &egui::Painter, rect: Rect, radius: f32, color: Color32) {
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, color),
        egui::StrokeKind::Inside,
    );
}

/// 让顶部面板底部带一条细分隔线。
pub fn panel_underline(ui: &Ui) {
    let rect = ui.max_rect();
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        hairline(),
    );
}

/// 通用悬浮窗样式。
pub fn window_frame() -> Frame {
    Frame::new()
        .fill(egui::Color32::from_rgb(24, 30, 40))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(14.0)
        .inner_margin(egui::Margin::same(16))
}
