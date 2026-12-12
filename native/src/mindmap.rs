use crate::app::UiState;
use crate::db;
use crate::layout::{clamp_mind_font, clamp_zoom, NODE_WIDTH};
use crate::prefs::Preferences;
use crate::store::{self, Store};
use crate::widgets::{self, SharedImage, TextureCache};
use eframe::egui;
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;

const ORDER_KEY: &str = "glassCanvas.mindOrder";
const GROUPS_KEY: &str = "glassCanvas.mindGroups";
const IMAGE_NODE_WIDTH: f32 = 322.0;
const NODE_MIN_HEIGHT: f32 = 64.0;
const IMAGE_HEIGHT: f32 = 104.0;
const MAX_IMAGE_BYTES: usize = 30 * 1024 * 1024;

type MapOrder = BTreeMap<String, i64>;
type MindGroups = BTreeMap<String, BTreeMap<String, Vec<i64>>>;

#[derive(Clone)]
struct NodeEdit {
    id: i64,
    text: String,
    request_focus: bool,
}

#[derive(Clone)]
struct RenameEdit {
    id: i64,
    name: String,
    request_focus: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct ClipboardImage {
    file_name: String,
    bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
struct ClipboardBlock {
    content: String,
    x: f64,
    y: f64,
    images: Vec<ClipboardImage>,
}

#[derive(Debug, Clone)]
struct BlockClipboard {
    blocks: Vec<ClipboardBlock>,
    cut: bool,
    source_map: i64,
    source_nodes: Vec<i64>,
}

#[derive(Debug, Clone)]
struct ImageClipItem {
    id: i64,
    file_name: String,
    bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
struct MindImageClipboard {
    items: Vec<ImageClipItem>,
    cut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NodeBox {
    id: i64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl NodeBox {
    fn rect(self) -> Rect {
        Rect::from_min_size(Pos2::new(self.x, self.y), Vec2::new(self.w, self.h))
    }

    fn center(self) -> Pos2 {
        self.rect().center()
    }
}

#[derive(Clone)]
struct Lightbox {
    node_id: i64,
    index: usize,
    zoom: f32,
    pan: Vec2,
}

pub struct MindState {
    maps: Vec<db::Mindmap>,
    active: Option<i64>,
    nodes: Vec<db::MindmapNode>,
    edges: Vec<db::MindmapEdge>,
    images: HashMap<i64, Vec<db::MindmapNodeImage>>,
    pan: Vec2,
    zoom: f32,
    font_size: i64,
    selected: BTreeSet<i64>,
    anchor: Option<i64>,
    selected_edge: Option<i64>,
    drag_nodes: Option<Vec<i64>>,
    connecting: Option<i64>,
    editing: Option<NodeEdit>,
    renaming: Option<RenameEdit>,
    delete_map: Option<i64>,
    order: MapOrder,
    groups: MindGroups,
    boxes: HashMap<i64, NodeBox>,
    last_canvas: Option<Rect>,
    textures: TextureCache,
    image_data: HashMap<String, Vec<u8>>,
    failed_images: BTreeSet<String>,
    block_clip: Option<BlockClipboard>,
    image_clip: Option<MindImageClipboard>,
    lightbox: Option<Lightbox>,
}

impl MindState {
    pub fn new(store: &Store, prefs: &Preferences) -> Self {
        let order = prefs.get_json::<MapOrder>(ORDER_KEY).unwrap_or_default();
        let groups = prefs.get_json::<MindGroups>(GROUPS_KEY).unwrap_or_default();
        let mut state = Self {
            maps: store.maps().unwrap_or_default(),
            active: None,
            nodes: Vec::new(),
            edges: Vec::new(),
            images: HashMap::new(),
            pan: Vec2::new(40.0, 40.0),
            zoom: 1.0,
            font_size: 13,
            selected: BTreeSet::new(),
            anchor: None,
            selected_edge: None,
            drag_nodes: None,
            connecting: None,
            editing: None,
            renaming: None,
            delete_map: None,
            order,
            groups,
            boxes: HashMap::new(),
            last_canvas: None,
            textures: TextureCache::default(),
            image_data: HashMap::new(),
            failed_images: BTreeSet::new(),
            block_clip: None,
            image_clip: None,
            lightbox: None,
        };
        sort_maps(&mut state.maps, &state.order);
        if let Some(id) = state.maps.first().map(|m| m.id) {
            let _ = state.load_map(store, id);
        }
        state
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if self.prune_active_groups() {
            if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
                shared.error(format!("保存分组失败：{e}"));
            }
        }

        let height = ui.available_height().max(160.0);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(196.0, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::Frame::new()
                        .fill(crate::theme::PANEL)
                        .stroke(egui::Stroke::new(1.0, crate::theme::BORDER_SOFT))
                        .corner_radius(16.0)
                        .shadow(crate::theme::panel_shadow())
                        .inner_margin(egui::Margin::symmetric(10, 10))
                        .show(ui, |ui| {
                            ui.set_width(172.0);
                            ui.set_min_height(height - 24.0);
                            self.show_sidebar(ui, store, prefs, shared);
                        });
                },
            );
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width().max(120.0), height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    self.show_toolbar(ui, store, prefs, shared);
                    self.show_canvas(ui, store, prefs, shared);
                },
            );
        });

