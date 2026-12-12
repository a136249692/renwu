use eframe::egui;
use egui::{Color32, ColorImage, Context, Pos2, TextureHandle, Vec2};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct SharedImage {
    pub file_name: String,
    pub title: String,
    pub bytes: Vec<u8>,
    /// (图片夹 id, 图片记录 id)，用于跨模块剪切时回收来源。
    pub source: Option<(i64, i64)>,
}

#[derive(Debug, Clone, Default)]
pub struct ImageClipboard {
    pub items: Vec<SharedImage>,
    pub cut: bool,
}

pub struct Toast {
    message: String,
    until: Instant,
    error: bool,
}

impl Toast {
    pub fn new(message: impl Into<String>, error: bool) -> Self {
        Self {
            message: message.into(),
            until: Instant::now() + Duration::from_secs(4),
            error,
        }
    }

    pub fn is_expired(&self) -> bool {
        Instant::now() > self.until
    }

    pub fn show(&self, ctx: &Context) {
        if self.is_expired() {
            return;
        }
        egui::Area::new(egui::Id::new("app-toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let (fill, border) = if self.error {
                    (
                        Color32::from_rgb(58, 28, 30),
                        crate::theme::DANGER.gamma_multiply(0.65),
                    )
                } else {
                    (
                        Color32::from_rgb(22, 45, 39),
                        crate::theme::SUCCESS.gamma_multiply(0.55),
                    )
                };
                egui::Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(1.0, border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(self.message.clone())
                                .size(13.5)
                                .color(crate::theme::TEXT),
                        );
                    });
            });
    }
}

#[derive(Default)]
pub struct TextureCache {
    values: HashMap<String, TextureHandle>,
}

impl TextureCache {
    pub fn get(&mut self, ctx: &Context, key: &str, bytes: &[u8]) -> Option<TextureHandle> {
        if let Some(texture) = self.values.get(key) {
            return Some(texture.clone());
        }
        let image = decode_color_image(bytes).ok()?;
        let texture = ctx.load_texture(key.to_string(), image, egui::TextureOptions::LINEAR);
        self.values.insert(key.to_string(), texture.clone());
        Some(texture)
    }

    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }
    pub fn clear(&mut self) {
        self.values.clear();
    }
}

pub fn decode_color_image(bytes: &[u8]) -> Result<ColorImage, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|e| format!("无法解码图片: {e}"))?
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

pub fn rgba_to_png(width: u32, height: u32, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image =
        image::RgbaImage::from_raw(width, height, bytes.to_vec()).ok_or("剪贴板图片尺寸无效")?;
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

thread_local! {
    // X11 的剪贴板由当前进程持有；句柄若在写入后立刻释放，其他读取方会丢失内容。
    static DESKTOP_CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
}

fn with_clipboard<T>(
    operation: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, String> {
    DESKTOP_CLIPBOARD.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        operation(slot.as_mut().expect("clipboard was initialized")).map_err(|e| e.to_string())
    })
}

pub fn clipboard_image() -> Option<Vec<u8>> {
    let img = with_clipboard(|clipboard| clipboard.get_image()).ok()?;
    rgba_to_png(img.width as u32, img.height as u32, &img.bytes).ok()
}

pub fn clipboard_text() -> Option<String> {
    with_clipboard(|clipboard| clipboard.get_text()).ok()
}

pub fn set_clipboard_text(text: &str) -> Result<(), String> {
    with_clipboard(|clipboard| clipboard.set_text(text.to_string()))
}

pub fn set_clipboard_image(bytes: &[u8]) -> Result<(), String> {
    let image = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let data = arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: std::borrow::Cow::Owned(image.into_raw()),
    };
    with_clipboard(|clipboard| clipboard.set_image(data))
}

/// 返回 Some(true)=确认，Some(false)=取消。
pub fn confirm_dialog(
    ctx: &Context,
    open: &mut bool,
    title: &str,
    message: &str,
    danger: bool,
) -> Option<bool> {
    if !*open {
        return None;
    }
    let mut result = None;
    let mut visible = *open;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .open(&mut visible)
        .show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(message);
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button("取消").clicked() {
                    result = Some(false);
                }
                let button =
                    egui::Button::new(if danger { "确认删除" } else { "确认" }).fill(if danger {
                        Color32::from_rgb(150, 55, 55)
                    } else {
                        ui.visuals().selection.bg_fill
                    });
                if ui.add(button).clicked() {
                    result = Some(true);
                }
            });
        });
    if result.is_some() {
        *open = false;
    } else {
        *open = visible;
    }
    result
}

pub fn world_to_screen(origin: Pos2, pan: Vec2, zoom: f32, x: f32, y: f32) -> Pos2 {
    origin + pan + Vec2::new(x * zoom, y * zoom)
}

pub fn screen_to_world(origin: Pos2, pan: Vec2, zoom: f32, point: Pos2) -> (f32, f32) {
    let p = (point - origin - pan) / zoom;
    (p.x, p.y)
}

pub fn zoom_at(pan: &mut Vec2, zoom: &mut f32, pointer: Pos2, origin: Pos2, factor: f32) {
    let before = (pointer - origin - *pan) / *zoom;
    *zoom = (*zoom * factor).clamp(0.2, 3.0);
    *pan = pointer - origin - before * *zoom;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_png_roundtrip_preserves_pixels() {
        let pixels = vec![255, 0, 0, 255, 0, 255, 0, 255];
        let png = rgba_to_png(2, 1, &pixels).unwrap();
        let image = decode_color_image(&png).unwrap();
        assert_eq!(image.size, [2, 1]);
        assert_eq!(image.pixels[0], Color32::RED);
        assert_eq!(image.pixels[1], Color32::GREEN);
    }

    #[test]
    fn world_screen_and_zoom_keep_pointer_anchor() {
        let origin = Pos2::new(100.0, 80.0);
        let mut pan = Vec2::new(30.0, 20.0);
        let mut zoom = 1.0;
        let pointer = Pos2::new(500.0, 400.0);
        let (wx, wy) = screen_to_world(origin, pan, zoom, pointer);
        let screen = world_to_screen(origin, pan, zoom, wx, wy);
        assert!(screen.distance(pointer) < 0.001);
        zoom_at(&mut pan, &mut zoom, pointer, origin, 1.5);
        let after = world_to_screen(origin, pan, zoom, wx, wy);
        assert!(after.distance(pointer) < 0.001);
    }
}
