use crate::app::UiState;
use crate::db::{self, ImageFolder, ImageItem};
use crate::layout;
use crate::prefs::Preferences;
use crate::store::{self, Store};
use crate::widgets::{self, confirm_dialog, ImageClipboard, SharedImage, TextureCache};
use eframe::egui::{
    self, Align2, Color32, FontId, Id, Pos2, RichText, Sense, Stroke, TextureHandle, Vec2,
};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

const FOLDER_ORDER_KEY: &str = "glassCanvas.imageFolderOrder";
const ACTIVE_FOLDER_KEY: &str = "glassCanvas.activeImageFolder";
const GROUPS_KEY: &str = "glassCanvas.imageGroups";
const BIG_GROUPS_KEY: &str = "glassCanvas.imageBigGroups";
const NOTES_KEY: &str = "glassCanvas.imageNotes";
const DEFAULT_CARD_SIZE: f64 = 220.0;
const CAPTION_H: f64 = 28.0;
const ARRANGE_GAP: f64 = 16.0;
const BG_HEAD_H: f64 = 42.0;
const BG_PAD: f64 = 14.0;
const BG_SUB_LABEL_H: f64 = 24.0;
const BG_SUB_PAD: f64 = 10.0;
const BG_ITEM_GAP: f64 = 8.0;
const MAX_IMAGE_BYTES: usize = 30 * 1024 * 1024;
const MAX_COMPOSITE_PIXELS: u64 = 100_000_000;

#[derive(Debug, Clone, Copy, PartialEq)]
struct WorldRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl WorldRect {
    #[allow(dead_code)]
    fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alignment {
    Left,
    Right,
    Top,
    Bottom,
    CenterH,
    CenterV,
}

#[derive(Debug, Clone)]
enum ConfirmAction {
    DeleteFolder(i64),
    DeleteItems(Vec<i64>),
    DeleteBigGroup(String),
    Combine,
    Uncombine(i64),
}

#[derive(Debug, Clone)]
struct CardDrag {
    anchor: i64,
    pointer: Pos2,
    starts: Vec<(i64, f64, f64)>,
}

#[derive(Debug, Clone)]
struct BigDrag {
    id: String,
    pointer: Pos2,
    x: f32,
    y: f32,
    item_starts: Vec<(i64, f64, f64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct BigGroupData {
    id: String,
    name: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    #[serde(default, alias = "group_ids")]
    group_ids: Vec<String>,
    #[serde(default = "default_columns", rename = "cols", alias = "columns")]
    columns: usize,
    #[serde(default = "default_true")]
    auto_height: bool,
}

fn default_columns() -> usize {
    3
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
struct SlideState {
    chain: Vec<String>,
    group_pos: usize,
    items: Vec<ImageItem>,
    index: usize,
    zoom: f32,
    pan: Vec2,
}

#[derive(Debug, Clone)]
struct ComposeSource {
    item: ImageItem,
    bytes: Vec<u8>,
    image: RgbaImage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CombineSnapshot {
    folder_id: i64,
    combo_file_path: String,
    sources: Vec<SnapshotSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnapshotSource {
    file_name: String,
    title: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    z: i64,
    data_path: String,
}

pub struct ImagesState {
    data_dir: PathBuf,
    folders: Vec<ImageFolder>,
    active: Option<i64>,
    items: Vec<ImageItem>,
    selection: HashSet<i64>,
    pan: Vec2,
    zoom: f32,
    z_top: i64,
    viewport: Vec2,
    textures: TextureCache,
    image_bytes: HashMap<i64, Vec<u8>>,
    failed_images: HashSet<i64>,
    groups: BTreeMap<String, Vec<i64>>,
    big_group_map: BTreeMap<String, Vec<BigGroupData>>,
    big_groups: Vec<BigGroupData>,
    big_view_indices: HashMap<String, usize>,
    notes: BTreeMap<String, String>,
    note_folder: Option<i64>,
    note_text: String,
    note_rich: bool,
    note_selection: Option<Range<usize>>,
    note_expanded: bool,
    notes_open: bool,
    folder_rename: Option<i64>,
    folder_rename_text: String,
    folder_focus: bool,
    title_edit: Option<i64>,
    title_text: String,
    title_focus: bool,
    big_rename: Option<String>,
    big_rename_text: String,
    big_focus: bool,
    pending_confirm: Option<ConfirmAction>,
    card_drag: Option<CardDrag>,
    big_drag: Option<BigDrag>,
    slide: Option<SlideState>,
    startup_error: Option<String>,
}

impl ImagesState {
    pub fn new(store: &Store, prefs: &Preferences) -> Self {
        let mut errors = Vec::new();
        let mut folders = store.image_folders().unwrap_or_else(|e| {
            errors.push(e);
            Vec::new()
        });
        sort_folders(&mut folders, prefs);
        let remembered = prefs.get_i64(ACTIVE_FOLDER_KEY, 0);
        let active = folders
            .iter()
            .find(|f| f.id == remembered)
            .or_else(|| folders.first())
            .map(|f| f.id);
        let items = active
            .and_then(|id| match store.image_items(id) {
                Ok(items) => Some(items),
                Err(e) => {
                    errors.push(e);
                    None
                }
            })
            .unwrap_or_default();
        let mut groups: BTreeMap<String, Vec<i64>> = prefs.get_json(GROUPS_KEY).unwrap_or_default();
        let mut valid_ids = HashSet::new();
        for folder in &folders {
            match store.image_items(folder.id) {
                Ok(items) => valid_ids.extend(items.into_iter().map(|it| it.id)),
                Err(e) => errors.push(e),
            }
        }
        cleanup_groups(&mut groups, &valid_ids);
        let big_group_map: BTreeMap<String, Vec<BigGroupData>> =
            prefs.get_json(BIG_GROUPS_KEY).unwrap_or_default();
        let mut big_groups = active
            .and_then(|id| big_group_map.get(&id.to_string()).cloned())
            .unwrap_or_default();
        prune_big_groups(&mut big_groups, &groups);
        let notes: BTreeMap<String, String> = prefs.get_json(NOTES_KEY).unwrap_or_default();
        let (note_text, note_rich) = active
            .and_then(|id| notes.get(&id.to_string()))
            .map(|s| note_from_storage(s))
            .unwrap_or_default();
        let (pan, zoom) = active
            .and_then(|id| folders.iter().find(|f| f.id == id))
            .map(|f| {
                (
                    Vec2::new(f.pan_x as f32, f.pan_y as f32),
                    sanitize_zoom(f.zoom as f32),
                )
            })
            .unwrap_or((Vec2::new(40.0, 40.0), 1.0));
        let z_top = items.iter().map(|it| it.z).max().unwrap_or(100).max(100);
        Self {
            data_dir: store.data_dir.clone(),
            folders,
            active,
            items,
            selection: HashSet::new(),
            pan,
            zoom,
            z_top,
            viewport: Vec2::new(800.0, 600.0),
            textures: TextureCache::default(),
            image_bytes: HashMap::new(),
            failed_images: HashSet::new(),
            groups,
            big_group_map,
            big_groups,
            big_view_indices: HashMap::new(),
            notes,
            note_folder: active,
            note_text,
            note_rich,
            note_selection: None,
            note_expanded: false,
            notes_open: false,
            folder_rename: None,
            folder_rename_text: String::new(),
            folder_focus: false,
            title_edit: None,
            title_text: String::new(),
            title_focus: false,
            big_rename: None,
            big_rename_text: String::new(),
            big_focus: false,
            pending_confirm: None,
            card_drag: None,
            big_drag: None,
            slide: None,
            startup_error: if errors.is_empty() {
                None
            } else {
                Some(errors.join("；"))
            },
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if let Some(error) = self.startup_error.take() {
            shared.error(format!("图片墙加载失败：{error}"));
        }
        self.handle_shortcuts(ui, store, prefs, shared);
        self.header(ui, store, prefs, shared);
        ui.separator();
        let height = ui.available_height().max(180.0);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(190.0, height),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    egui::Frame::new()
                        .fill(crate::theme::PANEL)
                        .stroke(egui::Stroke::new(1.0, crate::theme::BORDER_SOFT))
                        .corner_radius(16.0)
                        .shadow(crate::theme::panel_shadow())
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(166.0);
                            ui.set_min_height(height - 20.0);
                            self.folder_sidebar(ui, store, prefs, shared);
                        });
                },
            );
            ui.add_space(10.0);
            self.canvas(ui, store, prefs, shared, height);
        });
        self.note_window(ui, prefs, shared);
        self.slideshow(ui, store, shared);
        self.confirm(ui, store, prefs, shared);
    }