        self.handle_shortcuts(ui.ctx(), store, prefs, shared);
        self.show_rename_dialog(ui.ctx(), store, shared);
        self.show_delete_dialog(ui.ctx(), store, prefs, shared);
        self.show_lightbox(ui.ctx(), store, shared);
    }

    fn load_map(&mut self, store: &Store, id: i64) -> Result<(), String> {
        let map = self
            .maps
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .ok_or_else(|| "思维导图不存在".to_string())?;
        self.active = Some(id);
        self.nodes = store.nodes(id)?;
        self.edges = store.edges(id)?;
        self.images.clear();
        for image in db::list_map_node_images(&store.conn, id)? {
            self.images.entry(image.node_id).or_default().push(image);
        }
        self.pan = Vec2::new(
            finite_or(map.pan_x as f32, 40.0),
            finite_or(map.pan_y as f32, 40.0),
        );
        self.zoom = if map.zoom.is_finite() {
            clamp_zoom(map.zoom as f32)
        } else {
            1.0
        };
        self.font_size = clamp_mind_font(map.font_size);
        self.selected.clear();
        self.anchor = None;
        self.selected_edge = None;
        self.drag_nodes = None;
        self.connecting = None;
        self.editing = None;
        self.lightbox = None;
        self.boxes.clear();
        self.prune_active_groups();
        Ok(())
    }

    fn open_map(&mut self, store: &Store, id: i64) -> Result<(), String> {
        if self.active == Some(id) {
            return Ok(());
        }
        self.commit_edit(store)?;
        self.save_view(store)?;
        self.load_map(store, id)
    }

    fn active_map(&self) -> Option<&db::Mindmap> {
        let id = self.active?;
        self.maps.iter().find(|m| m.id == id)
    }

    fn save_view(&mut self, store: &Store) -> Result<(), String> {
        let Some(id) = self.active else {
            return Ok(());
        };
        db::update_mindmap_view(
            &store.conn,
            id,
            self.pan.x as f64,
            self.pan.y as f64,
            self.zoom as f64,
        )?;
        if let Some(map) = self.maps.iter_mut().find(|m| m.id == id) {
            map.pan_x = self.pan.x as f64;
            map.pan_y = self.pan.y as f64;
            map.zoom = self.zoom as f64;
        }
        Ok(())
    }

    fn persist_order(&mut self, prefs: &mut Preferences) -> Result<(), String> {
        self.order = self
            .maps
            .iter()
            .enumerate()
            .map(|(index, map)| (map.id.to_string(), index as i64))
            .collect();
        prefs.set_json(ORDER_KEY, &self.order)
    }

    fn prune_active_groups(&mut self) -> bool {
        let Some(id) = self.active else {
            return false;
        };
        let live = self.nodes.iter().map(|n| n.id).collect::<BTreeSet<_>>();
        prune_groups(&mut self.groups, id, &live)
    }

    fn show_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        ui.heading("思维导图");
        ui.label("本地 SQLite · 自由画布");
        ui.add_space(8.0);
        if ui
            .add_sized(
                [ui.available_width(), 30.0],
                egui::Button::new("＋ 新建思维导图"),
            )
            .clicked()
        {
            match db::create_mindmap(&store.conn, "") {
                Ok(map) => {
                    let id = map.id;
                    let name = map.name.clone();
                    self.maps.push(map);
                    sort_maps(&mut self.maps, &self.order);
                    if let Err(e) = self.persist_order(prefs) {
                        shared.error(format!("保存排序失败：{e}"));
                    }
                    if let Err(e) = self.open_map(store, id) {
                        shared.error(format!("打开导图失败：{e}"));
                    }
                    self.renaming = Some(RenameEdit {
                        id,
                        name,
                        request_focus: true,
                    });
                }
                Err(e) => shared.error(format!("新建导图失败：{e}")),
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can_move = self.active.is_some() && self.maps.len() > 1;
            if ui
                .add_enabled(can_move, egui::Button::new("↑ 上移"))
                .clicked()
            {
                self.move_active_map(-1, prefs, shared);
            }
            if ui
                .add_enabled(can_move, egui::Button::new("↓ 下移"))
                .clicked()
            {
                self.move_active_map(1, prefs, shared);
            }
        });
        ui.separator();

        let maps = self.maps.clone();
        let active = self.active;
        let mut open = None;
        let mut rename = None;
        let mut delete = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for map in &maps {
                    ui.horizontal(|ui| {
                        let response = ui.selectable_label(active == Some(map.id), &map.name);
                        if response.clicked() {
                            open = Some(map.id);
                        }
                        if response.double_clicked() {
                            rename = Some(map.id);
                        }
                        if ui.small_button("✏").on_hover_text("重命名").clicked() {
                            rename = Some(map.id);
                        }
                        if ui.small_button("×").on_hover_text("删除导图").clicked() {
                            delete = Some(map.id);
                        }
                    });
                }
            });
        if maps.is_empty() {
            ui.label("还没有导图，请点击上方新建。");
        }
        if let Some(id) = open {
            if let Err(e) = self.open_map(store, id) {
                shared.error(format!("切换导图失败：{e}"));
            }
        }
        if let Some(id) = rename {
            if let Some(map) = self.maps.iter().find(|m| m.id == id) {
                self.renaming = Some(RenameEdit {
                    id,
                    name: map.name.clone(),
                    request_focus: true,
                });
            }
        }
        if delete.is_some() {
            self.delete_map = delete;
        }
    }

    fn move_active_map(&mut self, direction: isize, prefs: &mut Preferences, shared: &mut UiState) {
        let Some(id) = self.active else {
            return;
        };
        let Some(index) = self.maps.iter().position(|m| m.id == id) else {
            return;
        };
        let target = index as isize + direction;
        if target < 0 || target >= self.maps.len() as isize {
            return;
        }
        self.maps.swap(index, target as usize);
        if let Err(e) = self.persist_order(prefs) {
            shared.error(format!("保存排序失败：{e}"));
        }
    }

    fn show_rename_dialog(&mut self, ctx: &egui::Context, store: &Store, shared: &mut UiState) {
        let Some(mut edit) = self.renaming.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("重命名思维导图")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(340.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut edit.name)
                        .hint_text("导图名称")
                        .desired_width(f32::INFINITY),
                );
                if edit.request_focus {
                    response.request_focus();
                    edit.request_focus = false;
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                    if ui.button("保存").clicked() {
                        save = true;
                    }
                });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if save && !cancel {
            let name = edit.name.trim();
            if name.is_empty() {
                shared.error("名称不能为空");
                edit.request_focus = true;
                self.renaming = Some(edit);
                return;
            }
            match db::rename_mindmap(&store.conn, edit.id, name) {
                Ok(()) => {
                    if let Some(map) = self.maps.iter_mut().find(|m| m.id == edit.id) {
                        map.name = name.to_string();
                    }
                }
                Err(e) => {
                    shared.error(format!("重命名失败：{e}"));
                    self.renaming = Some(edit);
                }
            }
        } else if !cancel {
            self.renaming = Some(edit);
        }
    }

    fn show_delete_dialog(
        &mut self,
        ctx: &egui::Context,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(id) = self.delete_map else {
            return;
        };
        let name = self
            .maps
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "该导图".to_string());
        let mut open = true;
        let result = widgets::confirm_dialog(
            ctx,
            &mut open,
            "删除思维导图",
            &format!("确定删除「{name}」吗？其全部节点、连线和图片将一并删除，且无法撤销。"),
            true,
        );
        if result == Some(true) {
            match store.delete_mindmap(id) {
                Ok(()) => {
                    self.maps.retain(|m| m.id != id);
                    self.groups.remove(&id.to_string());
                    if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
                        shared.error(format!("清理分组失败：{e}"));
                    }
                    if let Err(e) = self.persist_order(prefs) {
                        shared.error(format!("保存排序失败：{e}"));
                    }
                    if self.active == Some(id) {
                        self.active = None;
                        self.nodes.clear();
                        self.edges.clear();
                        self.images.clear();
                        self.textures.clear();
                        self.image_data.clear();
                        self.failed_images.clear();
                        self.selected.clear();
                        self.anchor = None;
                        self.lightbox = None;
                        if let Some(next) = self.maps.first().map(|m| m.id) {
                            if let Err(e) = self.load_map(store, next) {
                                shared.error(format!("打开导图失败：{e}"));
                            }
                        }
                    }
                    shared.toast("思维导图已删除");
                }
                Err(e) => shared.error(format!("删除导图失败：{e}")),
            }
        }
        if result.is_some() || !open {
            self.delete_map = None;
        }
    }

    fn show_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(map) = self.active_map().cloned() else {
            ui.heading("思维导图");
            ui.label("请先新建或选择一张思维导图。");
            return;
        };
        ui.horizontal(|ui| {
            ui.heading(map.name);
            ui.label(format!(
                "{} 节点 · {} 连线",
                self.nodes.len(),
                self.edges.len()
            ));
        });
        let has_nodes = !self.selected.is_empty();
        let has_target = self.target_node().is_some();
        let any_grouped = self.selected.iter().any(|id| self.group_of(*id).is_some());
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(has_nodes, egui::Button::new("复制块"))
                .clicked()
            {
                self.copy_blocks(store, shared, false);
            }
            if ui
                .add_enabled(has_nodes, egui::Button::new("剪切块"))
                .clicked()
            {
                self.copy_blocks(store, shared, true);
            }
            if ui
                .add_enabled(self.block_clip.is_some(), egui::Button::new("粘贴块"))
                .clicked()
            {
                self.paste_blocks(store, prefs, shared);
            }
            ui.separator();
            if ui
                .add_enabled(has_target, egui::Button::new("上传图片"))
                .clicked()
            {
                self.upload_images(store, shared);
            }
            if ui
                .add_enabled(has_target, egui::Button::new("粘贴图片"))
                .clicked()
            {
                self.paste_images(store, shared);
            }
            ui.separator();
            if ui
                .add_enabled(self.selected.len() >= 2, egui::Button::new("分组"))
                .clicked()
            {
                self.group_selected(prefs, shared);
            }
            if ui
                .add_enabled(any_grouped, egui::Button::new("解散"))
                .clicked()
            {
                self.ungroup_selected(prefs, shared);
            }
            if ui
                .add_enabled(self.selected.len() >= 2, egui::Button::new("网格整理"))
                .clicked()
            {
                self.tidy_selected(store, shared);
            }
            if ui
                .add_enabled(
                    has_nodes || self.selected_edge.is_some(),
                    egui::Button::new("删除所选"),
                )
                .clicked()
            {
                self.delete_selection(store, prefs, shared);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.font_size > 10, egui::Button::new("A−"))
                .clicked()
            {
                self.change_font(store, self.font_size - 1, shared);
            }
            ui.label(format!("{}px", self.font_size));
            if ui
                .add_enabled(self.font_size < 28, egui::Button::new("A＋"))
                .clicked()
            {
                self.change_font(store, self.font_size + 1, shared);
            }
            ui.separator();
            if ui.button("−").on_hover_text("缩小").clicked() {
                self.zoom_button(store, 1.0 / 1.15, shared);
            }
            ui.label(format!("{}%", (self.zoom * 100.0).round() as i32));
            if ui.button("＋").on_hover_text("放大").clicked() {
                self.zoom_button(store, 1.15, shared);
            }
            if ui.button("适应画布").clicked() {
                self.fit_canvas(store, shared);
            }
        });
        ui.label("双击空白新建 · 双击节点编辑多行文本 · Ctrl/⌘ 点击多选 · 端口拖至节点连线 · 滚轮缩放 · 空白拖动平移 · Delete 删除");
        ui.separator();
    }

    fn change_font(&mut self, store: &Store, size: i64, shared: &mut UiState) {
        let Some(id) = self.active else {
            return;
        };
        let size = clamp_mind_font(size);
        match db::update_mindmap_font_size(&store.conn, id, size) {
            Ok(()) => {
                self.font_size = size;
                if let Some(map) = self.maps.iter_mut().find(|m| m.id == id) {
                    map.font_size = size;
                }
                self.boxes.clear();
            }
            Err(e) => shared.error(format!("保存字号失败：{e}")),
        }
    }

    fn zoom_button(&mut self, store: &Store, factor: f32, shared: &mut UiState) {
        let Some(canvas) = self.last_canvas else {
            return;
        };
        zoom_around(
            &mut self.pan,
            &mut self.zoom,
            canvas.center(),
            canvas.min,
            factor,
        );
        if let Err(e) = self.save_view(store) {
            shared.error(format!("保存视图失败：{e}"));
        }
    }

    fn fit_canvas(&mut self, store: &Store, shared: &mut UiState) {
        let Some(canvas) = self.last_canvas else {
            return;
        };
        let boxes = if self.boxes.is_empty() {
            fallback_boxes(&self.nodes, &self.images)
        } else {
            self.boxes.clone()
        };
        let (pan, zoom) = fitted_view(&boxes, canvas.size());
        self.pan = pan;
        self.zoom = zoom;
        if let Err(e) = self.save_view(store) {
            shared.error(format!("保存视图失败：{e}"));
        }
    }

    fn show_canvas(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if self.active.is_none() {
            ui.centered_and_justified(|ui| {
                ui.label("新建导图后，双击空白处即可创建第一个节点");
            });
            return;
        }
        let size = ui.available_size().max(Vec2::new(120.0, 120.0));
        let (canvas, canvas_response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        canvas_response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "思维导图画布")
        });
        self.last_canvas = Some(canvas);
        let painter = ui.painter().with_clip_rect(canvas);
        painter.rect_filled(canvas, 8.0, crate::theme::CANVAS);

        if self.lightbox.is_none() {
            let scroll = ui.input(|input| {
                if input
                    .pointer
                    .hover_pos()
                    .is_some_and(|p| canvas.contains(p))
                {
                    input.raw_scroll_delta.y
                } else {
                    0.0
                }
            });
            if scroll != 0.0 {
                if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                    let factor = (scroll * 0.002).exp();
                    zoom_around(&mut self.pan, &mut self.zoom, pointer, canvas.min, factor);
                    if let Err(e) = self.save_view(store) {
                        shared.error(format!("保存视图失败：{e}"));
                    }
                }
            }
        }

        let metrics = compute_boxes(
            ui,
            &self.nodes,
            &self.images,
            self.font_size,
            self.editing.as_ref(),
        );
        self.boxes = metrics.clone();
        self.draw_groups(&painter, canvas, &metrics);

        let node_lookup = self
            .nodes
            .iter()
            .map(|n| (n.id, n))
            .collect::<HashMap<_, _>>();
        let mut curves = HashMap::new();
        for edge in &self.edges {
            let (Some(a), Some(b)) = (metrics.get(&edge.from_id), metrics.get(&edge.to_id)) else {
                continue;
            };
            if !node_lookup.contains_key(&edge.from_id) || !node_lookup.contains_key(&edge.to_id) {
                continue;
            }
            let points = edge_curve(*a, *b, canvas.min, self.pan, self.zoom);
            curves.insert(edge.id, points);
            let selected = self.selected_edge == Some(edge.id);
            let color = if selected {
                crate::theme::WARN
            } else {
                Color32::from_rgb(158, 168, 182)
            };
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                points,
                false,
                Color32::TRANSPARENT,
                Stroke::new(if selected { 3.0 } else { 1.7 }, color),
            ));
        }

        if let Some(from) = self.connecting {
            if let (Some(a), Some(pointer)) =
                (metrics.get(&from), ui.input(|i| i.pointer.hover_pos()))
            {
                let start = world_to_screen(canvas.min, self.pan, self.zoom, a.center());
                let delta = pointer - start;
                let control = Vec2::new(delta.x * 0.5, 0.0);
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    [start, start + control, pointer - control, pointer],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(2.0, crate::theme::ACCENT),
                ));
            }
        }

        if canvas_response.dragged() && self.drag_nodes.is_none() && self.connecting.is_none() {
            self.pan += canvas_response.drag_delta();
        }
        if canvas_response.drag_stopped() && self.drag_nodes.is_none() && self.connecting.is_none()
        {
            if let Err(e) = self.save_view(store) {
                shared.error(format!("保存视图失败：{e}"));
            }
        }

        if canvas_response.clicked() {
            if let Some(pointer) = canvas_response.interact_pointer_pos() {
                if hit_node(&metrics, canvas, self.pan, self.zoom, pointer).is_none() {
                    self.commit_edit_with_toast(store, shared);
                    if let Some(edge) = hit_edge(&curves, pointer) {
                        self.selected_edge = Some(edge);
                        self.selected.clear();
                        self.anchor = None;
                    } else {
                        self.selected_edge = None;
                        self.selected.clear();
                        self.anchor = None;
                    }
                }
            }
        }

        if canvas_response.double_clicked() {
            if let Some(pointer) = canvas_response.interact_pointer_pos() {
                if hit_node(&metrics, canvas, self.pan, self.zoom, pointer).is_none()
                    && hit_edge(&curves, pointer).is_none()
                {
                    let world = screen_to_world(canvas.min, self.pan, self.zoom, pointer);
                    self.create_node(store, world.x as f64 - 60.0, world.y as f64 - 25.0, shared);
                }
            }
        }

        let ids = self.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
        let mut finish_edit = false;
        let mut edit_request = None;
        let mut lightbox_request = None;
        let mut delete_requests = BTreeSet::new();
        for id in ids {
            let Some(node) = self.nodes.iter().find(|n| n.id == id).cloned() else {
                continue;
            };
            let Some(node_box) = metrics.get(&id).copied() else {
                continue;
            };
            let rect = screen_rect(canvas.min, self.pan, self.zoom, node_box);
            if !rect.intersects(canvas.expand(40.0)) {
                continue;
            }
            let selected = self.selected.contains(&id);
            let fill = if selected {
                crate::theme::ACCENT_SOFT
            } else if ui.rect_contains_pointer(rect) {
                crate::theme::SURFACE_HOVER
            } else {
                crate::theme::SURFACE
            };
            let stroke = if selected {
                Stroke::new(1.6, crate::theme::ACCENT)
            } else {
                Stroke::new(1.0, crate::theme::BORDER)
            };
            crate::theme::paint_shadow(&painter, rect, 10.0);
            painter.rect(rect, 10.0, fill, stroke, StrokeKind::Inside);

            let editing = self.editing.as_ref().is_some_and(|edit| edit.id == id);
            if editing {
                let edit_rect = rect.shrink2(Vec2::splat(8.0 * self.zoom));
                let mut text = self
                    .editing
                    .as_ref()
                    .map(|e| e.text.clone())
                    .unwrap_or_default();
                let rows = text.lines().count().max(1);
                let response = ui.put(
                    edit_rect,
                    egui::TextEdit::multiline(&mut text)
                        .id(egui::Id::new(("mind-node-editor", id)))
                        .font(FontId::proportional(self.font_size as f32 * self.zoom))
                        .desired_width(edit_rect.width())
                        .desired_rows(rows)
                        .frame(false),
                );
                let request_focus = self.editing.as_ref().is_some_and(|e| e.request_focus);
                if request_focus {
                    response.request_focus();
                }
                if let Some(edit) = self.editing.as_mut() {
                    edit.text = text;
                    edit.request_focus = false;
                }
                if response.lost_focus() {
                    finish_edit = true;
                }
            } else {
                let response = ui.interact(
                    rect,
                    egui::Id::new(("mind-node", id)),
                    Sense::click_and_drag(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        selected,
                        format!("思维节点 {id}：{}", node.content),
                    )
                });
                let has_image = self.images.get(&id).is_some_and(|v| !v.is_empty());
                let text_width = if has_image { 180.0 } else { NODE_WIDTH - 24.0 };
                let galley = painter.layout(
                    node.content.clone(),
                    FontId::proportional(self.font_size as f32 * self.zoom),
                    crate::theme::TEXT,
                    text_width * self.zoom,
                );
                painter.galley(
                    rect.min + Vec2::splat(12.0 * self.zoom),
                    galley,
                    Color32::WHITE,
                );

                if response.drag_started() {
                    self.prepare_drag_selection(id, ui.input(|i| i.modifiers.command));
                    self.drag_nodes = Some(self.selected.iter().copied().collect());
                }
                if response.dragged()
                    && self
                        .drag_nodes
                        .as_ref()
                        .is_some_and(|dragging| dragging.contains(&id))
                {
                    let delta = response.drag_delta() / self.zoom;
                    if let Some(dragging) = self.drag_nodes.clone() {
                        for drag_id in dragging {
                            if let Some(n) = self.nodes.iter_mut().find(|n| n.id == drag_id) {
                                n.x += delta.x as f64;
                                n.y += delta.y as f64;
                            }
                        }
                    }
                }
                if response.drag_stopped()
                    && self
                        .drag_nodes
                        .as_ref()
                        .is_some_and(|dragging| dragging.contains(&id))
                {
                    let dragging = self.drag_nodes.take().unwrap_or_default();
                    for drag_id in dragging {
                        if let Some(n) = self.nodes.iter().find(|n| n.id == drag_id) {
                            if let Err(e) =
                                db::update_mindmap_node_position(&store.conn, n.id, n.x, n.y)
                            {
                                shared.error(format!("保存节点位置失败：{e}"));
                            }
                        }
                    }
                }
                if response.clicked() {
                    self.select_node(id, ui.input(|i| i.modifiers.command));
                }
                if response.double_clicked() {
                    edit_request = Some(id);
                }
            }

            if let Some(image) = self.images.get(&id).and_then(|v| v.first()).cloned() {
                let cover = Rect::from_min_size(
                    Pos2::new(
                        rect.right() - 108.0 * self.zoom,
                        rect.center().y - 48.0 * self.zoom,
                    ),
                    Vec2::splat(96.0 * self.zoom),
                );
                painter.rect_filled(cover, 6.0, crate::theme::SURFACE);
                match self.texture_for(ui.ctx(), store, &image) {
                    Some(texture) => {
                        let fitted = fitted_image_rect(texture.size_vec2(), cover);
                        painter.image(
                            texture.id(),
                            fitted,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        painter.text(
                            cover.center(),
                            egui::Align2::CENTER_CENTER,
                            "图片不可用",
                            FontId::proportional(11.0),
                            Color32::LIGHT_RED,
                        );
                    }
                }
                let count = self.images.get(&id).map_or(0, Vec::len);
                if count > 1 {
                    let badge = Rect::from_center_size(
                        cover.right_top() + Vec2::new(-12.0, 12.0),
                        Vec2::new(28.0, 20.0),
                    );
                    painter.rect_filled(badge, 8.0, Color32::from_black_alpha(190));
                    painter.text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        count.to_string(),
                        FontId::proportional(12.0),
                        Color32::WHITE,
                    );
                }
                let response = ui.interact(
                    cover,
                    egui::Id::new(("mind-node-cover", id)),
                    Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        format!("查看节点 {id} 图片"),
                    )
                });
                if response.clicked() {
                    lightbox_request = Some(id);
                }
            }

            if !editing {
                for (direction, port) in [
                    ("上", Pos2::new(rect.center().x, rect.top())),
                    ("右", Pos2::new(rect.right(), rect.center().y)),
                    ("下", Pos2::new(rect.center().x, rect.bottom())),
                    ("左", Pos2::new(rect.left(), rect.center().y)),
                ] {
                    painter.circle_filled(port, 4.5, crate::theme::ACCENT);
                    let response = ui.interact(
                        Rect::from_center_size(port, Vec2::splat(17.0)),
                        egui::Id::new(("mind-port", id, port.x.to_bits(), port.y.to_bits())),
                        Sense::click_and_drag(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            format!("节点 {id} {direction}侧连线端口"),
                        )
                    });
                    if response.drag_started() {
                        self.connecting = Some(id);
                        self.drag_nodes = None;
                        self.select_node(id, false);
                    }
                    if response.drag_stopped() && self.connecting == Some(id) {
                        self.connecting = None;
                        if let Some(pointer) = response.interact_pointer_pos() {
                            if let Some(target) =
                                hit_node(&metrics, canvas, self.pan, self.zoom, pointer)
                            {
                                self.add_edge(store, id, target, shared);
                            }
                        }
                    }
                }
                let close_rect = Rect::from_center_size(
                    rect.right_top() + Vec2::new(-10.0, 10.0),
                    Vec2::splat(18.0),
                );
                painter.text(
                    close_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional(14.0),
                    Color32::from_gray(170),
                );
                let response = ui.interact(
                    close_rect,
                    egui::Id::new(("mind-node-delete", id)),
                    Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        format!("删除节点 {id}"),
                    )
                });
                if response.clicked() {
                    delete_requests.insert(id);
                }
            }
        }

        if finish_edit {
            self.commit_edit_with_toast(store, shared);
        }
        if let Some(id) = edit_request {
            if self.editing.as_ref().is_some_and(|edit| edit.id != id) {
                self.commit_edit_with_toast(store, shared);
            }
            if let Some(node) = self.nodes.iter().find(|n| n.id == id) {
                self.editing = Some(NodeEdit {
                    id,
                    text: node.content.clone(),
                    request_focus: true,
                });
                self.select_node(id, false);
            }
        }
        if let Some(id) = lightbox_request {
            self.lightbox = Some(Lightbox {
                node_id: id,
                index: 0,
                zoom: 1.0,
                pan: Vec2::ZERO,
            });
        }
        if !delete_requests.is_empty() {
            self.selected = delete_requests;
            self.anchor = self.selected.first().copied();
            self.delete_selection(store, prefs, shared);
        }

        if self.nodes.is_empty() {
            painter.text(
                canvas.center(),
                egui::Align2::CENTER_CENTER,
                "双击空白新建节点\n选中节点后可上传多图、粘贴截图或复制整块内容",
                FontId::proportional(15.0),
                Color32::from_gray(145),
            );
        }
    }

    fn commit_edit_with_toast(&mut self, store: &Store, shared: &mut UiState) {
        if let Err(e) = self.commit_edit(store) {
            shared.error(format!("保存节点内容失败：{e}"));
        }
    }

    fn commit_edit(&mut self, store: &Store) -> Result<(), String> {
        let Some(edit) = self.editing.take() else {
            return Ok(());
        };
        let content = edit
            .text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim()
            .to_string();
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == edit.id) else {
            return Ok(());
        };
        if node.content != content {
            if let Err(e) = db::update_mindmap_node_content(&store.conn, edit.id, &content) {
                self.editing = Some(NodeEdit {
                    id: edit.id,
                    text: edit.text,
                    request_focus: false,
                });
                return Err(e);
            }
            node.content = content;
        }
        Ok(())
    }

    fn create_node(&mut self, store: &Store, x: f64, y: f64, shared: &mut UiState) {
        self.commit_edit_with_toast(store, shared);
        let Some(map_id) = self.active else {
            return;
        };
        match db::create_mindmap_node(&store.conn, map_id, "", x, y) {
            Ok(node) => {
                let id = node.id;
                self.nodes.push(node);
                self.selected = [id].into_iter().collect();
                self.anchor = Some(id);
                self.selected_edge = None;
                self.editing = Some(NodeEdit {
                    id,
                    text: String::new(),
                    request_focus: true,
                });
            }
            Err(e) => shared.error(format!("新建节点失败：{e}")),
        }
    }

    fn group_of(&self, node_id: i64) -> Option<&str> {
        let map_id = self.active?.to_string();
        self.groups.get(&map_id)?.iter().find_map(|(gid, ids)| {
            if ids.len() >= 2 && ids.contains(&node_id) {
                Some(gid.as_str())
            } else {
                None
            }
        })
    }

    fn expanded_selection(&self, id: i64) -> BTreeSet<i64> {
        let map_groups = self
            .active
            .and_then(|map| self.groups.get(&map.to_string()));
        expand_selection(id, map_groups)
    }

    fn select_node(&mut self, id: i64, ctrl: bool) {
        let expanded = self.expanded_selection(id);
        if ctrl {
            if self.selected.contains(&id) {
                for member in expanded {
                    self.selected.remove(&member);
                }
            } else {
                self.selected.extend(expanded);
            }
        } else {
            self.selected = expanded;
        }
        self.anchor = if self.selected.contains(&id) {
            Some(id)
        } else {
            self.selected.first().copied()
        };
        self.selected_edge = None;
    }

    fn prepare_drag_selection(&mut self, id: i64, ctrl: bool) {
        let expanded = self.expanded_selection(id);
        if !self.selected.contains(&id) {
            if ctrl {
                self.selected.extend(expanded);
            } else {
                self.selected = expanded;
            }
        }
        self.anchor = Some(id);
        self.selected_edge = None;
    }

    fn draw_groups(&self, painter: &egui::Painter, canvas: Rect, boxes: &HashMap<i64, NodeBox>) {
        let Some(map_id) = self.active else {
            return;
        };
        let Some(groups) = self.groups.get(&map_id.to_string()) else {
            return;
        };
        for (index, members) in groups.values().enumerate() {
            let live = members
                .iter()
                .filter_map(|id| boxes.get(id))
                .copied()
                .collect::<Vec<_>>();
            if live.len() < 2 {
                continue;
            }
            let bounds = live
                .iter()
                .skip(1)
                .fold(live[0].rect(), |rect, b| rect.union(b.rect()));
            let rect = screen_rect(
                canvas.min,
                self.pan,
                self.zoom,
                NodeBox {
                    id: 0,
                    x: bounds.min.x,
                    y: bounds.min.y,
                    w: bounds.width(),
                    h: bounds.height(),
                },
            )
            .expand2(Vec2::new(12.0, 14.0) * self.zoom);
            painter.rect_filled(rect, 10.0, Color32::from_rgba_unmultiplied(0, 113, 227, 14));
            painter.rect_stroke(
                rect,
                12.0,
                Stroke::new(1.2, crate::theme::ACCENT.gamma_multiply(0.35)),
                StrokeKind::Inside,
            );
            painter.text(
                rect.left_top() + Vec2::new(7.0, 4.0),
                egui::Align2::LEFT_TOP,
                format!("组 {}", index + 1),
                FontId::proportional(11.0),
                crate::theme::ACCENT,
            );
        }
    }

    fn group_selected(&mut self, prefs: &mut Preferences, shared: &mut UiState) {
        let Some(map_id) = self.active else {
            return;
        };
        let live = self.nodes.iter().map(|n| n.id).collect::<BTreeSet<_>>();
        let selected = self
            .selected
            .intersection(&live)
            .copied()
            .collect::<BTreeSet<_>>();
        if selected.len() < 2 {
            shared.error("请至少选择两个节点再分组");
            return;
        }
        let gid = format!("mg-{}", uuid::Uuid::new_v4());
        assign_group(&mut self.groups, map_id, &selected, gid);
        if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
            shared.error(format!("保存分组失败：{e}"));
        } else {
            shared.toast(format!(
                "已分组 {} 个节点，点任意成员即可整组选择和拖动",
                selected.len()
            ));
        }
    }

    fn ungroup_selected(&mut self, prefs: &mut Preferences, shared: &mut UiState) {
        let Some(map_id) = self.active else {
            return;
        };
        if remove_selected_from_groups(&mut self.groups, map_id, &self.selected) {
            if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
                shared.error(format!("保存分组失败：{e}"));
            } else {
                shared.toast("已解散所选分组");
            }
        } else {
            shared.error("选中的节点不在分组中");
        }
    }

    fn tidy_selected(&mut self, store: &Store, shared: &mut UiState) {
        let boxes = if self.boxes.is_empty() {
            fallback_boxes(&self.nodes, &self.images)
        } else {
            self.boxes.clone()
        };
        let positions = tidy_layout(&self.nodes, &self.selected, &boxes);
        if positions.len() < 2 {
            shared.error("请至少选择两个节点再整理");
            return;
        }
        for (id, x, y) in &positions {
            if let Err(e) = db::update_mindmap_node_position(&store.conn, *id, *x, *y) {
                shared.error(format!("保存整理位置失败：{e}"));
                return;
            }
            if let Some(node) = self.nodes.iter_mut().find(|n| n.id == *id) {
                node.x = *x;
                node.y = *y;
            }
        }
        shared.toast(format!("已按网格整理 {} 个节点", positions.len()));
    }

    fn add_edge(&mut self, store: &Store, from: i64, to: i64, shared: &mut UiState) {
        if !can_connect(&self.edges, from, to) {
            shared.error(if from == to {
                "不能连接到节点自身"
            } else {
                "两个节点之间已存在连线"
            });
            return;
        }
        let Some(map_id) = self.active else {
            return;
        };
        match db::add_mindmap_edge(&store.conn, map_id, from, to) {
            Ok(edge) => self.edges.push(edge),
            Err(e) => shared.error(format!("创建连线失败：{e}")),
        }
    }

    fn delete_selection(&mut self, store: &Store, prefs: &mut Preferences, shared: &mut UiState) {
        if let Some(edge_id) = self.selected_edge.take() {
            match db::delete_mindmap_edge(&store.conn, edge_id) {
                Ok(()) => {
                    self.edges.retain(|e| e.id != edge_id);
                    shared.toast("连线已删除");
                }
                Err(e) => shared.error(format!("删除连线失败：{e}")),
            }
            return;
        }
        let ids = self.selected.clone();
        if ids.is_empty() {
            return;
        }
        self.commit_edit_with_toast(store, shared);
        let mut deleted = BTreeSet::new();
        for id in ids {
            match store.delete_node(id) {
                Ok(()) => {
                    self.remove_local_node(id);
                    deleted.insert(id);
                }
                Err(e) => shared.error(format!("删除节点失败：{e}")),
            }
        }
        self.selected.clear();
        self.anchor = None;
        if self.prune_active_groups() {
            if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
                shared.error(format!("保存分组失败：{e}"));
            }
        }
        if !deleted.is_empty() {
            shared.toast(format!("已删除 {} 个节点及其连线", deleted.len()));
        }
    }

    fn remove_local_node(&mut self, id: i64) {
        if let Some(images) = self.images.remove(&id) {
            for image in images {
                self.textures.remove(&texture_key(&image.file_path));
                self.image_data.remove(&image.file_path);
                self.failed_images.remove(&image.file_path);
            }
        }
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.from_id != id && e.to_id != id);
        self.boxes.remove(&id);
        if self.editing.as_ref().is_some_and(|e| e.id == id) {
            self.editing = None;
        }
        if self.lightbox.as_ref().is_some_and(|lb| lb.node_id == id) {
            self.lightbox = None;
        }
    }

    fn target_node(&self) -> Option<i64> {
        self.anchor
            .filter(|id| self.selected.contains(id) && self.nodes.iter().any(|n| n.id == *id))
            .or_else(|| self.selected.iter().copied().next())
    }

    fn image_bytes(
        &mut self,
        store: &Store,
        image: &db::MindmapNodeImage,
    ) -> Result<Vec<u8>, String> {
        if let Some(bytes) = self.image_data.get(&image.file_path) {
            return Ok(bytes.clone());
        }
        let bytes = db::read_mindmap_node_image(&store.data_dir, &image.file_path)?;
        self.image_data
            .insert(image.file_path.clone(), bytes.clone());
        Ok(bytes)
    }

    fn texture_for(
        &mut self,
        ctx: &egui::Context,
        store: &Store,
        image: &db::MindmapNodeImage,
    ) -> Option<TextureHandle> {
        if self.failed_images.contains(&image.file_path) {
            return None;
        }
        let bytes = match self.image_bytes(store, image) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.failed_images.insert(image.file_path.clone());
                return None;
            }
        };
        let key = texture_key(&image.file_path);
        let texture = self.textures.get(ctx, &key, &bytes);
        if texture.is_none() {
            self.failed_images.insert(image.file_path.clone());
        }
        texture
    }

    fn save_image(
        &mut self,
        store: &Store,
        node_id: i64,
        original_name: &str,
        bytes: &[u8],
    ) -> Result<db::MindmapNodeImage, String> {
        if bytes.is_empty() {
            return Err("图片数据为空".to_string());
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err("图片超过 30MB 限制".to_string());
        }
        image::load_from_memory(bytes).map_err(|e| format!("无法解码图片：{e}"))?;
        let name = store::unique_image_name(original_name);
        let image =
            db::save_mindmap_node_image(&store.conn, &store.data_dir, node_id, &name, bytes)?;
        self.images.entry(node_id).or_default().push(image.clone());
        Ok(image)
    }

    fn upload_images(&mut self, store: &Store, shared: &mut UiState) {
        let Some(node_id) = self.target_node() else {
            shared.error("请先选中一个节点");
            return;
        };
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("图片", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
            .pick_files()
        else {
            return;
        };
        let mut saved = 0;
        for path in paths {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("image.png");
            match fs::read(&path)
                .map_err(|e| format!("读取图片失败：{e}"))
                .and_then(|bytes| self.save_image(store, node_id, name, &bytes))
            {
                Ok(_) => saved += 1,
                Err(e) => shared.error(format!("{name}：{e}")),
            }
        }
        if saved > 0 {
            shared.toast(format!("已添加 {saved} 张图片"));
        }
    }

    fn copy_blocks(&mut self, store: &Store, shared: &mut UiState, cut: bool) {
        if let Err(e) = self.commit_edit(store) {
            shared.error(format!("保存节点内容失败：{e}"));
            return;
        }
        let Some(map_id) = self.active else {
            return;
        };
        let mut nodes = self
            .nodes
            .iter()
            .filter(|n| self.selected.contains(&n.id))
            .cloned()
            .collect::<Vec<_>>();
        if nodes.is_empty() {
            shared.error("请先选中要复制的节点");
            return;
        }
        nodes.sort_by(|a, b| reading_order(a.y, a.x, b.y, b.x));
        let source_nodes = nodes.iter().map(|n| n.id).collect::<Vec<_>>();
        let mut blocks = Vec::new();
        for node in nodes {
            let node_images = self.images.get(&node.id).cloned().unwrap_or_default();
            let mut images = Vec::new();
            for image in &node_images {
                match self.image_bytes(store, image) {
                    Ok(bytes) => images.push(ClipboardImage {
                        file_name: image.file_name.clone(),
                        bytes,
                    }),
                    Err(e) => {
                        shared.error(format!("复制图片快照失败：{e}"));
                        return;
                    }
                }
            }
            blocks.push(ClipboardBlock {
                content: node.content.clone(),
                x: node.x,
                y: node.y,
                images,
            });
        }
        normalize_blocks(&mut blocks);
        let text = blocks
            .iter()
            .map(|b| b.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        if !text.is_empty() {
            let _ = widgets::set_clipboard_text(&text);
        }
        let count = blocks.len();
        let image_count = blocks.iter().map(|b| b.images.len()).sum::<usize>();
        self.block_clip = Some(BlockClipboard {
            blocks,
            cut,
            source_map: map_id,
            source_nodes,
        });
        shared.toast(format!(
            "已{} {} 个思维块（含 {} 张图片）",
            if cut { "剪切" } else { "复制" },
            count,
            image_count
        ));
    }

    fn paste_blocks(&mut self, store: &Store, prefs: &mut Preferences, shared: &mut UiState) {
        let Some(clip) = self.block_clip.clone() else {
            shared.error("没有可粘贴的思维块");
            return;
        };
        let Some(map_id) = self.active else {
            return;
        };
        let canvas = self
            .last_canvas
            .unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        let center = screen_to_world(canvas.min, self.pan, self.zoom, canvas.center());
        let mut created = Vec::new();
        for block in &clip.blocks {
            let node = match db::create_mindmap_node(
                &store.conn,
                map_id,
                &block.content,
                center.x as f64 - NODE_WIDTH as f64 / 2.0 + block.x,
                center.y as f64 - 30.0 + block.y,
            ) {
                Ok(node) => node,
                Err(e) => {
                    shared.error(format!("粘贴思维块失败：{e}"));
                    return;
                }
            };
            let id = node.id;
            self.nodes.push(node);
            for image in &block.images {
                if let Err(e) = self.save_image(store, id, &image.file_name, &image.bytes) {
                    shared.error(format!("粘贴图片失败：{e}；为避免丢失数据，未清除剪切源"));
                    self.selected = created.iter().copied().chain([id]).collect();
                    self.anchor = Some(id);
                    return;
                }
            }
            created.push(id);
        }

        if clip.cut {
            for source in &clip.source_nodes {
                if let Err(e) = store.delete_node(*source) {
                    shared.error(format!("清理剪切源节点失败：{e}"));
                    return;
                }
                if clip.source_map == map_id {
                    self.remove_local_node(*source);
                }
            }
            let live = match store.nodes(clip.source_map) {
                Ok(nodes) => nodes.into_iter().map(|n| n.id).collect::<BTreeSet<_>>(),
                Err(e) => {
                    shared.error(format!("清理分组失败：{e}"));
                    BTreeSet::new()
                }
            };
            if prune_groups(&mut self.groups, clip.source_map, &live) {
                if let Err(e) = prefs.set_json(GROUPS_KEY, &self.groups) {
                    shared.error(format!("保存分组失败：{e}"));
                }
            }
            self.block_clip = None;
        }
        self.selected = created.iter().copied().collect();
        self.anchor = created.last().copied();
        self.selected_edge = None;
        shared.toast(format!("已粘贴 {} 个思维块", created.len()));
    }

    fn copy_image(
        &mut self,
        store: &Store,
        shared: &mut UiState,
        image: &db::MindmapNodeImage,
        cut: bool,
    ) {
        let bytes = match self.image_bytes(store, image) {
            Ok(bytes) => bytes,
            Err(e) => {
                shared.error(format!("读取图片失败：{e}"));
                return;
            }
        };
        shared.shared_clip.items = vec![SharedImage {
            file_name: image.file_name.clone(),
            title: String::new(),
            bytes: bytes.clone(),
            source: None,
        }];
        shared.shared_clip.cut = cut;
        self.image_clip = Some(MindImageClipboard {
            items: vec![ImageClipItem {
                id: image.id,
                file_name: image.file_name.clone(),
                bytes: bytes.clone(),
            }],
            cut,
        });
        if !cut {
            let _ = widgets::set_clipboard_image(&bytes);
        }
        shared.toast(if cut {
            "已剪切当前图片，粘贴成功后移除原图"
        } else {
            "已复制当前图片"
        });
    }

    fn paste_images(&mut self, store: &Store, shared: &mut UiState) {
        let Some(target) = self.target_node() else {
            shared.error("请先选中目标节点再粘贴图片");
            return;
        };
        let internal_matches = self
            .image_clip
            .as_ref()
            .is_some_and(|clip| internal_clip_matches(clip, shared));
        if internal_matches {
            let clip = self.image_clip.clone().unwrap();
            for item in &clip.items {
                if let Err(e) = self.save_image(store, target, &item.file_name, &item.bytes) {
                    shared.error(format!("粘贴图片失败：{e}；剪切源仍保留"));
                    return;
                }
            }
            if clip.cut {
                for item in &clip.items {
                    match self.delete_image_by_id(store, item.id) {
                        Ok(()) => {}
                        Err(e) if e == "图片不存在" => {}
                        Err(e) => {
                            shared.error(format!("清理剪切源图片失败：{e}"));
                            return;
                        }
                    }
                }
                shared.shared_clip = Default::default();
                self.image_clip = None;
            }
            shared.toast(format!("已粘贴 {} 张图片", clip.items.len()));
            return;
        }
        self.image_clip = None;

        if !shared.shared_clip.items.is_empty() {
            let clip = shared.shared_clip.clone();
            for item in &clip.items {
                if let Err(e) = self.save_image(store, target, &item.file_name, &item.bytes) {
                    shared.error(format!("粘贴共享图片失败：{e}；剪切源仍保留"));
                    return;
                }
            }
            if clip.cut {
                for item in &clip.items {
                    if let Some((_folder, image_id)) = item.source {
                        match store.delete_image_item(image_id) {
                            Ok(()) => {
                                shared.images_dirty = true;
                            }
                            Err(e) if e == "图片不存在" => {}
                            Err(e) => {
                                shared.error(format!("清理图片墙剪切源失败：{e}"));
                                return;
                            }
                        }
                    }
                }
                shared.shared_clip = Default::default();
            }
            shared.toast(format!("已粘贴 {} 张共享图片", clip.items.len()));
            return;
        }

        match widgets::clipboard_image() {
            Some(bytes) => match self.save_image(store, target, "clipboard.png", &bytes) {
                Ok(_) => shared.toast("已粘贴系统剪贴板图片"),
                Err(e) => shared.error(format!("粘贴图片失败：{e}")),
            },
            None => shared.error("剪贴板中没有图片；可先在灯箱复制，或在图片墙复制图片"),
        }
    }

    fn delete_image_by_id(&mut self, store: &Store, image_id: i64) -> Result<(), String> {
        let relative = db::delete_mindmap_node_image(&store.conn, image_id)?;
        let _ = fs::remove_file(db::images_root(&store.data_dir).join(&relative));
        self.textures.remove(&texture_key(&relative));
        self.image_data.remove(&relative);
        self.failed_images.remove(&relative);
        for images in self.images.values_mut() {
            images.retain(|image| image.id != image_id);
        }
        Ok(())
    }

    fn handle_shortcuts(
        &mut self,
        ctx: &egui::Context,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if self.lightbox.is_some()
            || self.delete_map.is_some()
            || self.renaming.is_some()
            || shared.settings_open
            || shared.restore_open
        {
            return;
        }
        let (copy, cut, paste_block, paste_image, delete) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::C) && i.modifiers.command && i.modifiers.shift,
                i.key_pressed(egui::Key::X) && i.modifiers.command && i.modifiers.shift,
                i.key_pressed(egui::Key::V) && i.modifiers.command && i.modifiers.shift,
                i.key_pressed(egui::Key::V) && i.modifiers.command && !i.modifiers.shift,
                i.key_pressed(egui::Key::Delete),
            )
        });
        if self.editing.is_some() {
            return;
        }
        if copy {
            self.copy_blocks(store, shared, false);
        } else if cut {
            self.copy_blocks(store, shared, true);
        } else if paste_block {
            self.paste_blocks(store, prefs, shared);
        } else if paste_image {
            self.paste_images(store, shared);
        } else if delete {
            self.delete_selection(store, prefs, shared);
        }
    }

    fn show_lightbox(&mut self, ctx: &egui::Context, store: &Store, shared: &mut UiState) {
        let Some(mut lb) = self.lightbox.take() else {
            return;
        };
        let images = self.images.get(&lb.node_id).cloned().unwrap_or_default();
        if images.is_empty() {
            return;
        }
        lb.index = lb.index.min(images.len() - 1);
        let current = images[lb.index].clone();
        let mut open = true;
        let mut action = 0;
        let mut step = 0_isize;
        let mut thumb = None;
        let viewport = ctx.screen_rect().size();
        egui::Window::new("思维节点图片")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([viewport.x * 0.86, viewport.y * 0.84])
            .min_size([520.0, 420.0])
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(images.len() > 1, egui::Button::new("‹ 上一张"))
                        .clicked()
                    {
                        step = -1;
                    }
                    ui.label(format!(
                        "{} / {} · {}",
                        lb.index + 1,
                        images.len(),
                        current.file_name
                    ));
                    if ui
                        .add_enabled(images.len() > 1, egui::Button::new("下一张 ›"))
                        .clicked()
                    {
                        step = 1;
                    }
                    ui.separator();
                    if ui.button("复制").clicked() {
                        action = 1;
                    }
                    if ui.button("剪切").clicked() {
                        action = 2;
                    }
                    if ui.button("删除").clicked() {
                        action = 3;
                    }
                    ui.separator();
                    if ui.button("−").clicked() {
                        lb.zoom = (lb.zoom / 1.2).clamp(0.2, 8.0);
                    }
                    ui.label(format!("{}%", (lb.zoom * 100.0).round() as i32));
                    if ui.button("＋").clicked() {
                        lb.zoom = (lb.zoom * 1.2).clamp(0.2, 8.0);
                    }
                    if ui.button("重置").clicked() {
                        lb.zoom = 1.0;
                        lb.pan = Vec2::ZERO;
                    }
                });
                ui.separator();
                let thumb_height = if images.len() > 1 { 78.0 } else { 4.0 };
                let stage_size = Vec2::new(
                    ui.available_width(),
                    (ui.available_height() - thumb_height).max(140.0),
                );
                let (stage, response) = ui.allocate_exact_size(stage_size, Sense::click_and_drag());
                let painter = ui.painter().with_clip_rect(stage);
                painter.rect_filled(stage, 6.0, crate::theme::PANEL);
                if response.dragged() {
                    lb.pan += response.drag_delta();
                }
                if response.double_clicked() {
                    lb.zoom = 1.0;
                    lb.pan = Vec2::ZERO;
                }
                let scroll = ui.input(|i| {
                    if response.hovered() {
                        i.raw_scroll_delta.y
                    } else {
                        0.0
                    }
                });
                if scroll != 0.0 {
                    lb.zoom = (lb.zoom * (scroll * 0.002).exp()).clamp(0.2, 8.0);
                }
                if let Some(texture) = self.texture_for(ctx, store, &current) {
                    let base = fit_size(texture.size_vec2(), stage.size() - Vec2::splat(24.0));
                    let rect = Rect::from_center_size(stage.center() + lb.pan, base * lb.zoom);
                    painter.image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    painter.text(
                        stage.center(),
                        egui::Align2::CENTER_CENTER,
                        "图片读取或解码失败",
                        FontId::proportional(16.0),
                        Color32::LIGHT_RED,
                    );
                }
                if images.len() > 1 {
                    egui::ScrollArea::horizontal()
                        .max_height(74.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (index, image) in images.iter().enumerate() {
                                    let (rect, response) = ui
                                        .allocate_exact_size(Vec2::new(76.0, 58.0), Sense::click());
                                    let selected = index == lb.index;
                                    ui.painter().rect_stroke(
                                        rect,
                                        4.0,
                                        Stroke::new(
                                            if selected { 2.5 } else { 1.0 },
                                            if selected {
                                                Color32::LIGHT_BLUE
                                            } else {
                                                Color32::DARK_GRAY
                                            },
                                        ),
                                        StrokeKind::Inside,
                                    );
                                    if let Some(texture) = self.texture_for(ctx, store, image) {
                                        let image_rect = fitted_image_rect(
                                            texture.size_vec2(),
                                            rect.shrink(3.0),
                                        );
                                        ui.painter().image(
                                            texture.id(),
                                            image_rect,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    }
                                    if response.clicked() {
                                        thumb = Some(index);
                                    }
                                }
                            });
                        });
                }
            });

        let (escape, left, right, plus, minus, reset) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals),
                i.key_pressed(egui::Key::Minus),
                i.key_pressed(egui::Key::Num0),
            )
        });
        if left {
            step -= 1;
        }
        if right {
            step += 1;
        }
        if plus {
            lb.zoom = (lb.zoom * 1.2).clamp(0.2, 8.0);
        }
        if minus {
            lb.zoom = (lb.zoom / 1.2).clamp(0.2, 8.0);
        }
        if reset {
            lb.zoom = 1.0;
            lb.pan = Vec2::ZERO;
        }
        if let Some(index) = thumb {
            if index != lb.index {
                lb.index = index;
                lb.zoom = 1.0;
                lb.pan = Vec2::ZERO;
            }
        }
        if step != 0 && images.len() > 1 {
            lb.index = wrapped_index(lb.index, step, images.len());
            lb.zoom = 1.0;
            lb.pan = Vec2::ZERO;
        }
        match action {
            1 | 2 => {
                if let Some(image) = images.get(lb.index).cloned() {
                    self.copy_image(store, shared, &image, action == 2);
                }
            }
            3 => {
                if let Some(image) = images.get(lb.index) {
                    match self.delete_image_by_id(store, image.id) {
                        Ok(()) => {
                            shared.toast("图片已删除");
                            let remaining = images.len() - 1;
                            if remaining == 0 {
                                open = false;
                            } else {
                                lb.index = lb.index.min(remaining - 1);
                                lb.zoom = 1.0;
                                lb.pan = Vec2::ZERO;
                            }
                        }
                        Err(e) => shared.error(format!("删除图片失败：{e}")),
                    }
                }
            }
            _ => {}
        }
        if open && !escape {
            self.lightbox = Some(lb);
        }
    }
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

