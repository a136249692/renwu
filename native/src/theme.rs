//! 统一视觉主题：参考 Tauri 版的浅色玻璃质感（浅灰底、白色半透明卡片、
//! 苹果蓝强调色、大圆角与柔和阴影）。

use eframe::egui;
use egui::{
    Color32, Context, CornerRadius, FontId, Frame, Mesh, Pos2, Rect, Stroke, TextStyle, Ui, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(245, 245, 247);
pub const BG_SOFT: Color32 = Color32::from_rgb(251, 251, 253);
pub const PANEL: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 205);
pub const SURFACE: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 246);
pub const SURFACE_HOVER: Color32 = Color32::WHITE;
pub const BORDER: Color32 = Color32::from_black_alpha(26);
pub const BORDER_SOFT: Color32 = Color32::from_black_alpha(16);
pub const TEXT: Color32 = Color32::from_rgb(29, 29, 31);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(110, 110, 115);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(138, 138, 142);
pub const ACCENT: Color32 = Color32::from_rgb(0, 113, 227);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0, 113, 227);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(232, 241, 253);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 199, 89);
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(237, 249, 241);
pub const WARN: Color32 = Color32::from_rgb(240, 185, 58);
pub const WARN_SOFT: Color32 = Color32::from_rgb(255, 249, 220);
pub const DANGER: Color32 = Color32::from_rgb(227, 0, 0);
pub const DANGER_STRONG: Color32 = Color32::from_rgb(227, 0, 0);

/// 应用全局样式。可重复调用，保持幂等。
pub fn apply(ctx: &Context) {
    // 固定浅色主题，避免跟随系统深色导致与画布不一致。
    ctx.set_theme(egui::Theme::Light);
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = PANEL;
    visuals.window_fill = Color32::from_rgb(252, 252, 253);
    visuals.extreme_bg_color = Color32::WHITE;
    visuals.faint_bg_color = Color32::from_rgb(242, 242, 245);
    visuals.code_bg_color = Color32::from_rgb(246, 246, 248);
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(18);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = Color32::from_rgb(180, 120, 0);
    visuals.error_fg_color = DANGER;
    visuals.text_cursor.stroke = Stroke::new(1.5, ACCENT);

    let soft = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(28),
    };
    visuals.window_shadow = soft;
    visuals.popup_shadow = soft;

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = Color32::WHITE;
    visuals.widgets.inactive.weak_bg_fill = Color32::WHITE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = Color32::WHITE;
    visuals.widgets.hovered.weak_bg_fill = Color32::WHITE;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.expansion = 1.0;

    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = Color32::WHITE;
    visuals.widgets.open.weak_bg_fill = Color32::WHITE;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER);

    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(11.0, 4.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.spacing.scroll.bar_width = 7.0;
        style.text_styles = [
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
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

/// 应用背景：浅色渐变 + 低透明彩色光斑，模拟旧版的模糊装饰。
pub fn paint_backdrop(ui: &Ui) {
    let rect = ui.max_rect();
    let mut mesh = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    for (pos, color) in [
        (rect.left_top(), BG_SOFT),
        (rect.right_top(), BG_SOFT),
        (rect.right_bottom(), BG),
        (rect.left_bottom(), BG),
    ] {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    ui.painter().add(egui::Shape::mesh(mesh));

    // 用多层同心圆近似高斯柔光，避免生硬边缘。
    let blobs = [
        (
            Pos2::new(rect.left() + rect.width() * 0.12, rect.top() - 40.0),
            320.0,
            Color32::from_rgb(198, 209, 255),
        ),
        (
            Pos2::new(rect.right() - 60.0, rect.bottom() + 60.0),
            300.0,
            Color32::from_rgb(207, 230, 255),
        ),
        (
            Pos2::new(rect.right() - 260.0, rect.top() + 240.0),
            220.0,
            Color32::from_rgb(238, 232, 255),
        ),
    ];
    for (center, radius, color) in blobs {
        let steps = 26;
        for step in (1..=steps).rev() {
            let r = radius * step as f32 / steps as f32;
            ui.painter()
                .circle_filled(center, r, color.gamma_multiply(0.055));
        }
    }
}

/// 卡片柔和投影：多层半透明圆角矩形叠加。
pub fn paint_shadow(painter: &egui::Painter, rect: Rect, radius: f32) {
    for step in 1..=4 {
        let grow = step as f32 * 1.8;
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, 2.0)).expand(grow),
            CornerRadius::same((radius + grow) as u8),
            Color32::from_black_alpha(7),
        );
    }
}

/// 顶栏分段切换按钮：白色选中胶囊 + 灰底容器。
pub fn tab_button(text: &str, selected: bool) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_string())
            .size(13.0)
            .color(if selected { TEXT } else { TEXT_MUTED })
            .strong(),
    )
    .fill(if selected {
        Color32::WHITE
    } else {
        Color32::TRANSPARENT
    })
    .stroke(if selected {
        Stroke::new(1.0, BORDER_SOFT)
    } else {
        Stroke::NONE
    })
    .corner_radius(9.0)
    .min_size(Vec2::new(80.0, 27.0))
}

/// 主操作按钮。
pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_string())
            .size(13.0)
            .color(Color32::WHITE)
            .strong(),
    )
    .fill(ACCENT_STRONG)
    .stroke(Stroke::NONE)
    .corner_radius(9.0)
}

/// 次级操作按钮。
pub fn soft_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).size(13.0).color(TEXT))
        .fill(Color32::from_rgba_premultiplied(255, 255, 255, 230))
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(9.0)
}

/// 侧栏列表项背景色。
pub fn row_fill(selected: bool, hovered: bool) -> Color32 {
    if selected {
        Color32::from_rgba_premultiplied(255, 255, 255, 240)
    } else if hovered {
        Color32::from_rgba_premultiplied(255, 255, 255, 150)
    } else {
        Color32::TRANSPARENT
    }
}

/// 画布区域底色。
pub const CANVAS: Color32 = Color32::from_rgb(249, 249, 251);

/// 分隔线 / 弱边框。
pub fn hairline() -> Stroke {
    Stroke::new(1.0, Color32::from_black_alpha(20))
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
        Stroke::new(1.5, ACCENT)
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

/// 浮起面板的柔和外阴影。
pub fn panel_shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(16),
    }
}

/// 通用悬浮窗样式。
pub fn window_frame() -> Frame {
    Frame::new()
        .fill(Color32::from_rgb(252, 252, 253))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(18.0)
        .inner_margin(egui::Margin::same(16))
}