    fn header(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        ui.horizontal(|ui| {
            let name = self
                .active
                .and_then(|id| self.folders.iter().find(|f| f.id == id))
                .map(|f| f.name.as_str())
                .unwrap_or("图片墙");
            ui.heading(name);
            ui.label(format!(
                "{} 张 · 已选 {} 张",
                self.items.len(),
                self.selection.len()
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(if self.notes_open {
                        "收起笔记"
                    } else {
                        "图片夹笔记"
                    })
                    .clicked()
                {
                    if self.notes_open {
                        self.save_note(prefs, shared);
                    }
                    self.notes_open = !self.notes_open;
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("+ 上传")
                .on_hover_text("选择一张或多张图片；没有图片夹时会自动创建")
                .clicked()
            {
                self.upload_dialog(store, prefs, shared);
            }
            if ui
                .add_enabled(self.active.is_some(), egui::Button::new("新建大组"))
                .clicked()
            {
                self.create_big_group(store, prefs, shared);
            }
            ui.separator();
            if ui
                .add_enabled(!self.selection.is_empty(), egui::Button::new("复制"))
                .on_hover_text("Ctrl+C，包含标题")
                .clicked()
            {
                self.copy_selection(store, shared, CopyKind::Copy);
            }
            if ui
                .add_enabled(!self.selection.is_empty(), egui::Button::new("仅图片"))
                .on_hover_text("Ctrl+Shift+C，不包含标题")
                .clicked()
            {
                self.copy_selection(store, shared, CopyKind::ImageOnly);
            }
            if ui
                .add_enabled(!self.selection.is_empty(), egui::Button::new("剪切"))
                .on_hover_text("Ctrl+X，粘贴成功后回收来源")
                .clicked()
            {
                self.copy_selection(store, shared, CopyKind::Cut);
            }
            if ui
                .add_enabled(
                    self.active.is_some() && !shared.shared_clip.items.is_empty(),
                    egui::Button::new("粘贴"),
                )
                .clicked()
            {
                self.paste_shared(store, prefs, shared);
            }
            if ui
                .add_enabled(!self.selection.is_empty(), egui::Button::new("删除"))
                .clicked()
            {
                self.pending_confirm = Some(ConfirmAction::DeleteItems(
                    self.selection.iter().copied().collect(),
                ));
            }
            ui.separator();
            if ui
                .add_enabled(self.selection.len() >= 2, egui::Button::new("组合 PNG"))
                .on_hover_text("合成一张 PNG，原图可通过快照拆分恢复")
                .clicked()
            {
                self.pending_confirm = Some(ConfirmAction::Combine);
            }
            let combo = self.selection.len() == 1
                && self
                    .selection
                    .iter()
                    .next()
                    .is_some_and(|id| snapshot_json_path(&store.data_dir, *id).exists());
            if ui.add_enabled(combo, egui::Button::new("拆分")).clicked() {
                self.pending_confirm = Some(ConfirmAction::Uncombine(
                    *self.selection.iter().next().unwrap(),
                ));
            }
            if ui
                .add_enabled(self.selection.len() >= 2, egui::Button::new("分组"))
                .clicked()
            {
                self.group_selection(prefs, shared);
            }
            let common = self.common_group();
            if ui
                .add_enabled(common.is_some(), egui::Button::new("解散"))
                .clicked()
            {
                self.ungroup_selection(prefs, shared);
            }
            if ui
                .add_enabled(self.selection.len() >= 2, egui::Button::new("横向整理"))
                .clicked()
            {
                self.arrange_selection(store, shared, false);
            }
            if ui
                .add_enabled(self.selection.len() >= 2, egui::Button::new("纵向整理"))
                .clicked()
            {
                self.arrange_selection(store, shared, true);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("对齐：");
            for (label, mode) in [
                ("左", Alignment::Left),
                ("右", Alignment::Right),
                ("上", Alignment::Top),
                ("下", Alignment::Bottom),
                ("水平居中", Alignment::CenterH),
                ("垂直居中", Alignment::CenterV),
            ] {
                if ui
                    .add_enabled(self.selection.len() >= 2, egui::Button::new(label))
                    .clicked()
                {
                    self.align_selection(store, shared, mode);
                }
            }
            ui.separator();
            if ui.button("−").clicked() {
                self.zoom_by(store, shared, 1.0 / 1.2);
            }
            ui.label(format!("{:.0}%", self.zoom * 100.0));
            if ui.button("+").clicked() {
                self.zoom_by(store, shared, 1.2);
            }
            if ui.button("适应画布").clicked() {
                self.fit_view(store, shared);
            }
        });
        ui.label(RichText::new("双击空白上传 · Ctrl+V 粘贴 · 拖入图片文件 · 滚轮缩放 · 拖动空白平移 · 双击标题改名").weak().small());
    }

    fn folder_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if ui.button("+ 新建图片夹").clicked() {
            match db::create_image_folder(&store.conn, "") {
                Ok(folder) => {
                    let id = folder.id;
                    self.folders.push(folder);
                    self.activate_folder(id, store, prefs, shared);
                    self.folder_rename = Some(id);
                    self.folder_rename_text = self
                        .folders
                        .iter()
                        .find(|f| f.id == id)
                        .map(|f| f.name.clone())
                        .unwrap_or_default();
                    self.folder_focus = true;
                }
                Err(e) => shared.error(format!("新建图片夹失败：{e}")),
            }
        }
        ui.add_space(6.0);
        sort_folders(&mut self.folders, prefs);
        let folders = self.folders.clone();
        egui::ScrollArea::vertical()
            .id_salt("image-folder-list")
            .show(ui, |ui| {
                for (index, folder) in folders.iter().enumerate() {
                    ui.group(|ui| {
                        ui.set_width(166.0);
                        if self.folder_rename == Some(folder.id) {
                            let response = ui.add(
                                egui::TextEdit::singleline(&mut self.folder_rename_text)
                                    .desired_width(160.0),
                            );
                            if self.folder_focus {
                                response.request_focus();
                                self.folder_focus = false;
                            }
                            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if escape {
                                self.folder_rename = None;
                            } else if enter || response.lost_focus() {
                                self.commit_folder_rename(store, shared, folder.id);
                            }
                        } else {
                            let response = ui.selectable_label(
                                self.active == Some(folder.id),
                                format!("{}  ({})", folder.name, folder.total),
                            );
                            if response.clicked() && self.active != Some(folder.id) {
                                self.activate_folder(folder.id, store, prefs, shared);
                            }
                            if response.double_clicked() {
                                self.folder_rename = Some(folder.id);
                                self.folder_rename_text = folder.name.clone();
                                self.folder_focus = true;
                            }
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(index > 0, egui::Button::new("上移"))
                                .clicked()
                            {
                                self.move_folder(folder.id, -1, prefs, shared);
                            }
                            if ui
                                .add_enabled(index + 1 < folders.len(), egui::Button::new("下移"))
                                .clicked()
                            {
                                self.move_folder(folder.id, 1, prefs, shared);
                            }
                            if ui.small_button("改名").clicked() {
                                self.folder_rename = Some(folder.id);
                                self.folder_rename_text = folder.name.clone();
                                self.folder_focus = true;
                            }
                            if ui.small_button("删除").clicked() {
                                self.pending_confirm = Some(ConfirmAction::DeleteFolder(folder.id));
                            }
                        });
                    });
                }
            });
        if folders.is_empty() {
            ui.label("尚未创建图片夹\n可直接上传图片");
        }
    }

    fn canvas(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
        height: f32,
    ) {
        let size = Vec2::new(ui.available_width(), height).max(Vec2::new(100.0, 100.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.viewport = rect.size();
        let background = ui.interact(
            rect,
            Id::new("image-canvas-background"),
            Sense::click_and_drag(),
        );
        let old_clip = ui.clip_rect();
        ui.set_clip_rect(rect);
        ui.painter().rect_filled(rect, 0.0, crate::theme::CANVAS);
        self.draw_grid(ui, rect);
        self.draw_big_groups(ui, rect, store, prefs, shared);
        self.draw_cards(ui, rect, store, prefs, shared);
        if self.active.is_none() {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "双击空白上传，图片夹会自动创建",
                FontId::proportional(18.0),
                Color32::GRAY,
            );
        } else if self.items.is_empty() {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "双击空白上传，或将图片拖到这里",
                FontId::proportional(18.0),
                Color32::GRAY,
            );
        }
        if background.clicked() && !ui.input(|i| i.modifiers.command) {
            self.selection.clear();
        }
        if background.double_clicked() {
            self.upload_dialog(store, prefs, shared);
        }
        if background.dragged() && self.card_drag.is_none() && self.big_drag.is_none() {
            self.pan += background.drag_delta();
            ui.ctx().request_repaint();
        }
        if background.drag_stopped() {
            self.save_view(store, shared);
        }
        let pointer_in_canvas = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|pointer| rect.contains(pointer));
        if pointer_in_canvas && !self.notes_open {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.01 && self.slide.is_none() {
                if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                    widgets::zoom_at(
                        &mut self.pan,
                        &mut self.zoom,
                        pointer,
                        rect.min,
                        (scroll * 0.0015).exp(),
                    );
                    self.zoom = sanitize_zoom(self.zoom);
                    self.save_view(store, shared);
                }
            }
        }
        let dropped = ui.input(|i| i.raw.dropped_files.clone());
        let in_canvas = ui
            .input(|i| i.pointer.hover_pos())
            .map_or(true, |p| rect.contains(p));
        if !dropped.is_empty() && in_canvas {
            self.import_dropped(dropped, store, prefs, shared);
        }
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) && in_canvas {
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(3.0, Color32::LIGHT_BLUE),
                egui::StrokeKind::Inside,
            );
        }
        ui.set_clip_rect(old_clip);
    }

    fn draw_grid(&self, ui: &egui::Ui, rect: egui::Rect) {
        let spacing = 40.0 * self.zoom;
        if spacing < 8.0 {
            return;
        }
        let painter = ui.painter();
        let mut x = rect.left() + self.pan.x.rem_euclid(spacing);
        while x < rect.right() {
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(1.0, Color32::from_black_alpha(12)),
            );
            x += spacing;
        }
        let mut y = rect.top() + self.pan.y.rem_euclid(spacing);
        while y < rect.bottom() {
            painter.line_segment(
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                Stroke::new(1.0, Color32::from_black_alpha(12)),
            );
            y += spacing;
        }
    }

    fn draw_cards(
        &mut self,
        ui: &mut egui::Ui,
        canvas: egui::Rect,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let mut ordered = self.items.clone();
        ordered.sort_by_key(|it| (if it.z == 0 { it.id } else { it.z }, it.id));
        for item in ordered {
            let top_left = widgets::world_to_screen(
                canvas.min,
                self.pan,
                self.zoom,
                item.x as f32,
                item.y as f32,
            );
            let w = item_width(&item) as f32 * self.zoom;
            let h = item_height(&item) as f32 * self.zoom;
            let caption_h = (CAPTION_H as f32 * self.zoom).max(20.0);
            let image_rect =
                egui::Rect::from_min_size(top_left, Vec2::new(w.max(30.0), h.max(30.0)));
            let card_rect = egui::Rect::from_min_size(
                top_left,
                Vec2::new(w.max(30.0), h.max(30.0) + caption_h),
            );
            let selected = self.selection.contains(&item.id);
            ui.painter().rect_filled(
                card_rect,
                8.0,
                if ui.rect_contains_pointer(card_rect) {
                    crate::theme::SURFACE_HOVER
                } else {
                    crate::theme::SURFACE
                },
            );
            ui.painter().rect_stroke(
                card_rect,
                8.0,
                Stroke::new(
                    if selected { 2.0 } else { 1.0 },
                    if selected {
                        crate::theme::ACCENT
                    } else {
                        crate::theme::BORDER_SOFT
                    },
                ),
                egui::StrokeKind::Outside,
            );
            match self.texture_for(ui, &item, shared) {
                Some(texture) => {
                    let fitted = contain_rect(image_rect, texture.size());
                    ui.painter().image(
                        texture.id(),
                        fitted,
                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => {
                    ui.painter().text(
                        image_rect.center(),
                        Align2::CENTER_CENTER,
                        "图片不可用",
                        FontId::proportional(13.0),
                        Color32::LIGHT_RED,
                    );
                }
            }
            let response = ui.interact(
                card_rect,
                Id::new(("image-card", item.id)),
                Sense::click_and_drag(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    ui.is_enabled(),
                    selected,
                    format!("图片卡片 {}：{}", item.id, item.title),
                )
            });
            if response.drag_started() {
                let additive = ui.input(|i| i.modifiers.command);
                let keep_multi_selection =
                    !additive && self.selection.contains(&item.id) && self.selection.len() > 1;
                if keep_multi_selection {
                    let ids: Vec<i64> = self.selection.iter().copied().collect();
                    self.bring_to_front(&ids, store, shared);
                } else {
                    self.select_item(item.id, additive, store, shared);
                }
                if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                    let ids = self.drag_ids(item.id);
                    self.card_drag = Some(CardDrag {
                        anchor: item.id,
                        pointer,
                        starts: ids
                            .iter()
                            .filter_map(|id| {
                                self.items
                                    .iter()
                                    .find(|it| it.id == *id)
                                    .map(|it| (it.id, it.x, it.y))
                            })
                            .collect(),
                    });
                }
            }
            if response.clicked() {
                self.select_item(item.id, ui.input(|i| i.modifiers.command), store, shared);
            }
            if response.double_clicked() {
                if let Some(gid) = self
                    .group_for_item(item.id)
                    .filter(|gid| self.big_group_for_group(gid).is_some())
                {
                    self.open_slideshow(&gid, shared);
                } else {
                    self.title_edit = Some(item.id);
                    self.title_text = item.title.clone();
                    self.title_focus = true;
                }
            }
            if response.dragged() {
                if let (Some(drag), Some(pointer)) =
                    (&self.card_drag, ui.input(|i| i.pointer.interact_pos()))
                {
                    if drag.anchor == item.id {
                        let delta = (pointer - drag.pointer) / self.zoom;
                        for (id, x, y) in &drag.starts {
                            if let Some(it) = self.items.iter_mut().find(|it| it.id == *id) {
                                it.x = x + delta.x as f64;
                                it.y = y + delta.y as f64;
                            }
                        }
                        ui.ctx().request_repaint();
                    }
                }
            }
            if response.drag_stopped() {
                if let Some(drag) = self.card_drag.take() {
                    if drag.anchor == item.id {
                        self.finish_card_drag(ui, drag, store, prefs, shared);
                    }
                }
            }
            let caption = egui::Rect::from_min_size(
                Pos2::new(card_rect.left(), image_rect.bottom()),
                Vec2::new(card_rect.width(), caption_h),
            );
            ui.painter().line_segment(
                [caption.left_top(), caption.right_top()],
                egui::Stroke::new(1.0, crate::theme::BORDER_SOFT),
            );
            if self.title_edit == Some(item.id) {
                let edit = ui.put(
                    caption,
                    egui::TextEdit::singleline(&mut self.title_text)
                        .desired_width(caption.width())
                        .font(FontId::proportional(12.0)),
                );
                if self.title_focus {
                    edit.request_focus();
                    self.title_focus = false;
                }
                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if escape {
                    self.title_edit = None;
                } else if enter || edit.lost_focus() {
                    self.commit_title(store, shared, item.id);
                }
            } else {
                let title = if item.title.trim().is_empty() {
                    "（无标题）"
                } else {
                    item.title.trim()
                };
                ui.painter().text(
                    caption.left_center() + Vec2::new(6.0, 0.0),
                    Align2::LEFT_CENTER,
                    title,
                    FontId::proportional(12.0),
                    Color32::from_rgb(90, 90, 96),
                );
            }
            let top_rect = egui::Rect::from_min_size(
                image_rect.right_top() + Vec2::new(-52.0, 4.0),
                Vec2::new(22.0, 20.0),
            );
            let delete_rect = egui::Rect::from_min_size(
                image_rect.right_top() + Vec2::new(-26.0, 4.0),
                Vec2::new(22.0, 20.0),
            );
            if ui.put(top_rect, egui::Button::new("顶")).clicked() {
                let ids = self
                    .group_for_item(item.id)
                    .and_then(|gid| self.groups.get(&gid).cloned())
                    .unwrap_or_else(|| vec![item.id]);
                self.bring_to_front(&ids, store, shared);
            }
            if ui.put(delete_rect, egui::Button::new("×")).clicked() {
                self.pending_confirm = Some(ConfirmAction::DeleteItems(vec![item.id]));
            }
            let handle_rect = egui::Rect::from_min_size(
                image_rect.right_bottom() - Vec2::new(14.0, 14.0),
                Vec2::new(14.0, 14.0),
            );
            let resize = ui.interact(
                handle_rect,
                Id::new(("image-resize", item.id)),
                Sense::drag(),
            );
            ui.painter().rect_filled(
                handle_rect,
                2.0,
                if selected {
                    Color32::LIGHT_BLUE
                } else {
                    Color32::GRAY
                },
            );
            if resize.dragged() {
                let delta = resize.drag_delta() / self.zoom;
                if let Some(it) = self.items.iter_mut().find(|it| it.id == item.id) {
                    it.width = (item_width(it) + delta.x as f64).clamp(60.0, 16_000.0);
                    it.height = (item_height(it) + delta.y as f64).clamp(60.0, 16_000.0);
                }
                ui.ctx().request_repaint();
            }
            if resize.drag_stopped() {
                self.save_item(item.id, store, shared);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_big_groups(
        &mut self,
        ui: &mut egui::Ui,
        canvas: egui::Rect,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let groups = self.big_groups.clone();
        for bg in groups {
            let min = widgets::world_to_screen(canvas.min, self.pan, self.zoom, bg.x, bg.y);
            let rect = egui::Rect::from_min_size(min, Vec2::new(bg.w, bg.h) * self.zoom);
            ui.painter()
                .rect_filled(rect, 12.0, Color32::from_rgba_unmultiplied(0, 113, 227, 16));
            ui.painter().rect_stroke(
                rect,
                12.0,
                Stroke::new(1.2, crate::theme::ACCENT.gamma_multiply(0.35)),
                egui::StrokeKind::Outside,
            );
            for (group_index, gid) in bg.group_ids.iter().enumerate() {
                let members = self.group_items(gid);
                if members.is_empty() {
                    continue;
                }
                if let Some(bounds) = item_bounds(&members) {
                    let sub_min = widgets::world_to_screen(
                        canvas.min,
                        self.pan,
                        self.zoom,
                        bounds.x as f32 - 8.0,
                        bounds.y as f32 - BG_SUB_LABEL_H as f32,
                    );
                    let sub_rect = egui::Rect::from_min_size(
                        sub_min,
                        Vec2::new(
                            bounds.w as f32 + 16.0,
                            bounds.h as f32 + BG_SUB_LABEL_H as f32 + 12.0,
                        ) * self.zoom,
                    );
                    ui.painter().rect_stroke(
                        sub_rect,
                        4.0,
                        Stroke::new(1.0, crate::theme::BORDER),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        sub_rect.left_top() + Vec2::new(5.0, 4.0),
                        Align2::LEFT_TOP,
                        format!("组 {} · {} 张", group_index + 1, members.len()),
                        FontId::proportional(11.0),
                        crate::theme::TEXT_FAINT,
                    );
                    if ui
                        .interact(sub_rect, Id::new(("image-subgroup", gid)), Sense::click())
                        .double_clicked()
                    {
                        self.open_slideshow(gid, shared);
                    }
                }
            }
            let header = egui::Rect::from_min_size(
                rect.min,
                Vec2::new(rect.width(), (BG_HEAD_H as f32 * self.zoom).max(30.0)),
            );
            ui.painter()
                .rect_filled(header, 7.0, crate::theme::SURFACE_HOVER);
            let header_response = ui.interact(
                header,
                Id::new(("image-big-header", &bg.id)),
                Sense::click_and_drag(),
            );
            header_response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    ui.is_enabled(),
                    format!("大组：{} · {} 组", bg.name, bg.group_ids.len()),
                )
            });
            if header_response.double_clicked() {
                if let Some(gid) = bg
                    .group_ids
                    .iter()
                    .find(|gid| !self.group_items(gid).is_empty())
                    .cloned()
                {
                    self.open_slideshow(&gid, shared);
                } else {
                    shared.error("这个大组里还没有可放映的分组");
                }
            }
            if header_response.drag_started() {
                if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                    let starts = self
                        .big_group_items(&bg)
                        .into_iter()
                        .map(|it| (it.id, it.x, it.y))
                        .collect();
                    self.big_drag = Some(BigDrag {
                        id: bg.id.clone(),
                        pointer,
                        x: bg.x,
                        y: bg.y,
                        item_starts: starts,
                    });
                }
            }
            if header_response.dragged() {
                if let (Some(drag), Some(pointer)) =
                    (&self.big_drag, ui.input(|i| i.pointer.interact_pos()))
                {
                    if drag.id == bg.id {
                        let delta = (pointer - drag.pointer) / self.zoom;
                        if let Some(current) = self.big_groups.iter_mut().find(|b| b.id == bg.id) {
                            current.x = drag.x + delta.x;
                            current.y = drag.y + delta.y;
                        }
                        for (id, x, y) in &drag.item_starts {
                            if let Some(it) = self.items.iter_mut().find(|it| it.id == *id) {
                                it.x = x + delta.x as f64;
                                it.y = y + delta.y as f64;
                            }
                        }
                        ui.ctx().request_repaint();
                    }
                }
            }
            if header_response.drag_stopped() {
                if self.big_drag.as_ref().is_some_and(|d| d.id == bg.id) {
                    self.big_drag = None;
                    for it in self.big_group_items(&bg) {
                        self.save_item(it.id, store, shared);
                    }
                    self.persist_big_groups(prefs, shared);
                }
            }
            if self.big_rename.as_deref() == Some(&bg.id) {
                let name_rect = egui::Rect::from_min_size(
                    header.min + Vec2::new(5.0, 4.0),
                    Vec2::new((header.width() - 250.0).max(70.0), 24.0),
                );
                let edit = ui.put(
                    name_rect,
                    egui::TextEdit::singleline(&mut self.big_rename_text),
                );
                if self.big_focus {
                    edit.request_focus();
                    self.big_focus = false;
                }
                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if escape {
                    self.big_rename = None;
                } else if enter || edit.lost_focus() {
                    self.commit_big_rename(prefs, shared, &bg.id);
                }
            } else {
                ui.painter().text(
                    header.left_center() + Vec2::new(7.0, 0.0),
                    Align2::LEFT_CENTER,
                    format!("{} · {} 组", bg.name, bg.group_ids.len()),
                    FontId::proportional(13.0),
                    Color32::WHITE,
                );
            }
            let mut right = header.right() - 4.0;
            let mut button = |label: &str, width: f32, ui: &mut egui::Ui| {
                right -= width;
                let r = egui::Rect::from_min_size(
                    Pos2::new(right, header.top() + 4.0),
                    Vec2::new(width - 3.0, 23.0),
                );
                ui.put(r, egui::Button::new(label).small()).clicked()
            };
            if button("删", 30.0, ui) {
                self.pending_confirm = Some(ConfirmAction::DeleteBigGroup(bg.id.clone()));
            }
            if button("▶组", 43.0, ui) {
                self.focus_big_group(&bg.id, 1, store, shared);
            }
            if button("◀组", 43.0, ui) {
                self.focus_big_group(&bg.id, -1, store, shared);
            }
            let columns_label = if bg.columns == 0 {
                "自适应".to_string()
            } else {
                format!("{} 列", bg.columns)
            };
            if button(&columns_label, 58.0, ui) {
                self.cycle_big_columns(&bg.id, store, prefs, shared);
            }
            if button("改名", 43.0, ui) {
                self.big_rename = Some(bg.id.clone());
                self.big_rename_text = bg.name.clone();
                self.big_focus = true;
            }
            let resize_rect = egui::Rect::from_min_size(
                rect.right_bottom() - Vec2::new(16.0, 16.0),
                Vec2::new(16.0, 16.0),
            );
            let resize = ui.interact(
                resize_rect,
                Id::new(("image-big-resize", &bg.id)),
                Sense::drag(),
            );
            ui.painter()
                .rect_filled(resize_rect, 2.0, Color32::from_gray(110));
            if resize.dragged() {
                let delta = resize.drag_delta() / self.zoom;
                if let Some(current) = self.big_groups.iter_mut().find(|b| b.id == bg.id) {
                    current.w = (current.w + delta.x).max(300.0);
                    current.h = (current.h + delta.y).max(160.0);
                }
            }
            if resize.drag_stopped() {
                if let Some(current) = self.big_groups.iter_mut().find(|b| b.id == bg.id) {
                    current.auto_height = false;
                }
                self.layout_big_group(&bg.id, store, prefs, shared);
            }
        }
    }

    fn finish_card_drag(
        &mut self,
        ui: &egui::Ui,
        drag: CardDrag,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let ids: Vec<i64> = drag.starts.iter().map(|v| v.0).collect();
        for id in &ids {
            self.save_item(*id, store, shared);
        }
        let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let canvas = ui.clip_rect();
        let world = widgets::screen_to_world(canvas.min, self.pan, self.zoom, pointer);
        let target = self
            .big_groups
            .iter()
            .rev()
            .find(|bg| {
                world.0 >= bg.x
                    && world.0 <= bg.x + bg.w
                    && world.1 >= bg.y
                    && world.1 <= bg.y + bg.h
            })
            .map(|bg| bg.id.clone());
        let gids: HashSet<String> = ids
            .iter()
            .filter_map(|id| self.group_for_item(*id))
            .collect();
        if let Some(target) = target {
            if gids.is_empty() {
                shared.error("请先把图片分组，再整组拖进大组");
            } else {
                self.add_groups_to_big(&target, &gids, store, prefs, shared);
            }
        } else if !gids.is_empty() {
            self.remove_groups_from_big(&gids, store, prefs, shared);
        }
    }

    fn texture_for(
        &mut self,
        ui: &egui::Ui,
        item: &ImageItem,
        shared: &mut UiState,
    ) -> Option<TextureHandle> {
        if !self.image_bytes.contains_key(&item.id) {
            if self.failed_images.contains(&item.id) {
                return None;
            }
            match db::read_image_file(&self.data_dir, item.folder_id, &item.file_path) {
                Ok(bytes) => {
                    self.image_bytes.insert(item.id, bytes);
                }
                Err(e) => {
                    self.failed_images.insert(item.id);
                    shared.error(format!("读取图片「{}」失败：{e}", item.title));
                    return None;
                }
            }
        }
        let bytes = self.image_bytes.get(&item.id)?;
        let key = format!("image-item-{}-{}", item.id, item.created_at);
        self.textures.get(ui.ctx(), &key, bytes)
    }

    fn save_item(&self, id: i64, store: &Store, shared: &mut UiState) {
        if let Some(it) = self.items.iter().find(|it| it.id == id) {
            if let Err(e) = db::update_image_item(
                &store.conn,
                id,
                it.x,
                it.y,
                item_width(it),
                item_height(it),
                &it.title,
                it.z,
            ) {
                shared.error(format!("保存图片布局失败：{e}"));
            }
        }
    }

    fn select_item(&mut self, id: i64, additive: bool, store: &Store, shared: &mut UiState) {
        if additive {
            if !self.selection.remove(&id) {
                self.selection.insert(id);
            }
        } else {
            self.selection.clear();
            if let Some(gid) = self.group_for_item(id) {
                if let Some(members) = self.groups.get(&gid) {
                    self.selection.extend(members.iter().copied());
                }
            } else {
                self.selection.insert(id);
            }
        }
        let ids = self
            .group_for_item(id)
            .and_then(|gid| self.groups.get(&gid).cloned())
            .unwrap_or_else(|| vec![id]);
        self.bring_to_front(&ids, store, shared);
    }

    fn drag_ids(&self, id: i64) -> Vec<i64> {
        if self.selection.contains(&id) && self.selection.len() > 1 {
            self.selection.iter().copied().collect()
        } else {
            vec![id]
        }
    }

    fn bring_to_front(&mut self, ids: &[i64], store: &Store, shared: &mut UiState) {
        for id in ids {
            self.z_top += 1;
            if let Some(it) = self.items.iter_mut().find(|it| it.id == *id) {
                it.z = self.z_top;
            }
            self.save_item(*id, store, shared);
        }
    }

    fn group_for_item(&self, id: i64) -> Option<String> {
        self.groups
            .iter()
            .find(|(_, ids)| ids.contains(&id))
            .map(|(gid, _)| gid.clone())
    }

    fn group_items(&self, gid: &str) -> Vec<ImageItem> {
        self.groups
            .get(gid)
            .into_iter()
            .flatten()
            .filter_map(|id| self.items.iter().find(|it| it.id == *id).cloned())
            .collect()
    }

    fn big_group_items(&self, bg: &BigGroupData) -> Vec<ImageItem> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for gid in &bg.group_ids {
            for item in self.group_items(gid) {
                if seen.insert(item.id) {
                    out.push(item);
                }
            }
        }
        out
    }

    fn big_group_for_group(&self, gid: &str) -> Option<&BigGroupData> {
        self.big_groups
            .iter()
            .find(|bg| bg.group_ids.iter().any(|id| id == gid))
    }

    fn common_group(&self) -> Option<String> {
        let mut ids = self.selection.iter();
        let gid = self.group_for_item(*ids.next()?)?;
        if ids.all(|id| self.group_for_item(*id).as_deref() == Some(&gid)) {
            Some(gid)
        } else {
            None
        }
    }

    fn group_selection(&mut self, prefs: &mut Preferences, shared: &mut UiState) {
        if self.selection.len() < 2 {
            shared.error("请至少选中 2 张图片再分组");
            return;
        }
        make_group(
            &mut self.groups,
            &self.selection,
            format!("g-{}", uuid::Uuid::new_v4()),
        );
        self.prune_and_persist_groups(prefs, shared);
        shared.toast(format!("已分组（{} 张）", self.selection.len()));
    }

    fn ungroup_selection(&mut self, prefs: &mut Preferences, shared: &mut UiState) {
        let Some(gid) = self.common_group() else {
            shared.error("请先选中同一个组的成员");
            return;
        };
        self.groups.remove(&gid);
        self.prune_and_persist_groups(prefs, shared);
        shared.toast("已解散分组");
    }

    fn prune_and_persist_groups(&mut self, prefs: &mut Preferences, shared: &mut UiState) {
        // 当前夹以外的组也必须保留；删除图片时再通过全局有效 id 清理。
        self.groups.retain(|_, ids| !ids.is_empty());
        prune_big_groups(&mut self.big_groups, &self.groups);
        if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
            shared.error(format!("保存分组失败：{e}"));
        }
        self.persist_big_groups(prefs, shared);
    }

    fn align_selection(&mut self, store: &Store, shared: &mut UiState, alignment: Alignment) {
        if self.selection.len() < 2 {
            shared.error("请至少选中 2 张图片再对齐");
            return;
        }
        align_items(&mut self.items, &self.selection, alignment);
        let ids: Vec<i64> = self.selection.iter().copied().collect();
        for id in ids {
            self.save_item(id, store, shared);
        }
    }

    fn arrange_selection(&mut self, store: &Store, shared: &mut UiState, vertical: bool) {
        if self.selection.len() < 2 {
            shared.error("请至少选中 2 张图片再整理");
            return;
        }
        if self
            .selection
            .iter()
            .filter_map(|id| self.group_for_item(*id))
            .any(|gid| self.big_group_for_group(&gid).is_some())
        {
            shared.error("大组内的图片由容器排列，请先拖出大组");
            return;
        }
        arrange_items(&mut self.items, &self.selection, vertical);
        let ids: Vec<i64> = self.selection.iter().copied().collect();
        for id in ids {
            self.save_item(id, store, shared);
        }
    }

    fn activate_folder(
        &mut self,
        id: i64,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if self.active == Some(id) {
            return;
        }
        self.save_view(store, shared);
        self.save_note(prefs, shared);
        self.active = Some(id);
        prefs.set_i64(ACTIVE_FOLDER_KEY, id);
        match store.image_items(id) {
            Ok(items) => {
                self.z_top = items.iter().map(|it| it.z).max().unwrap_or(100).max(100);
                self.items = items;
            }
            Err(e) => {
                self.items.clear();
                shared.error(format!("加载图片失败：{e}"));
            }
        }
        if let Some(folder) = self.folders.iter().find(|f| f.id == id) {
            self.pan = Vec2::new(folder.pan_x as f32, folder.pan_y as f32);
            self.zoom = sanitize_zoom(folder.zoom as f32);
        }
        self.big_groups = self
            .big_group_map
            .get(&id.to_string())
            .cloned()
            .unwrap_or_default();
        prune_big_groups(&mut self.big_groups, &self.groups);
        self.selection.clear();
        self.card_drag = None;
        self.big_drag = None;
        self.title_edit = None;
        self.textures.clear();
        self.image_bytes.clear();
        self.failed_images.clear();
        self.note_folder = Some(id);
        let (note_text, note_rich) = self
            .notes
            .get(&id.to_string())
            .map(|s| note_from_storage(s))
            .unwrap_or_default();
        self.note_text = note_text;
        self.note_rich = note_rich;
        self.note_selection = None;
        self.slide = None;
        self.reload_folders_with_prefs(store, prefs, shared);
    }

    fn commit_folder_rename(&mut self, store: &Store, shared: &mut UiState, id: i64) {
        let name: String = self.folder_rename_text.trim().chars().take(30).collect();
        if name.is_empty() {
            shared.error("图片夹名称不能为空");
            return;
        }
        match db::rename_image_folder(&store.conn, id, &name) {
            Ok(()) => {
                if let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) {
                    folder.name = name;
                }
                self.folder_rename = None;
            }
            Err(e) => shared.error(format!("重命名失败：{e}")),
        }
    }

    fn commit_title(&mut self, store: &Store, shared: &mut UiState, id: i64) {
        let title: String = self.title_text.trim().chars().take(60).collect();
        if let Some(item) = self.items.iter_mut().find(|it| it.id == id) {
            item.title = title;
        }
        self.save_item(id, store, shared);
        self.title_edit = None;
    }

    fn move_folder(
        &mut self,
        id: i64,
        direction: i32,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let mut ids: Vec<i64> = self.folders.iter().map(|f| f.id).collect();
        let Some(index) = ids.iter().position(|v| *v == id) else {
            return;
        };
        let target = index as i32 + direction;
        if target < 0 || target >= ids.len() as i32 {
            return;
        }
        ids.swap(index, target as usize);
        let order: BTreeMap<String, i64> = ids
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id.to_string(), i as i64))
            .collect();
        if let Err(e) = prefs.set_json(FOLDER_ORDER_KEY, &order) {
            shared.error(format!("保存图片夹顺序失败：{e}"));
        }
        sort_folders(&mut self.folders, prefs);
    }

    fn save_view(&mut self, store: &Store, shared: &mut UiState) {
        let Some(id) = self.active else {
            return;
        };
        self.zoom = sanitize_zoom(self.zoom);
        if let Err(e) = db::update_image_folder_view(
            &store.conn,
            id,
            self.pan.x as f64,
            self.pan.y as f64,
            self.zoom as f64,
        ) {
            shared.error(format!("保存画布视图失败：{e}"));
        }
        if let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) {
            folder.pan_x = self.pan.x as f64;
            folder.pan_y = self.pan.y as f64;
            folder.zoom = self.zoom as f64;
        }
    }

    fn zoom_by(&mut self, store: &Store, shared: &mut UiState, factor: f32) {
        let origin = Pos2::ZERO;
        let pointer = origin + self.viewport * 0.5;
        widgets::zoom_at(&mut self.pan, &mut self.zoom, pointer, origin, factor);
        self.save_view(store, shared);
    }

    fn fit_view(&mut self, store: &Store, shared: &mut UiState) {
        let mut bounds = item_bounds(&self.items);
        for bg in &self.big_groups {
            let r = WorldRect {
                x: bg.x as f64,
                y: bg.y as f64,
                w: bg.w as f64,
                h: bg.h as f64,
            };
            bounds = Some(match bounds {
                Some(old) => union_rect(old, r),
                None => r,
            });
        }
        let converted = bounds.map(|r| layout::Rect {
            x: r.x as f32,
            y: r.y as f32,
            w: r.w as f32,
            h: r.h as f32,
        });
        let (x, y, zoom) = layout::fit_view(converted, (self.viewport.x, self.viewport.y));
        self.pan = Vec2::new(x, y);
        self.zoom = sanitize_zoom(zoom);
        self.save_view(store, shared);
    }

    fn create_big_group(&mut self, store: &Store, prefs: &mut Preferences, shared: &mut UiState) {
        if self.active.is_none() {
            shared.error("请先新建或选择一个图片夹");
            return;
        }
        let cx = (self.viewport.x * 0.5 - self.pan.x) / self.zoom;
        let cy = (self.viewport.y * 0.5 - self.pan.y) / self.zoom;
        let w = (self.viewport.x / self.zoom - 80.0).clamp(340.0, 560.0);
        self.big_groups.push(BigGroupData {
            id: format!("bg-{}", uuid::Uuid::new_v4()),
            name: format!("大组 {}", self.big_groups.len() + 1),
            x: cx - w * 0.5,
            y: cy - 150.0,
            w,
            h: 300.0,
            group_ids: Vec::new(),
            columns: 3,
            auto_height: true,
        });
        self.persist_big_groups(prefs, shared);
        self.save_view(store, shared);
        shared.toast("已创建大组：把已分组的图片整组拖入，双击即可放映");
    }

    fn commit_big_rename(&mut self, prefs: &mut Preferences, shared: &mut UiState, id: &str) {
        let name: String = self.big_rename_text.trim().chars().take(40).collect();
        if name.is_empty() {
            shared.error("大组名称不能为空");
            return;
        }
        if let Some(bg) = self.big_groups.iter_mut().find(|bg| bg.id == id) {
            bg.name = name;
        }
        self.big_rename = None;
        self.persist_big_groups(prefs, shared);
    }

    fn cycle_big_columns(
        &mut self,
        id: &str,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if let Some(bg) = self.big_groups.iter_mut().find(|bg| bg.id == id) {
            let values = [0, 2, 3, 4, 5, 6];
            let index = values.iter().position(|v| *v == bg.columns).unwrap_or(2);
            bg.columns = values[(index + 1) % values.len()];
        }
        self.layout_big_group(id, store, prefs, shared);
    }

    fn layout_big_group(
        &mut self,
        id: &str,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(mut bg) = self.big_groups.iter().find(|bg| bg.id == id).cloned() else {
            return;
        };
        let affected: HashSet<i64> = self
            .big_group_items(&bg)
            .into_iter()
            .map(|it| it.id)
            .collect();
        layout_big_group_data(&mut bg, &mut self.items, &self.groups);
        if let Some(current) = self.big_groups.iter_mut().find(|bg| bg.id == id) {
            *current = bg;
        }
        for item_id in affected {
            self.save_item(item_id, store, shared);
        }
        self.persist_big_groups(prefs, shared);
    }

    fn add_groups_to_big(
        &mut self,
        target: &str,
        gids: &HashSet<String>,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let mut touched = Vec::new();
        for bg in &mut self.big_groups {
            if bg.id != target {
                let before = bg.group_ids.len();
                bg.group_ids.retain(|gid| !gids.contains(gid));
                if before != bg.group_ids.len() {
                    touched.push(bg.id.clone());
                }
            }
        }
        if let Some(bg) = self.big_groups.iter_mut().find(|bg| bg.id == target) {
            for gid in gids {
                if !bg.group_ids.contains(gid) {
                    bg.group_ids.push(gid.clone());
                }
            }
        }
        for id in touched {
            self.layout_big_group(&id, store, prefs, shared);
        }
        self.layout_big_group(target, store, prefs, shared);
        shared.toast("已关联普通分组到大组");
    }

    fn remove_groups_from_big(
        &mut self,
        gids: &HashSet<String>,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let touched: Vec<String> = self
            .big_groups
            .iter_mut()
            .filter_map(|bg| {
                let before = bg.group_ids.len();
                bg.group_ids.retain(|gid| !gids.contains(gid));
                (before != bg.group_ids.len()).then(|| bg.id.clone())
            })
            .collect();
        for id in touched {
            self.layout_big_group(&id, store, prefs, shared);
        }
    }

    fn focus_big_group(&mut self, id: &str, step: i32, store: &Store, shared: &mut UiState) {
        let Some(bg) = self.big_groups.iter().find(|bg| bg.id == id).cloned() else {
            return;
        };
        let valid: Vec<String> = bg
            .group_ids
            .iter()
            .filter(|gid| !self.group_items(gid).is_empty())
            .cloned()
            .collect();
        if valid.is_empty() {
            shared.error("这个大组里还没有分组");
            return;
        }
        let current = self.big_view_indices.get(id).copied();
        let next = match current {
            Some(index) => (index as i32 + step).rem_euclid(valid.len() as i32) as usize,
            None if step < 0 => valid.len() - 1,
            None => 0,
        };
        self.big_view_indices.insert(id.to_string(), next);
        let members = self.group_items(&valid[next]);
        if let Some(bounds) = item_bounds(&members) {
            let fit = ((self.viewport.x - 120.0) / bounds.w.max(1.0) as f32)
                .min((self.viewport.y - 120.0) / bounds.h.max(1.0) as f32)
                .clamp(0.2, 2.0);
            self.zoom = self.zoom.min(fit);
            self.pan = Vec2::new(
                self.viewport.x * 0.5 - (bounds.x as f32 + bounds.w as f32 * 0.5) * self.zoom,
                self.viewport.y * 0.5 - (bounds.y as f32 + bounds.h as f32 * 0.5) * self.zoom,
            );
            self.save_view(store, shared);
            shared.toast(format!(
                "组 {} / {} · {} 张",
                next + 1,
                valid.len(),
                members.len()
            ));
        }
    }

    fn persist_big_groups(&mut self, prefs: &mut Preferences, shared: &mut UiState) {
        let Some(active) = self.active else {
            return;
        };
        self.big_group_map
            .insert(active.to_string(), self.big_groups.clone());
        if let Err(e) = prefs.set_json(BIG_GROUPS_KEY, &self.big_group_map) {
            shared.error(format!("保存大组失败：{e}"));
        }
    }

    fn open_slideshow(&mut self, gid: &str, shared: &mut UiState) {
        let mut items = self.group_items(gid);
        if items.is_empty() {
            shared.error("这个组里没有可放映的图片");
            return;
        }
        items.sort_by(|a, b| {
            a.y.partial_cmp(&b.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
        });
        let chain = self
            .big_group_for_group(gid)
            .map(|bg| {
                bg.group_ids
                    .iter()
                    .filter(|id| !self.group_items(id).is_empty())
                    .cloned()
                    .collect()
            })
            .unwrap_or_else(|| vec![gid.to_string()]);
        let group_pos = chain.iter().position(|id| id == gid).unwrap_or(0);
        self.slide = Some(SlideState {
            chain,
            group_pos,
            items,
            index: 0,
            zoom: 1.0,
            pan: Vec2::ZERO,
        });
    }

    fn slideshow(&mut self, ui: &egui::Ui, store: &Store, shared: &mut UiState) {
        let Some(mut slide) = self.slide.take() else {
            return;
        };
        if slide.items.is_empty() {
            return;
        }
        let mut close = false;
        let mut group_step = 0;
        let key = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::N),
                i.key_pressed(egui::Key::PageUp),
                i.key_pressed(egui::Key::PageDown),
            )
        });
        if key.0 {
            slide.index = slide.index.saturating_sub(1);
            slide.zoom = 1.0;
            slide.pan = Vec2::ZERO;
        }
        if key.1 {
            slide.index = (slide.index + 1).min(slide.items.len() - 1);
            slide.zoom = 1.0;
            slide.pan = Vec2::ZERO;
        }
        if key.2 {
            close = true;
        }
        if key.3 || key.5 {
            group_step = 1;
        }
        if key.4 {
            group_step = -1;
        }
        let screen = ui.ctx().screen_rect();
        egui::Area::new(Id::new("image-slideshow"))
            .fixed_pos(screen.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_black_alpha(235))
                    .show(ui, |ui| {
                        ui.set_min_size(screen.size());
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.heading(format!(
                                "组 {} / {} · 图片 {} / {}",
                                slide.group_pos + 1,
                                slide.chain.len(),
                                slide.index + 1,
                                slide.items.len()
                            ));
                            if ui
                                .add_enabled(slide.index > 0, egui::Button::new("上一张"))
                                .clicked()
                            {
                                slide.index -= 1;
                                slide.zoom = 1.0;
                                slide.pan = Vec2::ZERO;
                            }
                            if ui
                                .add_enabled(
                                    slide.index + 1 < slide.items.len(),
                                    egui::Button::new("下一张"),
                                )
                                .clicked()
                            {
                                slide.index += 1;
                                slide.zoom = 1.0;
                                slide.pan = Vec2::ZERO;
                            }
                            if ui
                                .add_enabled(slide.chain.len() > 1, egui::Button::new("上一组"))
                                .clicked()
                            {
                                group_step = -1;
                            }
                            if ui
                                .add_enabled(slide.chain.len() > 1, egui::Button::new("下一组"))
                                .clicked()
                            {
                                group_step = 1;
                            }
                            if ui.button("−").clicked() {
                                slide.zoom = (slide.zoom / 1.2).max(1.0);
                            }
                            ui.label(format!("{:.0}%", slide.zoom * 100.0));
                            if ui.button("+").clicked() {
                                slide.zoom = (slide.zoom * 1.2).min(8.0);
                            }
                            if ui.button("复位").clicked() {
                                slide.zoom = 1.0;
                                slide.pan = Vec2::ZERO;
                            }
                            if ui.button("关闭").clicked() {
                                close = true;
                            }
                        });
                        ui.separator();
                        let stage = egui::Rect::from_min_size(
                            ui.cursor().min + Vec2::new(10.0, 4.0),
                            Vec2::new(screen.width() - 20.0, screen.height() - 130.0),
                        );
                        ui.allocate_rect(stage, Sense::hover());
                        let item = slide.items[slide.index].clone();
                        if let Some(texture) = self.texture_for(ui, &item, shared) {
                            let available = stage.size() * 0.92;
                            let size = texture.size_vec2();
                            let scale = (available.x / size.x).min(available.y / size.y).min(1.0);
                            let base = size * scale.max(0.01);
                            let image_rect = egui::Rect::from_center_size(
                                stage.center() + slide.pan,
                                base * slide.zoom,
                            );
                            ui.painter().image(
                                texture.id(),
                                image_rect,
                                egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            let response =
                                ui.interact(image_rect, Id::new("slide-image"), Sense::drag());
                            if response.dragged() && slide.zoom > 1.0 {
                                slide.pan += response.drag_delta();
                            }
                            if stage
                                .contains(ui.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO))
                            {
                                let scroll = ui.input(|i| i.raw_scroll_delta.y);
                                if scroll.abs() > 0.01 {
                                    let old = slide.zoom;
                                    let new = (old * (scroll * 0.0015).exp()).clamp(1.0, 8.0);
                                    let pointer = ui
                                        .input(|i| i.pointer.hover_pos())
                                        .unwrap_or(stage.center());
                                    let rel = pointer - stage.center();
                                    slide.pan = rel - (rel - slide.pan) * (new / old);
                                    slide.zoom = new;
                                }
                            }
                            let max_pan = base * (slide.zoom - 1.0).max(0.0) * 0.5;
                            slide.pan.x = slide.pan.x.clamp(-max_pan.x, max_pan.x);
                            slide.pan.y = slide.pan.y.clamp(-max_pan.y, max_pan.y);
                            if slide.zoom <= 1.0 {
                                slide.pan = Vec2::ZERO;
                            }
                        }
                        ui.painter().text(
                            Pos2::new(screen.center().x, screen.bottom() - 24.0),
                            Align2::CENTER_CENTER,
                            item.title,
                            FontId::proportional(16.0),
                            Color32::WHITE,
                        );
                    });
            });
        self.slide = (!close).then_some(slide);
        if group_step != 0 && !close {
            self.step_slide_group(group_step);
        }
        let _ = store;
    }

    fn step_slide_group(&mut self, step: i32) {
        let Some(slide) = &self.slide else {
            return;
        };
        if slide.chain.is_empty() {
            return;
        }
        let group_pos =
            (slide.group_pos as i32 + step).rem_euclid(slide.chain.len() as i32) as usize;
        let gid = slide.chain[group_pos].clone();
        let mut items = self.group_items(&gid);
        items.sort_by(|a, b| {
            a.y.partial_cmp(&b.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
        });
        if let Some(slide) = &mut self.slide {
            slide.group_pos = group_pos;
            slide.items = items;
            slide.index = 0;
            slide.zoom = 1.0;
            slide.pan = Vec2::ZERO;
        }
    }

    fn note_window(&mut self, ui: &egui::Ui, prefs: &mut Preferences, shared: &mut UiState) {
        if !self.notes_open {
            self.note_expanded = false;
            return;
        }
        let mut open = true;
        let expanded = self.note_expanded;
        let screen = ui.ctx().screen_rect();
        let size = if expanded {
            Vec2::new(
                (screen.width() - 48.0).max(320.0),
                (screen.height() - 48.0).max(240.0),
            )
        } else {
            Vec2::new(430.0, 300.0)
        };
        egui::Window::new("图片夹笔记")
            .id(Id::new(("image-note-window", expanded)))
            .open(&mut open)
            .default_size(size)
            .show(ui.ctx(), |ui| {
                ui.label(
                    self.active
                        .and_then(|id| self.folders.iter().find(|f| f.id == id))
                        .map(|f| f.name.as_str())
                        .unwrap_or("未选择图片夹"),
                );
                let mut action = None;
                ui.horizontal_wrapped(|ui| {
                    for (label, format) in [
                        ("加粗", NoteFormat::Bold),
                        ("斜体", NoteFormat::Italic),
                        ("下划线", NoteFormat::Underline),
                        ("无序列表", NoteFormat::UnorderedList),
                        ("有序列表", NoteFormat::OrderedList),
                        ("清除格式", NoteFormat::Clear),
                    ] {
                        if ui
                            .add_enabled(self.active.is_some(), egui::Button::new(label))
                            .clicked()
                        {
                            action = Some(format);
                        }
                    }
                    ui.separator();
                    let label = if expanded {
                        "还原笔记面板大小"
                    } else {
                        "放大编辑笔记"
                    };
                    if ui.button(label).clicked() {
                        self.note_expanded = !expanded;
                    }
                });
                let mut restored_selection = None;
                if let Some(format) = action {
                    let (text, selection, rich) =
                        apply_note_format(&self.note_text, self.note_selection.clone(), format);
                    self.note_text = text;
                    self.note_rich = rich;
                    self.note_selection = Some(selection.clone());
                    restored_selection = Some(selection);
                    self.save_note(prefs, shared);
                }
                ui.label(
                    RichText::new("以受控 HTML 标记编辑；选择文字后应用格式，未选择时作用于全文")
                        .weak()
                        .small(),
                );
                let rows = if expanded { 24 } else { 14 };
                let output = ui
                    .add_enabled_ui(self.active.is_some(), |ui| {
                        egui::TextEdit::multiline(&mut self.note_text)
                            .desired_rows(rows)
                            .desired_width(f32::INFINITY)
                            .show(ui)
                    })
                    .inner;
                if output.response.changed() {
                    self.save_note(prefs, shared);
                }
                if let Some(range) = restored_selection {
                    output.response.request_focus();
                    let mut state = output.state;
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(range.start),
                            egui::text::CCursor::new(range.end),
                        )));
                    state.store(ui.ctx(), output.response.id);
                } else if output.response.has_focus() {
                    self.note_selection = output
                        .cursor_range
                        .map(|range| range.as_sorted_char_range());
                }
                ui.label(
                    RichText::new("按图片夹自动保存为兼容旧版的 glassCanvas.imageNotes HTML")
                        .weak()
                        .small(),
                );
            });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.note_expanded {
                self.note_expanded = false;
            } else {
                open = false;
            }
        }
        if !open {
            self.save_note(prefs, shared);
            self.notes_open = false;
            self.note_expanded = false;
        }
    }

    fn save_note(&mut self, prefs: &mut Preferences, shared: &mut UiState) {
        if self.note_folder != self.active {
            self.note_folder = self.active;
            let (text, rich) = self
                .active
                .and_then(|id| self.notes.get(&id.to_string()))
                .map(|s| note_from_storage(s))
                .unwrap_or_default();
            self.note_text = text;
            self.note_rich = rich;
            self.note_selection = None;
        }
        let Some(id) = self.note_folder else {
            return;
        };
        let mut value = note_to_storage(&self.note_text, self.note_rich);
        if self.note_rich && legacy_note_to_text(&value).is_empty() {
            value.clear();
        }
        update_note(&mut self.notes, id, &value);
        if let Err(e) = prefs.set_json(NOTES_KEY, &self.notes) {
            shared.error(format!("保存图片夹笔记失败：{e}"));
        }
    }

    fn handle_shortcuts(
        &mut self,
        ui: &egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if self.slide.is_some() || ui.ctx().wants_keyboard_input() {
            return;
        }
        let input = ui.input(|i| {
            (
                i.modifiers,
                i.key_pressed(egui::Key::C),
                i.key_pressed(egui::Key::X),
                i.key_pressed(egui::Key::V),
                i.key_pressed(egui::Key::M),
                i.key_pressed(egui::Key::Z),
                i.key_pressed(egui::Key::G),
                i.key_pressed(egui::Key::U),
                i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
            )
        });
        let modifiers = input.0;
        if modifiers.command && modifiers.shift && input.1 && !self.selection.is_empty() {
            self.copy_selection(store, shared, CopyKind::ImageOnly);
        } else if modifiers.command && input.1 && !self.selection.is_empty() {
            self.copy_selection(store, shared, CopyKind::Copy);
        } else if modifiers.command && input.2 && !self.selection.is_empty() {
            self.copy_selection(store, shared, CopyKind::Cut);
        } else if modifiers.command && input.3 {
            self.paste(store, prefs, shared);
        } else if modifiers.command && input.4 && self.selection.len() >= 2 {
            self.pending_confirm = Some(ConfirmAction::Combine);
        } else if modifiers.command && input.5 && self.selection.len() == 1 {
            self.pending_confirm = Some(ConfirmAction::Uncombine(
                *self.selection.iter().next().unwrap(),
            ));
        } else if modifiers.command && modifiers.shift && input.6 {
            self.group_selection(prefs, shared);
        } else if modifiers.command && modifiers.shift && input.7 {
            self.ungroup_selection(prefs, shared);
        } else if input.8 && !self.selection.is_empty() {
            self.pending_confirm = Some(ConfirmAction::DeleteItems(
                self.selection.iter().copied().collect(),
            ));
        }
    }

    fn upload_dialog(&mut self, store: &mut Store, prefs: &mut Preferences, shared: &mut UiState) {
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("图片", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
            .pick_files()
        else {
            return;
        };
        let files = paths
            .into_iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("图片.png")
                    .to_string();
                let title = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("图片")
                    .to_string();
                fs::read(&path)
                    .map(|bytes| (name, title, bytes))
                    .map_err(|e| format!("读取 {} 失败：{e}", path.display()))
            })
            .collect::<Vec<_>>();
        for file in files {
            match file {
                Ok((name, title, bytes)) => {
                    self.import_one(store, prefs, shared, &name, &title, bytes)
                }
                Err(e) => shared.error(e),
            }
        }
        self.reload_folders_with_prefs(store, prefs, shared);
    }

    fn import_dropped(
        &mut self,
        files: Vec<egui::DroppedFile>,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        for file in files {
            let result = if let Some(path) = file.path {
                let bytes = fs::read(&path).map_err(|e| e.to_string());
                bytes.map(|data| {
                    (
                        file.name,
                        path.file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("图片")
                            .to_string(),
                        data,
                    )
                })
            } else if let Some(bytes) = file.bytes {
                (Ok(bytes.to_vec())).map(|data| {
                    (
                        if file.name.is_empty() {
                            "拖入图片.png".to_string()
                        } else {
                            file.name
                        },
                        "拖入图片".to_string(),
                        data,
                    )
                })
            } else {
                continue;
            };
            match result {
                Ok((name, title, bytes)) => {
                    self.import_one(store, prefs, shared, &name, &title, bytes)
                }
                Err(e) => shared.error(format!("读取拖入文件失败：{e}")),
            }
        }
        self.reload_folders_with_prefs(store, prefs, shared);
    }

    fn import_one(
        &mut self,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
        name: &str,
        title: &str,
        bytes: Vec<u8>,
    ) {
        if bytes.is_empty() {
            shared.error("上传失败：图片为空");
            return;
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            shared.error(format!("上传失败：{} 超过 30MB", name));
            return;
        }
        let image = match image::load_from_memory(&bytes) {
            Ok(image) => image.to_rgba8(),
            Err(e) => {
                shared.error(format!("无法解码图片 {name}：{e}"));
                return;
            }
        };
        if self.active.is_none() {
            match db::create_image_folder(
                &store.conn,
                &format!("图片夹 {}", self.folders.len() + 1),
            ) {
                Ok(folder) => {
                    let id = folder.id;
                    self.folders.push(folder);
                    self.activate_folder(id, store, prefs, shared);
                }
                Err(e) => {
                    shared.error(format!("自动创建图片夹失败：{e}"));
                    return;
                }
            }
        }
        let Some(folder_id) = self.active else {
            return;
        };
        let file_name = store::unique_image_name(name);
        match db::save_image(
            &store.conn,
            &store.data_dir,
            folder_id,
            &file_name,
            title,
            &bytes,
        ) {
            Ok(mut item) => {
                let (w, h) = display_dimensions(image.width(), image.height());
                let index = self.items.len() as f64;
                item.x = (self.viewport.x * 0.5 - self.pan.x) as f64 / self.zoom as f64 - w * 0.5
                    + index % 8.0 * 20.0;
                item.y = (self.viewport.y * 0.5 - self.pan.y) as f64 / self.zoom as f64 - h * 0.5
                    + index % 8.0 * 20.0;
                item.width = w;
                item.height = h;
                self.z_top += 1;
                item.z = self.z_top;
                let id = item.id;
                self.items.push(item);
                self.save_item(id, store, shared);
                self.selection.clear();
                self.selection.insert(id);
            }
            Err(e) => shared.error(format!("保存图片失败：{e}")),
        }
    }

    fn paste(&mut self, store: &mut Store, prefs: &mut Preferences, shared: &mut UiState) {
        if let Some(bytes) = widgets::clipboard_image() {
            let is_internal = shared
                .shared_clip
                .items
                .first()
                .is_some_and(|item| same_decoded_image(&bytes, &item.bytes));
            if is_internal {
                self.paste_shared(store, prefs, shared);
            } else {
                self.import_one(store, prefs, shared, "clipboard.png", "剪贴板图片", bytes);
                self.reload_folders_with_prefs(store, prefs, shared);
            }
        } else {
            self.paste_shared(store, prefs, shared);
        }
    }

    fn paste_shared(&mut self, store: &mut Store, prefs: &mut Preferences, shared: &mut UiState) {
        if self.active.is_none() {
            shared.error("请先打开一个图片夹再粘贴");
            return;
        }
        let clip = shared.shared_clip.clone();
        if clip.items.is_empty() {
            shared.error("图片剪贴板为空");
            return;
        }
        let folder_id = self.active.unwrap();
        let mut created = Vec::new();
        let mut sources = Vec::new();
        for (index, source) in clip.items.iter().enumerate() {
            let name = store::unique_image_name(&source.file_name);
            match db::save_image(
                &store.conn,
                &store.data_dir,
                folder_id,
                &name,
                &source.title,
                &source.bytes,
            ) {
                Ok(mut item) => {
                    let (w, h) = image::load_from_memory(&source.bytes)
                        .ok()
                        .map(|im| display_dimensions(im.width(), im.height()))
                        .unwrap_or((DEFAULT_CARD_SIZE, DEFAULT_CARD_SIZE));
                    item.width = w;
                    item.height = h;
                    item.x = (self.viewport.x * 0.5 - self.pan.x) as f64 / self.zoom as f64
                        - w * 0.5
                        + index as f64 * 24.0;
                    item.y = (self.viewport.y * 0.5 - self.pan.y) as f64 / self.zoom as f64
                        - h * 0.5
                        + index as f64 * 24.0;
                    self.z_top += 1;
                    item.z = self.z_top;
                    let id = item.id;
                    self.items.push(item);
                    self.save_item(id, store, shared);
                    created.push(id);
                    if let Some(source) = source.source {
                        sources.push(source);
                    }
                }
                Err(e) => {
                    for id in created {
                        let _ = store.delete_image_item(id);
                        self.items.retain(|it| it.id != id);
                    }
                    shared.error(format!("粘贴失败，已回滚本次新图片：{e}"));
                    return;
                }
            }
        }
        if clip.cut {
            let mut failed = Vec::new();
            for (_, id) in sources {
                if let Err(e) = store.delete_image_item(id) {
                    if e != "图片不存在" {
                        failed.push(e);
                    }
                }
                self.items.retain(|it| it.id != id);
            }
            shared.shared_clip = ImageClipboard::default();
            if !failed.is_empty() {
                shared.error(format!(
                    "图片已粘贴，但部分剪切来源回收失败：{}",
                    failed.join("；")
                ));
            }
            self.cleanup_after_deletions(store, prefs, shared);
        }
        self.selection = created.iter().copied().collect();
        self.reload_folders_with_prefs(store, prefs, shared);
        shared.toast(format!("已粘贴 {} 张图片", created.len()));
    }

    fn copy_selection(&mut self, store: &Store, shared: &mut UiState, kind: CopyKind) {
        let Some(folder_id) = self.active else {
            shared.error("请先打开图片夹");
            return;
        };
        let mut selected: Vec<ImageItem> = self
            .items
            .iter()
            .filter(|it| self.selection.contains(&it.id))
            .cloned()
            .collect();
        selected.sort_by_key(|it| it.id);
        let mut images = Vec::new();
        for item in selected {
            match db::read_image_file(&store.data_dir, folder_id, &item.file_path) {
                Ok(bytes) => images.push(SharedImage {
                    file_name: item.file_name,
                    title: if kind == CopyKind::ImageOnly {
                        String::new()
                    } else {
                        item.title
                    },
                    bytes,
                    source: (kind == CopyKind::Cut).then_some((folder_id, item.id)),
                }),
                Err(e) => {
                    shared.error(format!("复制失败：{e}"));
                    return;
                }
            }
        }
        if images.is_empty() {
            shared.error("没有可复制的图片");
            return;
        }
        let count = images.len();
        let system_result = widgets::set_clipboard_image(&images[0].bytes);
        shared.shared_clip = ImageClipboard {
            items: images,
            cut: kind == CopyKind::Cut,
        };
        if let Err(e) = system_result {
            shared.error(format!("已写入应用内剪贴板，但系统剪贴板不可用：{e}"));
        } else {
            shared.toast(match kind {
                CopyKind::Copy => format!("已复制 {count} 张（含标题）"),
                CopyKind::ImageOnly => format!("已仅复制 {count} 张图片"),
                CopyKind::Cut => format!("已剪切 {count} 张，粘贴后删除来源"),
            });
        }
    }

    fn confirm(
        &mut self,
        ui: &egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(action) = self.pending_confirm.clone() else {
            return;
        };
        let (title, message, danger) = match &action {
            ConfirmAction::DeleteFolder(id) => ("删除图片夹", format!("确定删除「{}」？其中所有图片和文件都会被删除，且不可恢复。", self.folders.iter().find(|f| f.id == *id).map(|f| f.name.as_str()).unwrap_or("图片夹")), true),
            ConfirmAction::DeleteItems(ids) => ("删除图片", format!("确定删除选中的 {} 张图片？删除后不可恢复。", ids.len()), true),
            ConfirmAction::DeleteBigGroup(id) => ("删除大组", format!("确定删除「{}」容器？普通图片会保留，但分组关联和容器布局将丢失。", self.big_groups.iter().find(|bg| bg.id == *id).map(|bg| bg.name.as_str()).unwrap_or("大组")), true),
            ConfirmAction::Combine => ("组合图片", "将把选中图片合成 PNG 并删除原图。拆分快照会保存在数据目录中，可之后恢复。确定继续？".to_string(), false),
            ConfirmAction::Uncombine(_) => ("拆分组合图片", "将恢复快照中的原图并删除当前组合图。确定继续？".to_string(), false),
        };
        let mut open = true;
        let result = confirm_dialog(ui.ctx(), &mut open, title, &message, danger);
        if result == Some(false) || (!open && result.is_none()) {
            self.pending_confirm = None;
            return;
        }
        if result != Some(true) {
            return;
        }
        self.pending_confirm = None;
        match action {
            ConfirmAction::DeleteFolder(id) => self.delete_folder(id, store, prefs, shared),
            ConfirmAction::DeleteItems(ids) => self.delete_items(&ids, store, prefs, shared),
            ConfirmAction::DeleteBigGroup(id) => {
                self.big_groups.retain(|bg| bg.id != id);
                self.persist_big_groups(prefs, shared);
                shared.toast("已删除大组，图片保留");
            }
            ConfirmAction::Combine => self.combine_selected(store, prefs, shared),
            ConfirmAction::Uncombine(id) => self.uncombine(id, store, prefs, shared),
        }
    }

    fn delete_items(
        &mut self,
        ids: &[i64],
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let mut errors = Vec::new();
        for id in ids {
            if let Err(e) = store.delete_image_item(*id) {
                errors.push(e);
                continue;
            }
            if let Some(item) = self.items.iter().find(|it| it.id == *id) {
                self.textures
                    .remove(&format!("image-item-{}-{}", item.id, item.created_at));
            }
            remove_snapshot(&store.data_dir, *id);
            self.image_bytes.remove(id);
            self.items.retain(|it| it.id != *id);
            self.selection.remove(id);
        }
        self.cleanup_after_deletions(store, prefs, shared);
        self.reload_folders_with_prefs(store, prefs, shared);
        if !errors.is_empty() {
            shared.error(format!("部分图片删除失败：{}", errors.join("；")));
        } else {
            shared.toast("图片已删除");
        }
    }

    fn delete_folder(
        &mut self,
        id: i64,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let item_ids: HashSet<i64> = store
            .image_items(id)
            .unwrap_or_default()
            .into_iter()
            .map(|it| it.id)
            .collect();
        let result = store.delete_image_folder(id);
        for members in self.groups.values_mut() {
            members.retain(|item| !item_ids.contains(item));
        }
        self.groups.retain(|_, ids| !ids.is_empty());
        self.notes.remove(&id.to_string());
        self.big_group_map.remove(&id.to_string());
        cleanup_folder_snapshots(&store.data_dir, id);
        if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
            shared.error(format!("保存分组清理失败：{e}"));
        }
        if let Err(e) = prefs.set_json(NOTES_KEY, &self.notes) {
            shared.error(format!("保存笔记清理失败：{e}"));
        }
        if let Err(e) = prefs.set_json(BIG_GROUPS_KEY, &self.big_group_map) {
            shared.error(format!("保存大组清理失败：{e}"));
        }
        self.folders.retain(|f| f.id != id);
        if self.active == Some(id) {
            self.note_folder = None;
            self.note_text.clear();
            self.active = None;
            self.items.clear();
            self.big_groups.clear();
            self.textures.clear();
            self.image_bytes.clear();
            if let Some(next) = self.folders.first().map(|f| f.id) {
                self.activate_folder(next, store, prefs, shared);
            }
        }
        if self.active.is_none() {
            self.note_folder = None;
            self.note_text.clear();
            self.notes_open = false;
        }
        match result {
            Ok(()) => shared.toast("图片夹已删除"),
            Err(e) => shared.error(format!("图片夹记录已删除，但文件清理失败：{e}")),
        }
    }

    fn combine_selected(
        &mut self,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(folder_id) = self.active else {
            shared.error("请先选择图片夹");
            return;
        };
        let mut selected: Vec<ImageItem> = self
            .items
            .iter()
            .filter(|it| self.selection.contains(&it.id))
            .cloned()
            .collect();
        selected.sort_by_key(|it| (it.z, it.id));
        if selected.len() < 2 {
            shared.error("请至少选中 2 张图片");
            return;
        }
        let mut sources = Vec::new();
        for item in selected {
            match db::read_image_file(&store.data_dir, folder_id, &item.file_path) {
                Ok(bytes) => match image::load_from_memory(&bytes) {
                    Ok(image) => sources.push(ComposeSource {
                        item,
                        bytes,
                        image: image.to_rgba8(),
                    }),
                    Err(e) => {
                        shared.error(format!("组合失败，无法解码原图：{e}"));
                        return;
                    }
                },
                Err(e) => {
                    shared.error(format!("组合失败，无法读取原图：{e}"));
                    return;
                }
            }
        }
        let (png, width, height, min_x, min_y) = match compose_png(&sources) {
            Ok(value) => value,
            Err(e) => {
                shared.error(format!("组合失败：{e}"));
                return;
            }
        };
        let file_name = store::unique_image_name("combined.png");
        let mut combo = match db::save_image(
            &store.conn,
            &store.data_dir,
            folder_id,
            &file_name,
            "组合图片",
            &png,
        ) {
            Ok(item) => item,
            Err(e) => {
                shared.error(format!("保存组合图失败：{e}"));
                return;
            }
        };
        combo.x = min_x - ARRANGE_GAP;
        combo.y = min_y - ARRANGE_GAP;
        combo.width = width as f64;
        combo.height = height as f64;
        self.z_top += 1;
        combo.z = self.z_top;
        if let Err(e) = db::update_image_item(
            &store.conn,
            combo.id,
            combo.x,
            combo.y,
            combo.width,
            combo.height,
            &combo.title,
            combo.z,
        ) {
            let _ = store.delete_image_item(combo.id);
            shared.error(format!("保存组合图布局失败：{e}"));
            return;
        }
        if let Err(e) = write_snapshot(
            &store.data_dir,
            combo.id,
            folder_id,
            &combo.file_path,
            &sources,
        ) {
            let _ = store.delete_image_item(combo.id);
            shared.error(format!("组合已取消，无法保存拆分快照：{e}"));
            return;
        }
        let deleted: Vec<i64> = sources.iter().map(|s| s.item.id).collect();
        let mut removed = Vec::new();
        let mut errors = Vec::new();
        for id in &deleted {
            match store.delete_image_item(*id) {
                Ok(()) => {
                    removed.push(*id);
                    self.items.retain(|it| it.id != *id);
                    self.image_bytes.remove(id);
                }
                Err(e) => errors.push(format!("{id}: {e}")),
            }
        }
        for members in self.groups.values_mut() {
            members.retain(|id| !removed.contains(id));
        }
        self.groups.retain(|_, ids| !ids.is_empty());
        prune_big_groups(&mut self.big_groups, &self.groups);
        let id = combo.id;
        self.items.push(combo);
        self.selection.clear();
        self.selection.insert(id);
        if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
            shared.error(format!("保存分组失败：{e}"));
        }
        self.persist_big_groups(prefs, shared);
        self.reload_folders_with_prefs(store, prefs, shared);
        if errors.is_empty() {
            shared.toast(format!("已组合 {} 张图片，可通过“拆分”恢复", deleted.len()));
        } else {
            shared.error(format!(
                "组合图和快照已保存，但部分原图回收失败：{}",
                errors.join("；")
            ));
        }
    }

    fn uncombine(
        &mut self,
        combo_id: i64,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(combo) = self.items.iter().find(|it| it.id == combo_id).cloned() else {
            shared.error("组合图片不存在");
            return;
        };
        let snapshot = match read_snapshot(&store.data_dir, combo_id) {
            Ok(snapshot) => snapshot,
            Err(e) => {
                shared.error(format!("读取拆分快照失败：{e}"));
                return;
            }
        };
        if snapshot.folder_id != combo.folder_id {
            shared.error("快照与当前图片夹不一致，已取消拆分");
            return;
        }
        let mut restored = Vec::new();
        for source in &snapshot.sources {
            let bytes = match fs::read(snapshot_root(&store.data_dir).join(&source.data_path)) {
                Ok(bytes) => bytes,
                Err(e) => {
                    shared.error(format!("读取快照原图失败：{e}"));
                    self.rollback_items(store, restored);
                    return;
                }
            };
            let name = store::unique_image_name(&source.file_name);
            match db::save_image(
                &store.conn,
                &store.data_dir,
                combo.folder_id,
                &name,
                &source.title,
                &bytes,
            ) {
                Ok(mut item) => {
                    item.x = source.x;
                    item.y = source.y;
                    item.width = source.width;
                    item.height = source.height;
                    item.z = source.z;
                    if let Err(e) = db::update_image_item(
                        &store.conn,
                        item.id,
                        item.x,
                        item.y,
                        item.width,
                        item.height,
                        &item.title,
                        item.z,
                    ) {
                        let _ = store.delete_image_item(item.id);
                        shared.error(format!("恢复原图布局失败：{e}"));
                        self.rollback_items(store, restored);
                        return;
                    }
                    restored.push(item);
                }
                Err(e) => {
                    shared.error(format!("恢复原图失败：{e}"));
                    self.rollback_items(store, restored);
                    return;
                }
            }
        }
        if let Err(e) = store.delete_image_item(combo_id) {
            shared.error(format!("原图已恢复，但删除组合图失败：{e}"));
            self.items.extend(restored);
            return;
        }
        remove_snapshot(&store.data_dir, combo_id);
        self.items.retain(|it| it.id != combo_id);
        for members in self.groups.values_mut() {
            members.retain(|id| *id != combo_id);
        }
        self.groups.retain(|_, ids| !ids.is_empty());
        self.selection.clear();
        self.selection.extend(restored.iter().map(|it| it.id));
        self.items.extend(restored);
        self.cleanup_after_deletions(store, prefs, shared);
        self.reload_folders_with_prefs(store, prefs, shared);
        shared.toast("已按快照恢复原图");
    }

    fn rollback_items(&self, store: &Store, items: Vec<ImageItem>) {
        for item in items {
            let _ = store.delete_image_item(item.id);
        }
    }

    fn cleanup_after_deletions(
        &mut self,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let valid: HashSet<i64> = match all_image_ids_from_store(store) {
            Ok(ids) => ids,
            Err(e) => {
                shared.error(format!("清理分组时读取图片索引失败：{e}"));
                return;
            }
        };
        cleanup_groups(&mut self.groups, &valid);
        prune_big_groups(&mut self.big_groups, &self.groups);
        if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
            shared.error(format!("保存分组清理失败：{e}"));
        }
        self.persist_big_groups(prefs, shared);
    }

    fn reload_folders_with_prefs(
        &mut self,
        store: &Store,
        prefs: &Preferences,
        shared: &mut UiState,
    ) {
        match store.image_folders() {
            Ok(mut folders) => {
                sort_folders(&mut folders, prefs);
                self.folders = folders;
            }
            Err(e) => shared.error(format!("刷新图片夹失败：{e}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyKind {
    Copy,
    ImageOnly,
    Cut,
}

fn same_decoded_image(a: &[u8], b: &[u8]) -> bool {
    match (image::load_from_memory(a), image::load_from_memory(b)) {
        (Ok(a), Ok(b)) => {
            let a = a.to_rgba8();
            let b = b.to_rgba8();
            a.dimensions() == b.dimensions() && a.as_raw() == b.as_raw()
        }
        _ => false,
    }
}

fn sanitize_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(0.2, 3.0)
    } else {
        1.0
    }
}
fn item_width(item: &ImageItem) -> f64 {
    if item.width.is_finite() && item.width > 0.0 {
        item.width
    } else {
        DEFAULT_CARD_SIZE
    }
}
fn item_height(item: &ImageItem) -> f64 {
    if item.height.is_finite() && item.height > 0.0 {
        item.height
    } else {
        item_width(item)
    }
}

fn display_dimensions(width: u32, height: u32) -> (f64, f64) {
    let mut w = width.max(1) as f64;
    let mut h = height.max(1) as f64;
    if w.max(h) > 480.0 {
        let scale = 480.0 / w.max(h);
        w *= scale;
        h *= scale;
    }
    if w.min(h) < 160.0 {
        let scale = 160.0 / w.min(h);
        w *= scale;
        h *= scale;
    }
    (w.round().max(1.0), h.round().max(1.0))
}

fn contain_rect(rect: egui::Rect, size: [usize; 2]) -> egui::Rect {
    let w = size[0].max(1) as f32;
    let h = size[1].max(1) as f32;
    let scale = (rect.width() / w).min(rect.height() / h);
    egui::Rect::from_center_size(rect.center(), Vec2::new(w, h) * scale)
}

fn item_bounds(items: &[ImageItem]) -> Option<WorldRect> {
    let mut iter = items.iter();
    let first = iter.next()?;
    let mut min_x = first.x;
    let mut min_y = first.y;
    let mut max_x = first.x + item_width(first);
    let mut max_y = first.y + item_height(first) + CAPTION_H;
    for item in iter {
        min_x = min_x.min(item.x);
        min_y = min_y.min(item.y);
        max_x = max_x.max(item.x + item_width(item));
        max_y = max_y.max(item.y + item_height(item) + CAPTION_H);
    }
    Some(WorldRect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(1.0),
        h: (max_y - min_y).max(1.0),
    })
}