fn texture_key(path: &str) -> String {
    format!("mindmap:{path}")
}

fn sort_maps(maps: &mut [db::Mindmap], order: &MapOrder) {
    maps.sort_by(|a, b| {
        let ao = order.get(&a.id.to_string());
        let bo = order.get(&b.id.to_string());
        match (ao, bo) {
            (Some(a_order), Some(b_order)) => a_order
                .cmp(b_order)
                .then(a.created_at.cmp(&b.created_at))
                .then(a.id.cmp(&b.id)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)),
        }
    });
}

fn reading_order(ay: f64, ax: f64, by: f64, bx: f64) -> std::cmp::Ordering {
    if (ay - by).abs() > 40.0 {
        ay.total_cmp(&by)
    } else {
        ax.total_cmp(&bx).then(ay.total_cmp(&by))
    }
}

fn world_to_screen(origin: Pos2, pan: Vec2, zoom: f32, point: Pos2) -> Pos2 {
    origin + pan + point.to_vec2() * zoom
}

fn screen_to_world(origin: Pos2, pan: Vec2, zoom: f32, point: Pos2) -> Pos2 {
    let local = (point - origin - pan) / zoom;
    Pos2::new(local.x, local.y)
}

fn zoom_around(pan: &mut Vec2, zoom: &mut f32, pointer: Pos2, origin: Pos2, factor: f32) {
    let world = screen_to_world(origin, *pan, *zoom, pointer);
    *zoom = clamp_zoom(*zoom * factor);
    *pan = pointer - origin - world.to_vec2() * *zoom;
}