fn union_rect(a: WorldRect, b: WorldRect) -> WorldRect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let right = (a.x + a.w).max(b.x + b.w);
    let bottom = (a.y + a.h).max(b.y + b.h);
    WorldRect {
        x,
        y,
        w: right - x,
        h: bottom - y,
    }
}

fn align_items(items: &mut [ImageItem], selected: &HashSet<i64>, alignment: Alignment) {
    let selected_items: Vec<&ImageItem> = items
        .iter()
        .filter(|it| selected.contains(&it.id))
        .collect();
    if selected_items.len() < 2 {
        return;
    }
    let min_x = selected_items
        .iter()
        .map(|it| it.x)
        .fold(f64::INFINITY, f64::min);
    let max_x = selected_items
        .iter()
        .map(|it| it.x + item_width(it))
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = selected_items
        .iter()
        .map(|it| it.y)
        .fold(f64::INFINITY, f64::min);
    let max_y = selected_items
        .iter()
        .map(|it| it.y + item_height(it))
        .fold(f64::NEG_INFINITY, f64::max);
    let center_x = selected_items
        .iter()
        .map(|it| it.x + item_width(it) * 0.5)
        .sum::<f64>()
        / selected_items.len() as f64;
    let center_y = selected_items
        .iter()
        .map(|it| it.y + item_height(it) * 0.5)
        .sum::<f64>()
        / selected_items.len() as f64;
    for item in items.iter_mut().filter(|it| selected.contains(&it.id)) {
        match alignment {
            Alignment::Left => item.x = min_x,
            Alignment::Right => item.x = max_x - item_width(item),
            Alignment::Top => item.y = min_y,
            Alignment::Bottom => item.y = max_y - item_height(item),
            Alignment::CenterH => item.x = center_x - item_width(item) * 0.5,
            Alignment::CenterV => item.y = center_y - item_height(item) * 0.5,
        }
    }
}

fn reading_order(items: &[&ImageItem]) -> Vec<i64> {
    let mut values: Vec<&ImageItem> = items.to_vec();
    values.sort_by(|a, b| {
        if (a.y - b.y).abs() > 40.0 {
            a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal)
        }
    });
    values.into_iter().map(|it| it.id).collect()
}

fn arrange_items(items: &mut [ImageItem], selected: &HashSet<i64>, vertical: bool) {
    let selected_items: Vec<&ImageItem> = items
        .iter()
        .filter(|it| selected.contains(&it.id))
        .collect();
    if selected_items.len() < 2 {
        return;
    }
    let order = reading_order(&selected_items);
    let min_x = selected_items
        .iter()
        .map(|it| it.x)
        .fold(f64::INFINITY, f64::min)
        .round();
    let min_y = selected_items
        .iter()
        .map(|it| it.y)
        .fold(f64::INFINITY, f64::min)
        .round();
    let cell_w = selected_items
        .iter()
        .map(|it| item_width(it))
        .fold(0.0, f64::max);
    let cell_h = selected_items
        .iter()
        .map(|it| item_height(it) + CAPTION_H)
        .fold(0.0, f64::max);
    let columns = (order.len() as f64).sqrt().ceil() as usize;
    let mut y = min_y;
    for (index, id) in order.into_iter().enumerate() {
        if let Some(item) = items.iter_mut().find(|it| it.id == id) {
            if vertical {
                item.x = min_x;
                item.y = y;
                y += item_height(item) + CAPTION_H + ARRANGE_GAP;
            } else {
                item.x = min_x + (index % columns) as f64 * (cell_w + ARRANGE_GAP);
                item.y = min_y + (index / columns) as f64 * (cell_h + ARRANGE_GAP);
            }
        }
    }
}