fn screen_rect(origin: Pos2, pan: Vec2, zoom: f32, node: NodeBox) -> Rect {
    Rect::from_min_size(
        world_to_screen(origin, pan, zoom, Pos2::new(node.x, node.y)),
        Vec2::new(node.w, node.h) * zoom,
    )
}

fn fitted_view(boxes: &HashMap<i64, NodeBox>, viewport: Vec2) -> (Vec2, f32) {
    if boxes.is_empty() {
        return (Vec2::new(40.0, 40.0), 1.0);
    }
    let mut iter = boxes.values();
    let first = iter.next().unwrap().rect();
    let bounds = iter.fold(first, |rect, node| rect.union(node.rect()));
    let margin = 48.0;
    let zoom = ((viewport.x - margin * 2.0).max(1.0) / bounds.width().max(1.0))
        .min((viewport.y - margin * 2.0).max(1.0) / bounds.height().max(1.0))
        .min(1.2);
    let zoom = clamp_zoom(zoom);
    let pan = viewport / 2.0 - bounds.center().to_vec2() * zoom;
    (pan, zoom)
}

fn compute_boxes(
    ui: &egui::Ui,
    nodes: &[db::MindmapNode],
    images: &HashMap<i64, Vec<db::MindmapNodeImage>>,
    font_size: i64,
    editing: Option<&NodeEdit>,
) -> HashMap<i64, NodeBox> {
    let mut result = HashMap::new();
    for node in nodes {
        let has_image = images.get(&node.id).is_some_and(|v| !v.is_empty());
        let width = if has_image {
            IMAGE_NODE_WIDTH
        } else {
            NODE_WIDTH
        };
        let text_width = if has_image { 180.0 } else { NODE_WIDTH - 24.0 };
        let content = editing
            .filter(|edit| edit.id == node.id)
            .map(|edit| edit.text.as_str())
            .unwrap_or(&node.content);
        let galley = ui.fonts(|fonts| {
            fonts.layout(
                content.to_string(),
                FontId::proportional(font_size as f32),
                Color32::WHITE,
                text_width,
            )
        });
        let height = (galley.size().y + 26.0).max(if has_image {
            IMAGE_HEIGHT + 20.0
        } else {
            NODE_MIN_HEIGHT
        });
        result.insert(
            node.id,
            NodeBox {
                id: node.id,
                x: node.x as f32,
                y: node.y as f32,
                w: width,
                h: height,
            },
        );
    }
    result
}