fn make_group(groups: &mut BTreeMap<String, Vec<i64>>, selected: &HashSet<i64>, new_id: String) {
    for members in groups.values_mut() {
        members.retain(|id| !selected.contains(id));
    }
    groups.retain(|_, members| !members.is_empty());
    let mut ids: Vec<i64> = selected.iter().copied().collect();
    ids.sort_unstable();
    groups.insert(new_id, ids);
}

fn cleanup_groups(groups: &mut BTreeMap<String, Vec<i64>>, valid_ids: &HashSet<i64>) {
    for members in groups.values_mut() {
        let mut seen = HashSet::new();
        members.retain(|id| valid_ids.contains(id) && seen.insert(*id));
    }
    groups.retain(|_, members| !members.is_empty());
}

fn prune_big_groups(big_groups: &mut [BigGroupData], groups: &BTreeMap<String, Vec<i64>>) {
    for bg in big_groups {
        bg.group_ids
            .retain(|gid| groups.get(gid).is_some_and(|ids| !ids.is_empty()));
    }
}

fn layout_big_group_data(
    bg: &mut BigGroupData,
    items: &mut [ImageItem],
    groups: &BTreeMap<String, Vec<i64>>,
) {
    let inner_w = (bg.w as f64 - BG_PAD * 2.0 - BG_SUB_PAD * 2.0).max(120.0);
    let origin_x = bg.x as f64 + BG_PAD + BG_SUB_PAD;
    let group_members: Vec<Vec<i64>> = bg
        .group_ids
        .iter()
        .filter_map(|gid| groups.get(gid))
        .map(|ids| {
            ids.iter()
                .copied()
                .filter(|id| items.iter().any(|it| it.id == *id))
                .collect()
        })
        .filter(|ids: &Vec<i64>| !ids.is_empty())
        .collect();
    let mut placements: HashMap<i64, (f64, f64, f64, f64)> = HashMap::new();
    let mut cursor_y = bg.y as f64 + BG_HEAD_H + BG_PAD;
    if bg.columns >= 2 {
        let columns = bg.columns;
        let cell_w = ((inner_w - BG_ITEM_GAP * (columns - 1) as f64) / columns as f64)
            .floor()
            .max(40.0);
        let cell_h = (cell_w * 0.75).round();
        let step_y = cell_h + CAPTION_H + BG_ITEM_GAP;
        for row in group_members.chunks(columns) {
            let content_top = cursor_y + BG_SUB_LABEL_H + BG_SUB_PAD;
            let max_count = row.iter().map(Vec::len).max().unwrap_or(0);
            for (column, members) in row.iter().enumerate() {
                let x = origin_x + column as f64 * (cell_w + BG_ITEM_GAP);
                for (index, id) in members.iter().enumerate() {
                    placements.insert(
                        *id,
                        (x, content_top + index as f64 * step_y, cell_w, cell_h),
                    );
                }
            }
            cursor_y = content_top
                + max_count as f64 * (cell_h + CAPTION_H)
                + max_count.saturating_sub(1) as f64 * BG_ITEM_GAP
                + BG_SUB_PAD
                + BG_PAD;
        }
    } else {
        for members in group_members {
            let content_top = cursor_y + BG_SUB_LABEL_H + BG_SUB_PAD;
            let mut x = origin_x;
            let mut row_top = 0.0;
            let mut row_h = 0.0;
            for id in members {
                if let Some(item) = items.iter().find(|it| it.id == id) {
                    let w = item_width(item).max(80.0);
                    let h = item_height(item);
                    if x > origin_x && x + w > origin_x + inner_w {
                        x = origin_x;
                        row_top += row_h + BG_ITEM_GAP;
                        row_h = 0.0;
                    }
                    placements.insert(id, (x, content_top + row_top, w, h));
                    x += w + BG_ITEM_GAP;
                    row_h = row_h.max(h + CAPTION_H);
                }
            }
            cursor_y =
                content_top + if row_h > 0.0 { row_top + row_h } else { 0.0 } + BG_SUB_PAD + BG_PAD;
        }
    }
    for item in items.iter_mut() {
        if let Some((x, y, w, h)) = placements.get(&item.id) {
            item.x = *x;
            item.y = *y;
            item.width = *w;
            item.height = *h;
        }
    }
    let needed = (cursor_y - bg.y as f64) as f32;
    bg.h = if bg.auto_height {
        needed.max(300.0)
    } else {
        bg.h.max(needed)
    };
}