fn fallback_boxes(
    nodes: &[db::MindmapNode],
    images: &HashMap<i64, Vec<db::MindmapNodeImage>>,
) -> HashMap<i64, NodeBox> {
    nodes
        .iter()
        .map(|node| {
            let has_image = images.get(&node.id).is_some_and(|v| !v.is_empty());
            (
                node.id,
                NodeBox {
                    id: node.id,
                    x: node.x as f32,
                    y: node.y as f32,
                    w: if has_image {
                        IMAGE_NODE_WIDTH
                    } else {
                        NODE_WIDTH
                    },
                    h: if has_image {
                        IMAGE_HEIGHT + 20.0
                    } else {
                        NODE_MIN_HEIGHT
                    },
                },
            )
        })
        .collect()
}

fn prune_groups(groups: &mut MindGroups, map_id: i64, live: &BTreeSet<i64>) -> bool {
    let key = map_id.to_string();
    let before = groups.get(&key).cloned();
    let mut seen = BTreeSet::new();
    let cleaned = groups
        .get(&key)
        .map(|map_groups| {
            map_groups
                .iter()
                .filter_map(|(gid, ids)| {
                    let mut unique = Vec::new();
                    for id in ids {
                        if live.contains(id) && seen.insert(*id) && !unique.contains(id) {
                            unique.push(*id);
                        }
                    }
                    (unique.len() >= 2).then(|| (gid.clone(), unique))
                })
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    if cleaned.is_empty() {
        groups.remove(&key);
    } else {
        groups.insert(key.clone(), cleaned);
    }
    before != groups.get(&key).cloned()
}

fn expand_selection(id: i64, groups: Option<&BTreeMap<String, Vec<i64>>>) -> BTreeSet<i64> {
    if let Some(ids) = groups.and_then(|groups| {
        groups
            .values()
            .find(|ids| ids.len() >= 2 && ids.contains(&id))
    }) {
        return ids.iter().copied().collect();
    }
    [id].into_iter().collect()
}

fn assign_group(groups: &mut MindGroups, map_id: i64, selected: &BTreeSet<i64>, gid: String) {
    let map_groups = groups.entry(map_id.to_string()).or_default();
    for ids in map_groups.values_mut() {
        ids.retain(|id| !selected.contains(id));
    }
    map_groups.retain(|_, ids| ids.len() >= 2);
    map_groups.insert(gid, selected.iter().copied().collect());
}

fn remove_selected_from_groups(
    groups: &mut MindGroups,
    map_id: i64,
    selected: &BTreeSet<i64>,
) -> bool {
    let key = map_id.to_string();
    let Some(map_groups) = groups.get_mut(&key) else {
        return false;
    };
    let before = map_groups.clone();
    for ids in map_groups.values_mut() {
        ids.retain(|id| !selected.contains(id));
    }
    map_groups.retain(|_, ids| ids.len() >= 2);
    let changed = before != *map_groups;
    if map_groups.is_empty() {
        groups.remove(&key);
    }
    changed
}

fn tidy_layout(
    nodes: &[db::MindmapNode],
    selected: &BTreeSet<i64>,
    boxes: &HashMap<i64, NodeBox>,
) -> Vec<(i64, f64, f64)> {
    let mut selected_nodes = nodes
        .iter()
        .filter(|n| selected.contains(&n.id))
        .collect::<Vec<_>>();
    if selected_nodes.len() < 2 {
        return Vec::new();
    }
    selected_nodes.sort_by(|a, b| reading_order(a.y, a.x, b.y, b.x));
    let cell_w = selected_nodes
        .iter()
        .filter_map(|n| boxes.get(&n.id))
        .map(|b| b.w)
        .fold(NODE_WIDTH, f32::max);
    let cell_h = selected_nodes
        .iter()
        .filter_map(|n| boxes.get(&n.id))
        .map(|b| b.h)
        .fold(NODE_MIN_HEIGHT, f32::max);
    let min_x = selected_nodes
        .iter()
        .map(|n| n.x)
        .fold(f64::INFINITY, f64::min);
    let min_y = selected_nodes
        .iter()
        .map(|n| n.y)
        .fold(f64::INFINITY, f64::min);
    let columns = (selected_nodes.len() as f32).sqrt().ceil() as usize;
    selected_nodes
        .iter()
        .enumerate()
        .map(|(index, node)| {
            (
                node.id,
                (min_x + (index % columns) as f64 * (cell_w as f64 + 24.0)).round(),
                (min_y + (index / columns) as f64 * (cell_h as f64 + 24.0)).round(),
            )
        })
        .collect()
}

fn normalize_blocks(blocks: &mut [ClipboardBlock]) {
    blocks.sort_by(|a, b| reading_order(a.y, a.x, b.y, b.x));
    let min_x = blocks.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
    let min_y = blocks.iter().map(|b| b.y).fold(f64::INFINITY, f64::min);
    if blocks.is_empty() {
        return;
    }
    for block in blocks {
        block.x -= min_x;
        block.y -= min_y;
    }
}

fn can_connect(edges: &[db::MindmapEdge], from: i64, to: i64) -> bool {
    from != to
        && !edges.iter().any(|edge| {
            (edge.from_id == from && edge.to_id == to) || (edge.from_id == to && edge.to_id == from)
        })
}

fn edge_curve(a: NodeBox, b: NodeBox, origin: Pos2, pan: Vec2, zoom: f32) -> [Pos2; 4] {
    let ac = a.center();
    let bc = b.center();
    let delta = bc - ac;
    let horizontal = delta.x.abs() >= delta.y.abs();
    let (aw, bw) = if horizontal {
        let ap = Pos2::new(if delta.x >= 0.0 { a.x + a.w } else { a.x }, ac.y);
        let bp = Pos2::new(if delta.x >= 0.0 { b.x } else { b.x + b.w }, bc.y);
        (ap, bp)
    } else {
        let ap = Pos2::new(ac.x, if delta.y >= 0.0 { a.y + a.h } else { a.y });
        let bp = Pos2::new(bc.x, if delta.y >= 0.0 { b.y } else { b.y + b.h });
        (ap, bp)
    };
    let a_screen = world_to_screen(origin, pan, zoom, aw);
    let b_screen = world_to_screen(origin, pan, zoom, bw);
    let control = if horizontal {
        Vec2::new(
            ((b_screen.x - a_screen.x).abs() * 0.5).max(36.0 * zoom),
            0.0,
        )
    } else {
        Vec2::new(
            0.0,
            ((b_screen.y - a_screen.y).abs() * 0.5).max(36.0 * zoom),
        )
    };
    let c1 =
        if (horizontal && b_screen.x >= a_screen.x) || (!horizontal && b_screen.y >= a_screen.y) {
            a_screen + control
        } else {
            a_screen - control
        };
    let c2 =
        if (horizontal && b_screen.x >= a_screen.x) || (!horizontal && b_screen.y >= a_screen.y) {
            b_screen - control
        } else {
            b_screen + control
        };
    [a_screen, c1, c2, b_screen]
}

fn bezier_point(points: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    Pos2::new(
        u * u * u * points[0].x
            + 3.0 * u * u * t * points[1].x
            + 3.0 * u * t * t * points[2].x
            + t * t * t * points[3].x,
        u * u * u * points[0].y
            + 3.0 * u * u * t * points[1].y
            + 3.0 * u * t * t * points[2].y
            + t * t * t * points[3].y,
    )
}

fn point_segment_distance(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length2 = ab.length_sq();
    if length2 <= f32::EPSILON {
        return point.distance(a);
    }
    let t = ((point - a).dot(ab) / length2).clamp(0.0, 1.0);
    point.distance(a + ab * t)
}

fn hit_edge(curves: &HashMap<i64, [Pos2; 4]>, pointer: Pos2) -> Option<i64> {
    let mut best = None;
    for (id, points) in curves {
        let mut previous = points[0];
        for step in 1..=32 {
            let current = bezier_point(points, step as f32 / 32.0);
            let distance = point_segment_distance(pointer, previous, current);
            if distance <= 9.0 && best.is_none_or(|(_, best_distance)| distance < best_distance) {
                best = Some((*id, distance));
            }
            previous = current;
        }
    }
    best.map(|(id, _)| id)
}

fn hit_node(
    boxes: &HashMap<i64, NodeBox>,
    origin: Rect,
    pan: Vec2,
    zoom: f32,
    pointer: Pos2,
) -> Option<i64> {
    let mut result = None;
    let mut best = f32::INFINITY;
    for node in boxes.values() {
        let rect = screen_rect(origin.min, pan, zoom, *node).expand(5.0);
        if rect.contains(pointer) {
            let distance = rect.center().distance_sq(pointer);
            if distance < best {
                best = distance;
                result = Some(node.id);
            }
        }
    }
    result
}

fn fit_size(original: Vec2, available: Vec2) -> Vec2 {
    if original.x <= 0.0 || original.y <= 0.0 {
        return Vec2::ZERO;
    }
    let scale = (available.x.max(1.0) / original.x).min(available.y.max(1.0) / original.y);
    original * scale
}

fn fitted_image_rect(original: Vec2, bounds: Rect) -> Rect {
    Rect::from_center_size(bounds.center(), fit_size(original, bounds.size()))
}

fn wrapped_index(index: usize, step: isize, len: usize) -> usize {
    (index as isize + step).rem_euclid(len as isize) as usize
}

fn internal_clip_matches(clip: &MindImageClipboard, shared: &UiState) -> bool {
    clip.cut == shared.shared_clip.cut
        && clip.items.len() == shared.shared_clip.items.len()
        && clip
            .items
            .iter()
            .zip(&shared.shared_clip.items)
            .all(|(a, b)| a.file_name == b.file_name && a.bytes == b.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 0.001, "{a} != {b}");
    }

    fn node(id: i64, x: f64, y: f64) -> db::MindmapNode {
        db::MindmapNode {
            id,
            map_id: 7,
            content: format!("节点 {id}"),
            x,
            y,
            created_at: id,
        }
    }

    fn edge(id: i64, from_id: i64, to_id: i64) -> db::MindmapEdge {
        db::MindmapEdge {
            id,
            map_id: 7,
            from_id,
            to_id,
        }
    }

    #[test]
    fn coordinate_roundtrip_and_pointer_anchored_zoom() {
        let origin = Pos2::new(130.0, 80.0);
        let pan = Vec2::new(-34.0, 57.0);
        let mut zoom = 0.72;
        let world = Pos2::new(412.0, -95.0);
        let screen = world_to_screen(origin, pan, zoom, world);
        let restored = screen_to_world(origin, pan, zoom, screen);
        close(restored.x, world.x);
        close(restored.y, world.y);

        let pointer = Pos2::new(511.0, 263.0);
        let anchored_world = screen_to_world(origin, pan, zoom, pointer);
        let mut new_pan = pan;
        zoom_around(&mut new_pan, &mut zoom, pointer, origin, 1.4);
        let after = world_to_screen(origin, new_pan, zoom, anchored_world);
        close(after.x, pointer.x);
        close(after.y, pointer.y);
        close(zoom, 1.008);
    }

    #[test]
    fn fitted_view_contains_all_content() {
        let boxes = [
            (
                1,
                NodeBox {
                    id: 1,
                    x: -100.0,
                    y: 20.0,
                    w: 210.0,
                    h: 80.0,
                },
            ),
            (
                2,
                NodeBox {
                    id: 2,
                    x: 500.0,
                    y: 300.0,
                    w: 210.0,
                    h: 100.0,
                },
            ),
        ]
        .into_iter()
        .collect();
        let (pan, zoom) = fitted_view(&boxes, Vec2::new(800.0, 600.0));
        let a = world_to_screen(Pos2::ZERO, pan, zoom, Pos2::new(-100.0, 20.0));
        let b = world_to_screen(Pos2::ZERO, pan, zoom, Pos2::new(710.0, 400.0));
        assert!(a.x >= 0.0 && a.y >= 0.0);
        assert!(b.x <= 800.0 && b.y <= 600.0);
        assert!((0.2..=1.2).contains(&zoom));
    }

    #[test]
    fn group_cleanup_expansion_and_exclusive_assignment() {
        let mut groups = MindGroups::new();
        groups.insert(
            "7".into(),
            BTreeMap::from([
                ("a".into(), vec![1, 1, 2, 99]),
                ("b".into(), vec![2, 3]),
                ("small".into(), vec![4]),
            ]),
        );
        let live = [1, 2, 3, 4].into_iter().collect();
        assert!(prune_groups(&mut groups, 7, &live));
        let map_groups = groups.get("7").unwrap();
        assert_eq!(map_groups.get("a"), Some(&vec![1, 2]));
        assert!(!map_groups.contains_key("b"));
        assert!(!map_groups.contains_key("small"));
        assert_eq!(
            expand_selection(1, Some(map_groups)),
            [1, 2].into_iter().collect()
        );

        assign_group(
            &mut groups,
            7,
            &[2, 3, 4].into_iter().collect(),
            "new".into(),
        );
        let map_groups = groups.get("7").unwrap();
        assert!(!map_groups.contains_key("a"));
        assert_eq!(map_groups.get("new"), Some(&vec![2, 3, 4]));

        let live = [3, 4].into_iter().collect();
        prune_groups(&mut groups, 7, &live);
        assert_eq!(groups.get("7").unwrap()["new"], vec![3, 4]);
        let live = [4].into_iter().collect();
        prune_groups(&mut groups, 7, &live);
        assert!(!groups.contains_key("7"));
    }

    #[test]
    fn tidy_grid_preserves_reading_order_and_avoids_overlap() {
        let nodes = vec![
            node(1, 500.0, 0.0),
            node(2, 0.0, 0.0),
            node(3, 30.0, 150.0),
            node(4, 450.0, 100.0),
        ];
        let boxes = nodes
            .iter()
            .map(|n| {
                (
                    n.id,
                    NodeBox {
                        id: n.id,
                        x: n.x as f32,
                        y: n.y as f32,
                        w: if n.id == 3 { 322.0 } else { 210.0 },
                        h: if n.id == 4 { 120.0 } else { 64.0 },
                    },
                )
            })
            .collect();
        let selected = [1, 2, 3, 4].into_iter().collect();
        let positions = tidy_layout(&nodes, &selected, &boxes);
        assert_eq!(
            positions.iter().map(|p| p.0).collect::<Vec<_>>(),
            vec![2, 1, 4, 3]
        );
        let rects = positions
            .iter()
            .map(|(id, x, y)| {
                let b = boxes[id];
                Rect::from_min_size(Pos2::new(*x as f32, *y as f32), Vec2::new(b.w, b.h))
            })
            .collect::<Vec<_>>();
        for (i, a) in rects.iter().enumerate() {
            for b in rects.iter().skip(i + 1) {
                assert!(!a.intersects(*b), "整理后仍有重叠：{a:?} / {b:?}");
            }
        }
    }

    #[test]
    fn block_clipboard_normalizes_offsets_without_losing_images() {
        let mut blocks = vec![
            ClipboardBlock {
                content: "右侧".into(),
                x: 430.0,
                y: 110.0,
                images: vec![
                    ClipboardImage {
                        file_name: "a.png".into(),
                        bytes: vec![1, 2],
                    },
                    ClipboardImage {
                        file_name: "b.jpg".into(),
                        bytes: vec![3, 4, 5],
                    },
                ],
            },
            ClipboardBlock {
                content: "左上".into(),
                x: 100.0,
                y: 80.0,
                images: vec![ClipboardImage {
                    file_name: "c.webp".into(),
                    bytes: vec![6],
                }],
            },
        ];
        normalize_blocks(&mut blocks);
        assert_eq!(blocks[0].content, "左上");
        assert_eq!((blocks[0].x, blocks[0].y), (0.0, 0.0));
        assert_eq!((blocks[1].x, blocks[1].y), (330.0, 30.0));
        assert_eq!(blocks[1].images.len(), 2);
        assert_eq!(blocks[1].images[1].bytes, vec![3, 4, 5]);
        assert!(normalize_blocks_is_stable(blocks));
    }

    fn normalize_blocks_is_stable(mut blocks: Vec<ClipboardBlock>) -> bool {
        let before = blocks.clone();
        normalize_blocks(&mut blocks);
        before == blocks
    }

    #[test]
    fn edge_validation_rejects_self_and_both_duplicate_directions() {
        let edges = vec![edge(1, 10, 20)];
        assert!(!can_connect(&edges, 10, 10));
        assert!(!can_connect(&edges, 10, 20));
        assert!(!can_connect(&edges, 20, 10));
        assert!(can_connect(&edges, 10, 30));
    }

    #[test]
    fn lightbox_navigation_wraps() {
        assert_eq!(wrapped_index(0, -1, 3), 2);
        assert_eq!(wrapped_index(2, 1, 3), 0);
        assert_eq!(wrapped_index(1, 1, 1), 0);
    }
}