fn compose_png(sources: &[ComposeSource]) -> Result<(Vec<u8>, u32, u32, f64, f64), String> {
    if sources.len() < 2 {
        return Err("至少需要两张图片".into());
    }
    let min_x = sources
        .iter()
        .map(|s| s.item.x)
        .fold(f64::INFINITY, f64::min);
    let min_y = sources
        .iter()
        .map(|s| s.item.y)
        .fold(f64::INFINITY, f64::min);
    let max_x = sources
        .iter()
        .map(|s| s.item.x + item_width(&s.item))
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = sources
        .iter()
        .map(|s| s.item.y + item_height(&s.item))
        .fold(f64::NEG_INFINITY, f64::max);
    let width = (max_x - min_x + ARRANGE_GAP * 2.0).ceil();
    let height = (max_y - min_y + ARRANGE_GAP * 2.0).ceil();
    if !width.is_finite()
        || !height.is_finite()
        || width < 1.0
        || height < 1.0
        || width > 16_384.0
        || height > 16_384.0
        || (width as u64).saturating_mul(height as u64) > MAX_COMPOSITE_PIXELS
    {
        return Err("组合图尺寸过大，请先缩小卡片或减少间距".into());
    }
    let (width, height) = (width as u32, height as u32);
    let mut canvas = RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]));
    for source in sources {
        let w = item_width(&source.item).round().clamp(1.0, 16_384.0) as u32;
        let h = item_height(&source.item).round().clamp(1.0, 16_384.0) as u32;
        let resized =
            image::imageops::resize(&source.image, w, h, image::imageops::FilterType::Lanczos3);
        let x = (source.item.x - min_x + ARRANGE_GAP).round() as i64;
        let y = (source.item.y - min_y + ARRANGE_GAP).round() as i64;
        image::imageops::overlay(&mut canvas, &resized, x, y);
    }
    let bytes = widgets::rgba_to_png(width, height, canvas.as_raw())?;
    Ok((bytes, width, height, min_x, min_y))
}

fn snapshot_root(data_dir: &Path) -> PathBuf {
    data_dir.join("images").join(".combine_snapshots")
}
fn snapshot_json_path(data_dir: &Path, combo_id: i64) -> PathBuf {
    snapshot_root(data_dir).join(format!("{combo_id}.json"))
}

fn write_snapshot(
    data_dir: &Path,
    combo_id: i64,
    folder_id: i64,
    combo_file_path: &str,
    sources: &[ComposeSource],
) -> Result<(), String> {
    let root = snapshot_root(data_dir);
    let files = root.join(combo_id.to_string());
    fs::create_dir_all(&files).map_err(|e| format!("创建快照目录失败：{e}"))?;
    let mut records = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let name = format!("{index}.bin");
        let rel = PathBuf::from(combo_id.to_string()).join(&name);
        if let Err(e) = fs::write(root.join(&rel), &source.bytes) {
            let _ = fs::remove_dir_all(&files);
            return Err(format!("写入快照原图失败：{e}"));
        }
        records.push(SnapshotSource {
            file_name: source.item.file_name.clone(),
            title: source.item.title.clone(),
            x: source.item.x,
            y: source.item.y,
            width: item_width(&source.item),
            height: item_height(&source.item),
            z: source.item.z,
            data_path: rel.to_string_lossy().replace('\\', "/"),
        });
    }
    let snapshot = CombineSnapshot {
        folder_id,
        combo_file_path: combo_file_path.to_string(),
        sources: records,
    };
    let bytes = serde_json::to_vec_pretty(&snapshot).map_err(|e| e.to_string())?;
    let temp = snapshot_json_path(data_dir, combo_id).with_extension("json.tmp");
    fs::write(&temp, bytes).map_err(|e| format!("写入快照索引失败：{e}"))?;
    fs::rename(&temp, snapshot_json_path(data_dir, combo_id))
        .map_err(|e| format!("提交快照索引失败：{e}"))
}

fn read_snapshot(data_dir: &Path, combo_id: i64) -> Result<CombineSnapshot, String> {
    let bytes =
        fs::read(snapshot_json_path(data_dir, combo_id)).map_err(|e| format!("快照不存在：{e}"))?;
    let snapshot: CombineSnapshot =
        serde_json::from_slice(&bytes).map_err(|e| format!("快照格式无效：{e}"))?;
    if snapshot.sources.len() < 2 {
        return Err("快照中的原图数量不足".into());
    }
    let expected_root = combo_id.to_string();
    for source in &snapshot.sources {
        let path = Path::new(&source.data_path);
        let safe = !path.is_absolute()
            && path
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
            && path
                .components()
                .next()
                .and_then(|part| part.as_os_str().to_str())
                == Some(&expected_root);
        if !safe {
            return Err("快照包含非法文件路径".into());
        }
    }
    Ok(snapshot)
}

fn remove_snapshot(data_dir: &Path, combo_id: i64) {
    let _ = fs::remove_file(snapshot_json_path(data_dir, combo_id));
    let _ = fs::remove_dir_all(snapshot_root(data_dir).join(combo_id.to_string()));
}

fn cleanup_folder_snapshots(data_dir: &Path, folder_id: i64) {
    let Ok(entries) = fs::read_dir(snapshot_root(data_dir)) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(snapshot) = serde_json::from_slice::<CombineSnapshot>(&bytes) else {
            continue;
        };
        if snapshot.folder_id == folder_id {
            let _ = fs::remove_file(&path);
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                let _ = fs::remove_dir_all(snapshot_root(data_dir).join(stem));
            }
        }
    }
}

fn update_note(notes: &mut BTreeMap<String, String>, folder_id: i64, text: &str) {
    if text.trim().is_empty() {
        notes.remove(&folder_id.to_string());
    } else {
        notes.insert(folder_id.to_string(), text.to_string());
    }
}

fn note_from_storage(value: &str) -> (String, bool) {
    if looks_like_note_html(value) {
        (canonical_note_html(value), true)
    } else {
        (value.to_string(), false)
    }
}

fn note_to_storage(value: &str, rich: bool) -> String {
    if rich {
        canonical_note_html(value)
    } else {
        value.to_string()
    }
}

fn looks_like_note_html(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "<br", "<div", "</div", "<p", "</p", "<span", "<strong", "</strong", "<b>", "</b", "<i>",
        "</i", "<em", "</em", "<u>", "</u", "<ul", "</ul", "<ol", "</ol", "<li", "</li",
    ]
    .iter()
    .any(|tag| lower.contains(tag))
}

/// 将旧版 contenteditable HTML 归一到可安全编辑、仍可交给旧版 innerHTML 的最小子集。
fn canonical_note_html(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    let mut spans: Vec<Vec<&'static str>> = Vec::new();
    while !rest.is_empty() {
        let Some(start) = rest.find('<') else {
            append_note_text(&mut output, rest);
            break;
        };
        append_note_text(&mut output, &rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find('>') else {
            append_note_text(&mut output, tail);
            break;
        };
        let raw = &tail[1..end];
        let valid_tag = raw
            .trim_start()
            .trim_start_matches('/')
            .trim_start()
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic());
        if !valid_tag {
            append_note_text(&mut output, "<");
            rest = &tail[1..];
            continue;
        }
        let mut token = raw.trim();
        let closing = token.starts_with('/');
        if closing {
            token = token[1..].trim_start();
        }
        token = token.trim_end_matches('/').trim_end();
        let name_end = token
            .find(|ch: char| ch.is_whitespace())
            .unwrap_or(token.len());
        let name = token[..name_end].to_ascii_lowercase();
        let simple = match name.as_str() {
            "b" | "strong" => Some("b"),
            "i" | "em" => Some("i"),
            "u" => Some("u"),
            "div" => Some("div"),
            "p" => Some("p"),
            "ul" => Some("ul"),
            "ol" => Some("ol"),
            "li" => Some("li"),
            _ => None,
        };
        if let Some(tag) = simple {
            if closing {
                output.push_str("</");
                output.push_str(tag);
                output.push('>');
            } else {
                output.push('<');
                output.push_str(tag);
                output.push('>');
            }
        } else if name == "br" {
            if !closing {
                output.push_str("<br>");
            }
        } else if name == "span" {
            if closing {
                if let Some(tags) = spans.pop() {
                    for tag in tags.iter().rev() {
                        output.push_str("</");
                        output.push_str(tag);
                        output.push('>');
                    }
                }
            } else {
                let lower = token.to_ascii_lowercase();
                let mut tags = Vec::new();
                if lower.contains("font-weight")
                    && (lower.contains("bold")
                        || ["600", "700", "800", "900"]
                            .iter()
                            .any(|weight| lower.contains(weight)))
                {
                    tags.push("b");
                }
                if lower.contains("font-style") && lower.contains("italic") {
                    tags.push("i");
                }
                if lower.contains("text-decoration") && lower.contains("underline") {
                    tags.push("u");
                }
                for tag in &tags {
                    output.push('<');
                    output.push_str(tag);
                    output.push('>');
                }
                spans.push(tags);
            }
        }
        rest = &tail[end + 1..];
    }
    while let Some(tags) = spans.pop() {
        for tag in tags.iter().rev() {
            output.push_str("</");
            output.push_str(tag);
            output.push('>');
        }
    }
    output
}

fn append_note_text(output: &mut String, text: &str) {
    for ch in decode_note_entities(text).chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            _ => output.push(ch),
        }
    }
}

fn decode_note_entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[derive(Debug, Clone, Copy)]
enum NoteFormat {
    Bold,
    Italic,
    Underline,
    UnorderedList,
    OrderedList,
    Clear,
}

fn apply_note_format(
    text: &str,
    selection: Option<Range<usize>>,
    format: NoteFormat,
) -> (String, Range<usize>, bool) {
    let char_count = text.chars().count();
    let mut range = selection.unwrap_or(0..char_count);
    range.start = range.start.min(char_count);
    range.end = range.end.min(char_count).max(range.start);
    if range.is_empty() {
        range = 0..char_count;
    }
    let selected = slice_note_chars(text, range.clone());
    let replacement = match format {
        NoteFormat::Bold => toggle_note_wrapper(selected, "b"),
        NoteFormat::Italic => toggle_note_wrapper(selected, "i"),
        NoteFormat::Underline => toggle_note_wrapper(selected, "u"),
        NoteFormat::UnorderedList => list_note_selection(selected, "ul"),
        NoteFormat::OrderedList => list_note_selection(selected, "ol"),
        NoteFormat::Clear => legacy_note_to_text(selected),
    };
    let start = char_to_byte(text, range.start);
    let end = char_to_byte(text, range.end);
    let mut result = String::with_capacity(text.len() + replacement.len());
    result.push_str(&text[..start]);
    result.push_str(&replacement);
    result.push_str(&text[end..]);
    let selected = range.start..range.start + replacement.chars().count();
    let rich = looks_like_note_html(&result);
    (result, selected, rich)
}

fn toggle_note_wrapper(selected: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    if selected.starts_with(&open) && selected.ends_with(&close) {
        selected[open.len()..selected.len() - close.len()].to_string()
    } else {
        format!("{open}{selected}{close}")
    }
}

fn list_note_selection(selected: &str, tag: &str) -> String {
    let items = selected
        .split('\n')
        .map(|line| {
            let line = line
                .strip_prefix("<li>")
                .and_then(|line| line.strip_suffix("</li>"))
                .unwrap_or(line);
            format!("<li>{line}</li>")
        })
        .collect::<String>();
    format!("<{tag}>{items}</{tag}>")
}

fn slice_note_chars(text: &str, range: Range<usize>) -> &str {
    &text[char_to_byte(text, range.start)..char_to_byte(text, range.end)]
}

fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(offset, _)| offset)
        .unwrap_or(text.len())
}

fn legacy_note_to_text(value: &str) -> String {
    let html = canonical_note_html(value);
    let mut plain = String::with_capacity(html.len());
    let mut rest = html.as_str();
    while let Some(start) = rest.find('<') {
        plain.push_str(&decode_note_entities(&rest[..start]));
        let tail = &rest[start..];
        let Some(end) = tail.find('>') else {
            plain.push_str(&decode_note_entities(tail));
            rest = "";
            break;
        };
        let tag = &tail[..=end];
        if matches!(
            tag,
            "<br>" | "</div>" | "</p>" | "</li>" | "</ul>" | "</ol>"
        ) && !plain.ends_with('\n')
        {
            plain.push('\n');
        }
        rest = &tail[end + 1..];
    }
    plain.push_str(&decode_note_entities(rest));
    plain.trim().to_string()
}

fn sort_folders(folders: &mut [ImageFolder], prefs: &Preferences) {
    let order: HashMap<String, i64> = prefs.get_json(FOLDER_ORDER_KEY).unwrap_or_default();
    folders.sort_by(|a, b| {
        let oa = order.get(&a.id.to_string());
        let ob = order.get(&b.id.to_string());
        match (oa, ob) {
            (Some(oa), Some(ob)) => oa.cmp(ob).then_with(|| folder_key(a).cmp(&folder_key(b))),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => folder_key(a).cmp(&folder_key(b)),
        }
    });
}

fn folder_key(folder: &ImageFolder) -> (i64, i64) {
    (folder.created_at, folder.id)
}

fn all_image_ids_from_store(store: &Store) -> Result<HashSet<i64>, String> {
    let mut statement = store
        .conn
        .prepare("SELECT id FROM image_items")
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([], |row| row.get::<_, i64>(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<HashSet<_>, _>>()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, x: f64, y: f64, w: f64, h: f64) -> ImageItem {
        ImageItem {
            id,
            folder_id: 1,
            file_name: format!("{id}.png"),
            file_path: format!("1/{id}.png"),
            title: format!("图{id}"),
            x,
            y,
            width: w,
            height: h,
            created_at: id,
            z: id,
        }
    }

    #[test]
    fn six_alignment_modes_use_selection_extents_and_average_center() {
        let selected = HashSet::from([1, 2]);
        let original = vec![
            item(1, 10.0, 20.0, 100.0, 50.0),
            item(2, 210.0, 120.0, 50.0, 100.0),
            item(3, 999.0, 999.0, 10.0, 10.0),
        ];
        let mut aligned = original.clone();
        align_items(&mut aligned, &selected, Alignment::Left);
        assert_eq!((aligned[0].x, aligned[1].x), (10.0, 10.0));
        assert_eq!(aligned[2].x, 999.0);
        let mut aligned = original.clone();
        align_items(&mut aligned, &selected, Alignment::Right);
        assert_eq!((aligned[0].x, aligned[1].x), (160.0, 210.0));
        let mut aligned = original.clone();
        align_items(&mut aligned, &selected, Alignment::Top);
        assert_eq!((aligned[0].y, aligned[1].y), (20.0, 20.0));
        let mut aligned = original.clone();
        align_items(&mut aligned, &selected, Alignment::Bottom);
        assert_eq!((aligned[0].y, aligned[1].y), (170.0, 120.0));
        let mut aligned = original.clone();
        align_items(&mut aligned, &selected, Alignment::CenterH);
        assert_eq!(aligned[0].x + 50.0, aligned[1].x + 25.0);
        let mut aligned = original.clone();
        align_items(&mut aligned, &selected, Alignment::CenterV);
        assert_eq!(aligned[0].y + 25.0, aligned[1].y + 50.0);
    }

    #[test]
    fn arrange_grid_and_vertical_remove_overlap() {
        let selected = HashSet::from([1, 2, 3, 4]);
        let original = vec![
            item(1, 0.0, 0.0, 100.0, 80.0),
            item(2, 10.0, 5.0, 120.0, 60.0),
            item(3, 20.0, 10.0, 80.0, 100.0),
            item(4, 30.0, 15.0, 90.0, 70.0),
        ];
        let mut grid = original.clone();
        arrange_items(&mut grid, &selected, false);
        for a in 0..grid.len() {
            for b in a + 1..grid.len() {
                let ar = WorldRect {
                    x: grid[a].x,
                    y: grid[a].y,
                    w: grid[a].width,
                    h: grid[a].height + CAPTION_H,
                };
                let br = WorldRect {
                    x: grid[b].x,
                    y: grid[b].y,
                    w: grid[b].width,
                    h: grid[b].height + CAPTION_H,
                };
                assert!(!ar.intersects(br), "网格卡片 {a} 与 {b} 重叠");
            }
        }
        let mut vertical = original.clone();
        arrange_items(&mut vertical, &selected, true);
        assert!(vertical.iter().all(|it| it.x == 0.0));
        assert!(vertical
            .windows(2)
            .all(|pair| pair[1].y >= pair[0].y + pair[0].height + CAPTION_H + ARRANGE_GAP - 0.001));
    }

    #[test]
    fn grouping_and_big_group_cleanup_remove_empty_and_deleted_members() {
        let mut groups = BTreeMap::new();
        groups.insert("old".into(), vec![1, 2, 3]);
        groups.insert("other".into(), vec![4]);
        make_group(&mut groups, &HashSet::from([2, 4]), "new".into());
        assert_eq!(groups["old"], vec![1, 3]);
        assert!(!groups.contains_key("other"));
        assert_eq!(groups["new"], vec![2, 4]);
        cleanup_groups(&mut groups, &HashSet::from([2, 4]));
        assert!(!groups.contains_key("old"));
        assert_eq!(groups["new"], vec![2, 4]);
        let mut big = vec![BigGroupData {
            id: "bg".into(),
            name: "大组".into(),
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 300.0,
            group_ids: vec!["old".into(), "new".into()],
            columns: 3,
            auto_height: true,
        }];
        prune_big_groups(&mut big, &groups);
        assert_eq!(big[0].group_ids, vec!["new"]);
    }

    #[test]
    fn big_group_column_layout_is_persistent_data_and_non_overlapping() {
        let mut groups = BTreeMap::new();
        groups.insert("g1".into(), vec![1, 2]);
        groups.insert("g2".into(), vec![3]);
        let mut items = vec![
            item(1, 0.0, 0.0, 10.0, 10.0),
            item(2, 0.0, 0.0, 10.0, 10.0),
            item(3, 0.0, 0.0, 10.0, 10.0),
        ];
        let mut bg = BigGroupData {
            id: "bg".into(),
            name: "大组".into(),
            x: 10.0,
            y: 20.0,
            w: 500.0,
            h: 300.0,
            group_ids: vec!["g1".into(), "g2".into()],
            columns: 2,
            auto_height: true,
        };
        layout_big_group_data(&mut bg, &mut items, &groups);
        assert_eq!(items[0].x, items[1].x);
        assert!(items[1].y > items[0].y);
        assert_ne!(items[0].x, items[2].x);
        assert!(bg.h >= 300.0);
        let json = serde_json::to_string(&bg).unwrap();
        assert!(json.contains("groupIds"));
        assert!(json.contains("cols"));
    }

    #[test]
    fn composite_png_respects_positions_and_writes_pixels() {
        let mut a = item(1, 10.0, 20.0, 2.0, 2.0);
        a.z = 1;
        let mut b = item(2, 14.0, 22.0, 2.0, 2.0);
        b.z = 2;
        let sources = vec![
            ComposeSource {
                item: a,
                bytes: vec![1],
                image: RgbaImage::from_pixel(2, 2, Rgba([255, 0, 0, 255])),
            },
            ComposeSource {
                item: b,
                bytes: vec![2],
                image: RgbaImage::from_pixel(2, 2, Rgba([0, 0, 255, 255])),
            },
        ];
        let (png, width, height, min_x, min_y) = compose_png(&sources).unwrap();
        assert_eq!((width, height, min_x, min_y), (38, 36, 10.0, 20.0));
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(16, 16), &Rgba([255, 0, 0, 255]));
        assert_eq!(decoded.get_pixel(20, 18), &Rgba([0, 0, 255, 255]));
    }

    #[test]
    fn combination_snapshot_roundtrip_keeps_raw_bytes_on_disk() {
        let temp = tempfile::tempdir().unwrap();
        let sources = vec![
            ComposeSource {
                item: item(1, 3.0, 4.0, 20.0, 30.0),
                bytes: vec![0; 8192],
                image: RgbaImage::new(1, 1),
            },
            ComposeSource {
                item: item(2, 30.0, 40.0, 50.0, 60.0),
                bytes: vec![255; 8192],
                image: RgbaImage::new(1, 1),
            },
        ];
        write_snapshot(temp.path(), 99, 1, "1/combo.png", &sources).unwrap();
        let snapshot = read_snapshot(temp.path(), 99).unwrap();
        assert_eq!(snapshot.sources.len(), 2);
        assert_eq!(snapshot.sources[1].x, 30.0);
        let restored =
            fs::read(snapshot_root(temp.path()).join(&snapshot.sources[1].data_path)).unwrap();
        assert_eq!(restored, sources[1].bytes);
        assert!(!prefs_storage_contains(temp.path(), "8192"));
        remove_snapshot(temp.path(), 99);
        assert!(!snapshot_json_path(temp.path(), 99).exists());
    }

    fn prefs_storage_contains(data_dir: &Path, needle: &str) -> bool {
        fs::read_to_string(data_dir.join("config").join("storage.json"))
            .is_ok_and(|text| text.contains(needle))
    }

    #[test]
    fn notes_are_per_folder_plain_text_and_legacy_html_is_readable() {
        let temp = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::load(temp.path());
        let mut notes = BTreeMap::new();
        update_note(&mut notes, 1, "第一夹\n纯文本");
        update_note(&mut notes, 2, "第二夹");
        update_note(&mut notes, 2, "  ");
        prefs.set_json(NOTES_KEY, &notes).unwrap();
        let loaded = Preferences::load(temp.path())
            .get_json::<BTreeMap<String, String>>(NOTES_KEY)
            .unwrap();
        assert_eq!(loaded.get("1").unwrap(), "第一夹\n纯文本");
        assert!(!loaded.contains_key("2"));
        assert_eq!(
            legacy_note_to_text("<div>甲<br>乙 &amp; 丙</div>"),
            "甲\n乙 & 丙"
        );
        assert_eq!(
            legacy_note_to_text("公式：1 < 2，保持纯文本"),
            "公式：1 < 2，保持纯文本"
        );
    }

    #[test]
    fn rich_note_html_roundtrip_preserves_all_supported_formats() {
        let legacy = concat!(
            "<div>文字 <strong>粗 &amp; 体</strong> <em>斜</em> <u>下</u><br>",
            "<span style=\"font-weight:700;text-decoration:underline\">组合</span></div>",
            "<ul><li>无序</li></ul><ol><li>有序</li></ol>"
        );
        let (editor, rich) = note_from_storage(legacy);
        assert!(rich);
        assert!(editor.contains("<b>粗 &amp; 体</b>"));
        assert!(editor.contains("<i>斜</i>"));
        assert!(editor.contains("<u>下</u>"));
        assert!(editor.contains("<b><u>组合</u></b>"));
        assert!(editor.contains("<ul><li>无序</li></ul>"));
        assert!(editor.contains("<ol><li>有序</li></ol>"));

        let saved = note_to_storage(&editor, rich);
        assert_eq!(note_from_storage(&saved), (editor, true));
        assert_eq!(
            legacy_note_to_text(&saved),
            "文字 粗 & 体 斜 下\n组合\n无序\n有序"
        );
    }

    #[test]
    fn note_format_actions_support_selection_lists_clear_and_plain_text() {
        let (bold, _, rich) = apply_note_format("甲乙", Some(1..2), NoteFormat::Bold);
        assert_eq!(bold, "甲<b>乙</b>");
        assert!(rich);
        let (italic, _, _) = apply_note_format("甲乙", None, NoteFormat::Italic);
        assert_eq!(italic, "<i>甲乙</i>");
        let (underline, _, _) = apply_note_format("甲乙", None, NoteFormat::Underline);
        assert_eq!(underline, "<u>甲乙</u>");
        let (unordered, _, _) = apply_note_format("甲\n乙", None, NoteFormat::UnorderedList);
        assert_eq!(unordered, "<ul><li>甲</li><li>乙</li></ul>");
        let (ordered, _, _) = apply_note_format("甲\n乙", None, NoteFormat::OrderedList);
        assert_eq!(ordered, "<ol><li>甲</li><li>乙</li></ol>");
        let (cleared, _, rich) =
            apply_note_format("<b>甲</b><br><i>乙</i>", None, NoteFormat::Clear);
        assert_eq!(cleared, "甲\n乙");
        assert!(!rich);
        let (unwrapped, _, rich) = apply_note_format("<b>甲</b>", None, NoteFormat::Bold);
        assert_eq!(unwrapped, "甲");
        assert!(!rich);

        let plain = "公式：1 < 2 & 3 > 2，保持纯文本";
        assert_eq!(note_from_storage(plain), (plain.to_string(), false));
        assert_eq!(note_to_storage(plain, false), plain);
    }

    #[test]
    fn display_dimensions_keep_aspect_ratio() {
        let (w, h) = display_dimensions(4000, 2000);
        assert_eq!((w, h), (480.0, 240.0));
        let (w, h) = display_dimensions(100, 50);
        assert_eq!((w, h), (320.0, 160.0));
    }
}
