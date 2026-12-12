use crate::app::UiState;
use crate::db::{self, Folder, Task, TaskHistory};
use crate::layout::{find_free_rect, Rect as LayoutRect, GAP, TASK_MIN_HEIGHT, TASK_WIDTH};
use crate::prefs::Preferences;
use crate::store::Store;
use crate::widgets::{clipboard_text, confirm_dialog, set_clipboard_text};
use eframe::egui;
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

const DEFAULT_FOLDER_KEY: &str = "glassCanvas.defaultFolder";
const FOLDER_ORDER_KEY: &str = "glassCanvas.folderOrder";
const DIVIDER_KEY: &str = "glassCanvas.dividers";
const SCROLL_KEY: &str = "glassCanvas.scroll";
const DONE_SORT_KEY: &str = "glassCanvas.doneSort";
const ALIGN_KEY: &str = "glassCanvas.alignModeByFolder";
const STICKY_VIEW_KEY: &str = "glassCanvas.stickyViewMode";
const DONE_VISIBLE_KEY: &str = "glassCanvas.doneVisible";
const DONE_PAGE_SIZE: usize = 20;
const MIN_REVIEW_HEIGHT: f32 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Todo,
    Review,
    Done,
}

impl Stage {
    fn parse(value: &str) -> Self {
        match value {
            db::STAGE_REVIEW => Self::Review,
            db::STAGE_DONE => Self::Done,
            _ => Self::Todo,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Todo => db::STAGE_TODO,
            Self::Review => db::STAGE_REVIEW,
            Self::Done => db::STAGE_DONE,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Todo => Self::Review,
            Self::Review => Self::Done,
            Self::Done => Self::Todo,
        }
    }

    fn from_drop(center_y: f32, done_y: f32, review_y: f32) -> Self {
        if center_y < done_y {
            Self::Done
        } else if center_y < review_y {
            Self::Review
        } else {
            Self::Todo
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Todo => "待完成",
            Self::Review => "待确认",
            Self::Done => "已完成",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Todo => "? 待确认",
            Self::Review => "✓ 完成",
            Self::Done => "↩ 恢复",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StickyView {
    Wall,
    List,
}

impl StickyView {
    fn parse(value: &str) -> Self {
        if value == "list" {
            Self::List
        } else {
            Self::Wall
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Wall => "wall",
            Self::List => "list",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
struct DividerPosition {
    #[serde(rename = "doneY", alias = "done_y")]
    done_y: f32,
    #[serde(rename = "reviewY", alias = "review_y")]
    review_y: f32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
struct ScrollPosition {
    x: f32,
    y: f32,
}

#[derive(Debug, Clone)]
struct EditorState {
    task_id: i64,
    title: String,
    draft: String,
    original: String,
    sticky: bool,
    is_new: bool,
    focus_pending: bool,
    show_history: bool,
    history: Vec<TaskHistory>,
}

#[derive(Debug, Clone)]
struct CalendarState {
    task_id: i64,
    draft: String,
}

#[derive(Debug, Clone, Copy)]
struct DragState {
    task_id: i64,
    original_stage: Stage,
}

#[derive(Debug, Clone)]
enum Command {
    SelectFolder(i64),
    CreateFolder,
    RenameFolder(i64, String),
    DeleteFolder(i64),
    SetDefaultFolder(i64),
    MoveFolder(i64, isize),
    NewTask {
        x: f32,
        y: f32,
        content: String,
        edit: bool,
    },
    PasteTasks {
        text: String,
        x: f32,
        y: f32,
    },
    EditTask(i64, bool),
    SaveEditor(EditorState),
    CancelEditor(EditorState),
    SetStage(i64, Stage),
    FinishDrag(i64),
    DeleteTask(i64),
    CopyTask(i64),
    MoveTaskFolder(i64, i64),
    OpenCalendar(i64),
    SaveCalendar(i64, Option<String>),
    AlignChanged(bool),
    SaveDividers,
    SaveQuickNote,
    SaveQuickNoteView,
    MoveSticky(i64, isize),
    ResetDoneSort,
    LoadMoreDone,
}

pub struct TasksState {
    folders: Vec<Folder>,
    tasks: Vec<Task>,
    active_folder: Option<i64>,
    initialized: bool,
    deferred_errors: Vec<String>,
    selected_task: Option<i64>,
    commands: Vec<Command>,

    renaming_folder: Option<i64>,
    rename_buffer: String,
    rename_focus: bool,
    confirm_delete_folder: Option<i64>,
    confirm_delete_task: Option<i64>,
    folder_order: HashMap<String, i64>,
    default_folder: Option<i64>,

    editor: Option<EditorState>,
    calendar: Option<CalendarState>,
    quick_open: bool,
    quick_title: String,
    quick_body: String,
    quick_focus: bool,

    dividers: HashMap<i64, DividerPosition>,
    done_line: f32,
    review_line: f32,
    done_sort: HashMap<i64, String>,
    done_visible: HashMap<i64, usize>,
    align_by_folder: HashMap<i64, bool>,
    align_backups: HashMap<i64, HashMap<i64, (f64, f64)>>,
    card_sizes: HashMap<i64, Vec2>,
    dragging: Option<DragState>,

    sticky_view: StickyView,
    sticky_query: String,

    scroll_positions: HashMap<i64, ScrollPosition>,
    pending_scroll: Option<Vec2>,
    last_scroll: Vec2,
    scroll_dirty: bool,
    scroll_changed_at: Option<Instant>,
    canvas_origin: Option<Pos2>,
    canvas_viewport: Option<Rect>,
}

impl TasksState {
    pub fn new(store: &Store, prefs: &Preferences) -> Self {
        let mut deferred_errors = Vec::new();
        let folders = match store.folders() {
            Ok(folders) => folders,
            Err(error) => {
                deferred_errors.push(format!("读取任务夹失败：{error}"));
                Vec::new()
            }
        };
        let default_folder = prefs.get_string(DEFAULT_FOLDER_KEY, "").parse::<i64>().ok();
        let active_folder = default_folder
            .filter(|id| folders.iter().any(|folder| folder.id == *id))
            .or_else(|| {
                folders
                    .iter()
                    .find(|folder| !is_sticky_folder(folder))
                    .map(|folder| folder.id)
            })
            .or_else(|| folders.first().map(|folder| folder.id));
        let tasks = match active_folder {
            Some(id) => match store.tasks(id) {
                Ok(tasks) => tasks,
                Err(error) => {
                    deferred_errors.push(format!("读取任务失败：{error}"));
                    Vec::new()
                }
            },
            None => Vec::new(),
        };
        let pending_scroll = active_folder.and_then(|id| {
            load_scroll_positions(prefs)
                .get(&id)
                .map(|position| Vec2::new(position.x, position.y))
        });
        let last_scroll = pending_scroll.unwrap_or(Vec2::ZERO);
        Self {
            folders,
            tasks,
            active_folder,
            initialized: false,
            deferred_errors,
            selected_task: None,
            commands: Vec::new(),
            renaming_folder: None,
            rename_buffer: String::new(),
            rename_focus: false,
            confirm_delete_folder: None,
            confirm_delete_task: None,
            folder_order: prefs.get_json(FOLDER_ORDER_KEY).unwrap_or_default(),
            default_folder,
            editor: None,
            calendar: None,
            quick_open: false,
            quick_title: String::new(),
            quick_body: String::new(),
            quick_focus: false,
            dividers: load_dividers(prefs),
            done_line: 120.0,
            review_line: 260.0,
            done_sort: prefs.get_json(DONE_SORT_KEY).unwrap_or_default(),
            done_visible: load_done_visible(prefs),
            align_by_folder: load_align_modes(prefs),
            align_backups: HashMap::new(),
            card_sizes: HashMap::new(),
            dragging: None,
            sticky_view: StickyView::parse(&prefs.get_string(STICKY_VIEW_KEY, "wall")),
            sticky_query: String::new(),
            scroll_positions: load_scroll_positions(prefs),
            pending_scroll,
            last_scroll,
            scroll_dirty: false,
            scroll_changed_at: None,
            canvas_origin: None,
            canvas_viewport: None,
        }
    }

    pub fn open_quick_note(&mut self) {
        self.quick_open = true;
        self.quick_title.clear();
        self.quick_body.clear();
        self.quick_focus = true;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if !self.deferred_errors.is_empty() {
            shared.error(self.deferred_errors.join("；"));
            self.deferred_errors.clear();
        }
        if !self.initialized {
            self.initialized = true;
            self.ensure_initial_folders(store, shared);
        }
        if let Some(selected) = self.selected_task {
            if !self.tasks.iter().any(|task| task.id == selected) {
                self.selected_task = None;
            }
        }

        let available = ui.available_size();
        let sidebar_width = 216.0_f32.min((available.x * 0.32).max(170.0));
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(sidebar_width, available.y),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::Frame::new()
                        .fill(crate::theme::PANEL)
                        .stroke(egui::Stroke::new(1.0, crate::theme::BORDER_SOFT))
                        .corner_radius(16.0)
                        .shadow(crate::theme::panel_shadow())
                        .inner_margin(egui::Margin::symmetric(10, 10))
                        .show(ui, |ui| {
                            ui.set_width(sidebar_width - 24.0);
                            ui.set_min_height(available.y - 24.0);
                            self.show_sidebar(ui);
                        });
                },
            );
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(
                Vec2::new((available.x - sidebar_width - 22.0).max(280.0), available.y),
                egui::Layout::top_down(egui::Align::Min),
                |ui| self.show_current_folder(ui, store, prefs, shared),
            );
        });

        self.show_dialogs(ui.ctx());
        self.handle_shortcuts(ui.ctx());
        if ui.ctx().input(|input| input.viewport().close_requested()) {
            self.save_scroll(prefs, shared, true);
        }

        let commands = std::mem::take(&mut self.commands);
        for command in commands {
            self.apply(command, store, prefs, shared);
        }
    }

    fn ensure_initial_folders(&mut self, store: &mut Store, shared: &mut UiState) {
        if !self.folders.iter().any(|folder| !is_sticky_folder(folder)) {
            match db::create_folder(&store.conn, "我的任务") {
                Ok(folder) => self.folders.push(folder),
                Err(error) => shared.error(format!("创建默认任务夹失败：{error}")),
            }
        }
        if !self.folders.iter().any(is_sticky_folder) {
            match db::create_folder(&store.conn, "速记夹") {
                Ok(folder) => self.folders.push(folder),
                Err(error) => shared.error(format!("创建速记夹失败：{error}")),
            }
        }
        self.refresh_folders(store, shared);
        if self.active_folder.is_none()
            || !self
                .folders
                .iter()
                .any(|folder| Some(folder.id) == self.active_folder)
        {
            self.active_folder = self
                .default_folder
                .filter(|id| self.folders.iter().any(|folder| folder.id == *id))
                .or_else(|| {
                    self.folders
                        .iter()
                        .find(|folder| !is_sticky_folder(folder))
                        .map(|folder| folder.id)
                })
                .or_else(|| self.folders.first().map(|folder| folder.id));
            self.pending_scroll = self.active_folder.and_then(|id| {
                self.scroll_positions
                    .get(&id)
                    .map(|position| Vec2::new(position.x, position.y))
            });
        }
        self.reload_tasks(store, shared);
    }

    fn refresh_folders(&mut self, store: &Store, shared: &mut UiState) {
        match store.folders() {
            Ok(folders) => self.folders = folders,
            Err(error) => shared.error(format!("刷新任务夹失败：{error}")),
        }
    }

    fn reload_tasks(&mut self, store: &Store, shared: &mut UiState) {
        let Some(folder_id) = self.active_folder else {
            self.tasks.clear();
            return;
        };
        match store.tasks(folder_id) {
            Ok(tasks) => self.tasks = tasks,
            Err(error) => shared.error(format!("读取任务失败：{error}")),
        }
    }

    fn active_folder(&self) -> Option<&Folder> {
        self.active_folder
            .and_then(|id| self.folders.iter().find(|folder| folder.id == id))
    }

    fn active_is_sticky(&self) -> bool {
        self.active_folder().is_some_and(is_sticky_folder)
    }

    fn align_enabled(&self) -> bool {
        self.active_folder
            .and_then(|id| self.align_by_folder.get(&id).copied())
            .unwrap_or(false)
    }

    fn show_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        if ui
            .add(
                egui::Button::new(
                    egui::RichText::new("＋ 新建任务夹")
                        .size(13.0)
                        .color(crate::theme::TEXT),
                )
                .fill(crate::theme::SURFACE)
                .stroke(egui::Stroke::new(1.0, crate::theme::BORDER_SOFT))
                .corner_radius(9.0)
                .min_size(Vec2::new(ui.available_width() - 8.0, 32.0)),
            )
            .clicked()
        {
            self.commands.push(Command::CreateFolder);
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("任务夹").strong());
        ui.label(
            egui::RichText::new("双击名称重命名；↑↓ 调整顺序")
                .small()
                .weak(),
        );
        ui.separator();

        let ordered = ordered_folders(&self.folders, &self.folder_order);
        let normal_ids: Vec<i64> = ordered
            .iter()
            .filter(|folder| !is_sticky_folder(folder))
            .map(|folder| folder.id)
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("task-folder-list")
            .show(ui, |ui| {
                for folder in ordered {
                    let sticky = is_sticky_folder(&folder);
                    let selected = self.active_folder == Some(folder.id);
                    let pending = (folder.total - folder.completed).max(0);
                    let frame = egui::Frame::new()
                        .fill(crate::theme::row_fill(selected, false))
                        .corner_radius(9.0)
                        .inner_margin(egui::Margin::symmetric(8, 5));
                    frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(if sticky { "📝" } else { "📋" })
                                    .size(13.0)
                                    .color(crate::theme::TEXT_FAINT),
                            );

                            if self.renaming_folder == Some(folder.id) {
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut self.rename_buffer)
                                        .id(egui::Id::new(("folder-rename", folder.id)))
                                        .desired_width(90.0),
                                );
                                if self.rename_focus {
                                    response.request_focus();
                                    self.rename_focus = false;
                                }
                                let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                                let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                                if escape {
                                    self.renaming_folder = None;
                                } else if enter || response.lost_focus() {
                                    self.commands.push(Command::RenameFolder(
                                        folder.id,
                                        self.rename_buffer.clone(),
                                    ));
                                }
                            } else {
                                let name = if pending > 0 {
                                    format!("{}  ({pending})", folder.name)
                                } else {
                                    folder.name.clone()
                                };
                                let response = ui.selectable_label(selected, name);
                                response.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::WidgetType::SelectableLabel,
                                        true,
                                        selected,
                                        format!("选择任务夹：{}", folder.name),
                                    )
                                });
                                if response.clicked() {
                                    self.commands.push(Command::SelectFolder(folder.id));
                                }
                                if response.double_clicked() && !sticky {
                                    self.renaming_folder = Some(folder.id);
                                    self.rename_buffer = folder.name.clone();
                                    self.rename_focus = true;
                                }
                                response.context_menu(|ui| {
                                    if !sticky && ui.button("重命名").clicked() {
                                        self.renaming_folder = Some(folder.id);
                                        self.rename_buffer = folder.name.clone();
                                        self.rename_focus = true;
                                        ui.close_menu();
                                    }
                                    if ui.button("设为默认任务夹").clicked() {
                                        self.commands.push(Command::SetDefaultFolder(folder.id));
                                        ui.close_menu();
                                    }
                                    if !sticky && ui.button("删除任务夹").clicked() {
                                        self.confirm_delete_folder = Some(folder.id);
                                        ui.close_menu();
                                    }
                                });
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let star = if self.default_folder == Some(folder.id) {
                                        "★"
                                    } else {
                                        "☆"
                                    };
                                    let response =
                                        ui.small_button(star).on_hover_text("设为默认任务夹");
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            format!("设为默认任务夹：{}", folder.name),
                                        )
                                    });
                                    if response.clicked() {
                                        self.commands.push(Command::SetDefaultFolder(folder.id));
                                    }
                                },
                            );
                        });
                        if selected && !sticky {
                            let index = normal_ids
                                .iter()
                                .position(|id| *id == folder.id)
                                .unwrap_or(0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(index > 0, egui::Button::new("↑").small())
                                    .on_hover_text("上移任务夹")
                                    .clicked()
                                {
                                    self.commands.push(Command::MoveFolder(folder.id, -1));
                                }
                                if ui
                                    .add_enabled(
                                        index + 1 < normal_ids.len(),
                                        egui::Button::new("↓").small(),
                                    )
                                    .on_hover_text("下移任务夹")
                                    .clicked()
                                {
                                    self.commands.push(Command::MoveFolder(folder.id, 1));
                                }
                                if ui.small_button("✏").on_hover_text("重命名").clicked() {
                                    self.renaming_folder = Some(folder.id);
                                    self.rename_buffer = folder.name.clone();
                                    self.rename_focus = true;
                                }
                                if ui.small_button("×").on_hover_text("删除任务夹").clicked()
                                {
                                    self.confirm_delete_folder = Some(folder.id);
                                }
                            });
                        }
                    });
                    ui.add_space(2.0);
                }
            });
    }

    fn show_current_folder(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(folder) = self.active_folder().cloned() else {
            ui.centered_and_justified(|ui| {
                ui.label("没有可用任务夹，请新建任务夹");
            });
            return;
        };
        let sticky = is_sticky_folder(&folder);
        egui::Frame::new()
            .fill(crate::theme::PANEL)
            .inner_margin(egui::Margin::symmetric(14, 8))
            .show(ui, |ui| {
                if sticky {
                    self.show_sticky_header(ui, &folder);
                } else {
                    self.show_normal_header(ui, &folder, prefs, shared);
                }
            });
        ui.separator();
        self.show_selection_toolbar(ui);
        if sticky {
            self.show_sticky(ui, prefs, shared);
        } else {
            self.show_normal(ui, store, prefs, shared);
        }
    }

    fn show_normal_header(
        &mut self,
        ui: &mut egui::Ui,
        folder: &Folder,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let todo = self
            .tasks
            .iter()
            .filter(|task| Stage::parse(&task.stage) == Stage::Todo)
            .count();
        let review = self
            .tasks
            .iter()
            .filter(|task| Stage::parse(&task.stage) == Stage::Review)
            .count();
        let done = self
            .tasks
            .iter()
            .filter(|task| Stage::parse(&task.stage) == Stage::Done)
            .count();
        ui.horizontal_wrapped(|ui| {
            ui.heading(
                egui::RichText::new(&folder.name)
                    .size(21.0)
                    .strong()
                    .color(crate::theme::TEXT),
            );
            ui.label(
                egui::RichText::new(format!(
                    "待完成 {todo} · 待确认 {review} · 已完成 {done} · 共 {}",
                    self.tasks.len()
                ))
                .weak(),
            );
            if ui
                .button("＋ 新建")
                .on_hover_text("在待完成区新建任务")
                .clicked()
            {
                self.commands.push(Command::NewTask {
                    x: 20.0,
                    y: self.review_line + 24.0,
                    content: String::new(),
                    edit: true,
                });
            }
            let mut align = self.align_enabled();
            if ui
                .checkbox(&mut align, "靠左对齐")
                .on_hover_text("开启后纵向排列；关闭后恢复之前的位置")
                .changed()
            {
                self.commands.push(Command::AlignChanged(align));
            }
            if self
                .active_folder
                .and_then(|id| self.done_sort.get(&id))
                .is_some_and(|mode| mode == "manual")
            {
                if ui.small_button("已完成按日期重排").clicked() {
                    self.commands.push(Command::ResetDoneSort);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(
                    "双击空白新建 · Ctrl/⌘+V 多行批量粘贴 · 拖动跨分界线改变阶段 · 双击卡片编辑",
                )
                .small()
                .weak(),
            );
        });
        let Some(folder_id) = self.active_folder else {
            return;
        };
        let total_done = self
            .tasks
            .iter()
            .filter(|task| Stage::parse(&task.stage) == Stage::Done)
            .count();
        let visible = self
            .done_visible
            .get(&folder_id)
            .copied()
            .unwrap_or(DONE_PAGE_SIZE)
            .min(total_done);
        if visible < total_done {
            if ui
                .small_button(format!("加载更早的已完成（当前 {visible}/{total_done}）"))
                .clicked()
            {
                self.commands.push(Command::LoadMoreDone);
            }
        }
        if self.done_visible.contains_key(&folder_id) && total_done <= DONE_PAGE_SIZE {
            self.done_visible.remove(&folder_id);
            save_done_visible(prefs, shared, &self.done_visible);
        }
    }

    fn show_sticky_header(&mut self, ui: &mut egui::Ui, folder: &Folder) {
        let query = self.sticky_query.trim().to_lowercase();
        let hit = self
            .tasks
            .iter()
            .filter(|task| sticky_matches(task, &query))
            .count();
        ui.horizontal_wrapped(|ui| {
            ui.heading(
                egui::RichText::new(&folder.name)
                    .size(21.0)
                    .strong()
                    .color(crate::theme::TEXT),
            );
            if query.is_empty() {
                ui.label(format!("{} 张便签", self.tasks.len()));
            } else {
                ui.label(format!("{hit} / {} 张便签", self.tasks.len()));
            }
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.sticky_query)
                    .id(egui::Id::new("sticky-search"))
                    .hint_text("搜索标题或正文…")
                    .desired_width(180.0),
            );
            if search.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                self.sticky_query.clear();
            }
            if !self.sticky_query.is_empty()
                && ui.small_button("×").on_hover_text("清空搜索").clicked()
            {
                self.sticky_query.clear();
            }
            if ui
                .selectable_label(self.sticky_view == StickyView::Wall, "墙")
                .clicked()
            {
                self.sticky_view = StickyView::Wall;
                self.commands.push(Command::SaveQuickNoteView);
            }
            if ui
                .selectable_label(self.sticky_view == StickyView::List, "≡ 列表")
                .clicked()
            {
                self.sticky_view = StickyView::List;
                self.commands.push(Command::SaveQuickNoteView);
            }
            if ui
                .button("＋")
                .on_hover_text("新建便签（Ctrl/⌘+Q）")
                .clicked()
            {
                self.open_quick_note();
            }
        });
        ui.label(
            egui::RichText::new("便签使用“### 标题 + 空行 + 正文”保存；↑↓ 可排序，双击可编辑正文")
                .small()
                .weak(),
        );
    }

    fn show_selection_toolbar(&mut self, ui: &mut egui::Ui) {
        let Some(selected) = self.selected_task else {
            return;
        };
        let Some(task) = self.tasks.iter().find(|task| task.id == selected).cloned() else {
            return;
        };
        egui::Frame::new()
            .fill(crate::theme::SURFACE)
            .stroke(egui::Stroke::new(1.0, crate::theme::BORDER_SOFT))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("已选择 1 项").strong());
                    if ui.small_button("复制").on_hover_text("Ctrl/⌘+C").clicked() {
                        self.commands.push(Command::CopyTask(task.id));
                    }
                    if ui.small_button("编辑").clicked() {
                        self.commands.push(Command::EditTask(task.id, false));
                    }
                    if ui.small_button("历史").clicked() {
                        self.commands.push(Command::EditTask(task.id, true));
                    }
                    if !self.active_is_sticky() && ui.small_button("日历日期").clicked() {
                        self.commands.push(Command::OpenCalendar(task.id));
                    }
                    let current = self.active_folder;
                    egui::ComboBox::from_id_salt(("move-task", task.id))
                        .selected_text("移动到其他任务夹")
                        .show_ui(ui, |ui| {
                            for folder in self.folders.clone() {
                                if Some(folder.id) == current {
                                    continue;
                                }
                                if ui.selectable_label(false, &folder.name).clicked() {
                                    self.commands
                                        .push(Command::MoveTaskFolder(task.id, folder.id));
                                    ui.close_menu();
                                }
                            }
                        });
                    if ui.small_button("取消选择").clicked() {
                        self.selected_task = None;
                    }
                });
            });
    }

    fn show_normal(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        self.prepare_normal_layout(ui, store, prefs, shared);
        let viewport = ui.available_size();
        let folder_id = self.active_folder.unwrap_or(0);
        let mut board_width = viewport.x.max(320.0);
        let mut board_height = (self.review_line + 700.0).max(viewport.y);
        let visible_done = self.visible_done_ids();
        for task in &self.tasks {
            if Stage::parse(&task.stage) == Stage::Done && !visible_done.contains(&task.id) {
                continue;
            }
            let size = self
                .card_sizes
                .get(&task.id)
                .copied()
                .unwrap_or(Vec2::new(TASK_WIDTH, 96.0));
            board_width = board_width.max(task.x as f32 + size.x + 40.0);
            board_height = board_height.max(task.y as f32 + size.y + 800.0);
        }

        let restore = self.pending_scroll.take();
        let mut area = egui::ScrollArea::both()
            .id_salt(("task-canvas", folder_id))
            .auto_shrink([false, false]);
        if let Some(offset) = restore {
            area = area
                .vertical_scroll_offset(offset.y)
                .horizontal_scroll_offset(offset.x);
            self.last_scroll = offset;
        }
        let output = area.show(ui, |ui| {
            let (background, painter) =
                ui.allocate_painter(Vec2::new(board_width, board_height), Sense::click());
            self.canvas_origin = Some(background.rect.min);
            self.canvas_viewport = Some(background.rect);
            if background.clicked() {
                self.selected_task = None;
            }
            let blank_double = if background.double_clicked() {
                background.interact_pointer_pos()
            } else {
                None
            };
            let origin = background.rect.min;
            let done_y = origin.y + self.done_line;
            let review_y = origin.y + self.review_line;
            paint_divider(
                ui,
                &painter,
                origin.x,
                origin.x + board_width,
                done_y,
                &format!("已完成 · 拖到这里上方 ({})", self.stage_count(Stage::Done)),
            );
            paint_divider(
                ui,
                &painter,
                origin.x,
                origin.x + board_width,
                review_y,
                &format!(
                    "待确认 ({}) / 待完成 ({})",
                    self.stage_count(Stage::Review),
                    self.stage_count(Stage::Todo)
                ),
            );
            self.divider_handle(ui, origin, board_width, self.done_line, true);
            self.divider_handle(ui, origin, board_width, self.review_line, false);

            if self.tasks.is_empty() {
                painter.text(
                    Pos2::new(origin.x + 28.0, self.review_line + origin.y + 70.0),
                    egui::Align2::LEFT_TOP,
                    "双击空白处新建任务\n拖动卡片自由摆放，或拖到分界线切换阶段",
                    FontId::proportional(16.0),
                    ui.visuals().weak_text_color(),
                );
            }

            let snapshots = self.tasks.clone();
            let mut hovered_card = false;
            for snapshot in snapshots {
                if Stage::parse(&snapshot.stage) == Stage::Done
                    && !visible_done.contains(&snapshot.id)
                {
                    continue;
                }
                self.normal_card(ui, &painter, origin, snapshot, &mut hovered_card);
            }
            if let Some(pointer) = blank_double {
                if !hovered_card {
                    let point = pointer - origin;
                    self.commands.push(Command::NewTask {
                        x: point.x.max(16.0),
                        y: (point.y + 1.0).max(self.review_line + 24.0),
                        content: String::new(),
                        edit: true,
                    });
                }
            }
        });
        self.canvas_viewport = Some(output.inner_rect);
        self.note_scroll(output.state.offset, prefs, shared);
    }

    fn normal_card(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        origin: Pos2,
        snapshot: Task,
        hovered_card: &mut bool,
    ) {
        let id = snapshot.id;
        let mut task = self
            .tasks
            .iter()
            .find(|task| task.id == id)
            .cloned()
            .unwrap_or(snapshot);
        let size = self
            .card_sizes
            .get(&id)
            .copied()
            .unwrap_or(Vec2::new(TASK_WIDTH, 96.0));
        let initial_rect =
            Rect::from_min_size(origin + Vec2::new(task.x as f32, task.y as f32), size);
        let response = ui.interact(
            initial_rect,
            egui::Id::new(("task-card", id)),
            Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("任务卡片：{}", task.content),
            )
        });
        *hovered_card |= response.hovered();
        if response.clicked() {
            self.selected_task = Some(id);
        }
        if response.double_clicked() {
            self.commands.push(Command::EditTask(id, false));
        }
        if response.drag_started() {
            self.dragging = Some(DragState {
                task_id: id,
                original_stage: Stage::parse(&task.stage),
            });
            self.selected_task = Some(id);
        }
        if response.dragged() {
            let delta = response.drag_delta();
            if let Some(current) = self.tasks.iter_mut().find(|current| current.id == id) {
                current.x = (current.x as f32 + delta.x).max(8.0) as f64;
                current.y = (current.y as f32 + delta.y).max(8.0) as f64;
                task = current.clone();
            }
        }
        if response.drag_stopped() {
            self.commands.push(Command::FinishDrag(id));
        }

        response.context_menu(|ui| {
            ui.label(format!("当前：{}", Stage::parse(&task.stage).label()));
            ui.separator();
            if ui.button("编辑").clicked() {
                self.commands.push(Command::EditTask(id, false));
                ui.close_menu();
            }
            if ui.button("复制内容").clicked() {
                self.commands.push(Command::CopyTask(id));
                ui.close_menu();
            }
            if ui.button("编辑历史").clicked() {
                self.commands.push(Command::EditTask(id, true));
                ui.close_menu();
            }
            if ui.button("设置日历日期").clicked() {
                self.commands.push(Command::OpenCalendar(id));
                ui.close_menu();
            }
            ui.separator();
            for stage in [Stage::Todo, Stage::Review, Stage::Done] {
                if Stage::parse(&task.stage) != stage
                    && ui.button(format!("移动到「{}」", stage.label())).clicked()
                {
                    self.commands.push(Command::SetStage(id, stage));
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button("删除任务").clicked() {
                self.confirm_delete_task = Some(id);
                ui.close_menu();
            }
        });

        let rect = Rect::from_min_size(origin + Vec2::new(task.x as f32, task.y as f32), size);
        let stage = Stage::parse(&task.stage);
        let selected = self.selected_task == Some(id);
        let fill = match stage {
            Stage::Review => crate::theme::WARN_SOFT,
            _ => crate::theme::SURFACE,
        };
        let fill = if !selected && ui.rect_contains_pointer(rect) {
            crate::theme::SURFACE_HOVER
        } else {
            fill
        };
        let stroke = if selected {
            egui::Stroke::new(1.5, crate::theme::ACCENT)
        } else {
            egui::Stroke::new(1.0, crate::theme::BORDER_SOFT)
        };
        crate::theme::paint_shadow(painter, rect, 12.0);
        painter.rect(rect, 12.0, fill, stroke, StrokeKind::Inside);
        let text_color = if stage == Stage::Done {
            crate::theme::TEXT_MUTED
        } else if stage == Stage::Review {
            Color32::from_rgb(92, 78, 44)
        } else {
            crate::theme::TEXT
        };
        let galley = ui.fonts(|fonts| {
            fonts.layout(
                task.content.clone(),
                FontId::proportional(14.0),
                text_color,
                TASK_WIDTH - 20.0,
            )
        });
        painter.galley(
            Pos2::new(rect.left() + 10.0, rect.top() + 9.0),
            galley.clone(),
            text_color,
        );
        let meta_y = rect.top() + 14.0 + galley.size().y;
        let mut meta = format_time(task.created_at);
        if let Some(date) = &task.calendar_date {
            meta.push_str(&format!("  ·  📅 {date}"));
        }
        painter.text(
            Pos2::new(rect.left() + 10.0, meta_y),
            egui::Align2::LEFT_TOP,
            meta,
            FontId::proportional(11.0),
            crate::theme::TEXT_FAINT,
        );

        let button_y = rect.bottom() - 27.0;
        let stage_button =
            ui.put(
                Rect::from_min_size(
                    Pos2::new(rect.left() + 8.0, button_y),
                    Vec2::new(76.0, 22.0),
                ),
                egui::Button::new(egui::RichText::new(stage.action()).size(12.0).color(
                    match stage {
                        Stage::Done => Color32::from_rgb(27, 127, 58),
                        Stage::Review => Color32::from_rgb(138, 100, 0),
                        Stage::Todo => crate::theme::ACCENT,
                    },
                ))
                .fill(match stage {
                    Stage::Done => Color32::from_rgb(232, 247, 236),
                    Stage::Review => Color32::from_rgb(255, 238, 199),
                    Stage::Todo => crate::theme::ACCENT_SOFT,
                })
                .stroke(egui::Stroke::new(
                    1.0,
                    match stage {
                        Stage::Done => Color32::from_rgb(52, 199, 89).gamma_multiply(0.35),
                        Stage::Review => Color32::from_rgb(240, 185, 58).gamma_multiply(0.55),
                        Stage::Todo => crate::theme::ACCENT.gamma_multiply(0.30),
                    },
                ))
                .corner_radius(7.0),
            );
        if stage_button
            .on_hover_text(format!("点击切换到{}", stage.next().label()))
            .clicked()
        {
            self.commands.push(Command::SetStage(id, stage.next()));
        }
        if ui
            .put(
                Rect::from_min_size(
                    Pos2::new(rect.right() - 94.0, button_y),
                    Vec2::new(25.0, 22.0),
                ),
                egui::Button::new("✏").small(),
            )
            .on_hover_text("编辑")
            .clicked()
        {
            self.commands.push(Command::EditTask(id, false));
        }
        if ui
            .put(
                Rect::from_min_size(
                    Pos2::new(rect.right() - 65.0, button_y),
                    Vec2::new(25.0, 22.0),
                ),
                egui::Button::new("📅").small(),
            )
            .on_hover_text("日历日期")
            .clicked()
        {
            self.commands.push(Command::OpenCalendar(id));
        }
        let delete_button = ui
            .put(
                Rect::from_min_size(
                    Pos2::new(rect.right() - 36.0, button_y),
                    Vec2::new(25.0, 22.0),
                ),
                egui::Button::new("×").small(),
            )
            .on_hover_text("删除");
        delete_button.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("删除任务：{}", task.content),
            )
        });
        if delete_button.clicked() {
            self.confirm_delete_task = Some(id);
        }
        if self.dragging.is_some_and(|drag| drag.task_id == id) {
            let hint = Stage::from_drop(
                task.y as f32 + size.y / 2.0,
                self.done_line,
                self.review_line,
            );
            painter.text(
                Pos2::new(rect.center().x, rect.top() - 7.0),
                egui::Align2::CENTER_BOTTOM,
                format!("松手移到「{}」", hint.label()),
                FontId::proportional(12.0),
                ui.visuals().strong_text_color(),
            );
        }
    }

    fn divider_handle(&mut self, ui: &mut egui::Ui, origin: Pos2, width: f32, y: f32, done: bool) {
        let rect = Rect::from_center_size(
            Pos2::new(origin.x + width / 2.0, origin.y + y),
            Vec2::new(width, 12.0),
        );
        let response = ui
            .interact(
                rect,
                egui::Id::new(("task-divider", self.active_folder, done)),
                Sense::drag(),
            )
            .on_hover_text("拖动调整分界线");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Other,
                true,
                if done {
                    "已完成阶段分界线"
                } else {
                    "待确认阶段分界线"
                },
            )
        });
        if response.dragged() {
            if let Some(folder_id) = self.active_folder {
                let divider = self.dividers.entry(folder_id).or_insert(DividerPosition {
                    done_y: self.done_line,
                    review_y: self.review_line,
                });
                if done {
                    divider.done_y = (divider.done_y + response.drag_delta().y).max(44.0);
                } else {
                    divider.review_y = (divider.review_y + response.drag_delta().y)
                        .max(divider.done_y + MIN_REVIEW_HEIGHT);
                }
            }
        }
        if response.drag_stopped() {
            self.commands.push(Command::SaveDividers);
        }
    }

    fn prepare_normal_layout(
        &mut self,
        ui: &egui::Ui,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let viewport = ui.available_size();
        self.card_sizes.clear();
        for task in &self.tasks {
            self.card_sizes.insert(task.id, normal_card_size(ui, task));
        }
        let Some(folder_id) = self.active_folder else {
            return;
        };
        let base = self.dividers.get(&folder_id).copied().unwrap_or_default();
        let mode = self
            .done_sort
            .get(&folder_id)
            .map(String::as_str)
            .unwrap_or("date");
        let visible_done = self.visible_done_ids();
        let dragged_position = self.dragging.and_then(|drag| {
            self.tasks
                .iter()
                .find(|task| task.id == drag.task_id)
                .map(|task| (task.id, task.x, task.y))
        });
        let (actual, mut changes) = layout_stacked_tasks(
            &mut self.tasks,
            &self.card_sizes,
            base,
            viewport.y,
            mode,
            &visible_done,
        );
        if let Some((id, x, y)) = dragged_position {
            changes.retain(|(changed_id, _, _)| *changed_id != id);
            if let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) {
                task.x = x;
                task.y = y;
            }
        }
        self.done_line = actual.done_y;
        self.review_line = actual.review_y;
        if self.align_enabled() {
            changes.extend(align_todo_tasks(
                &mut self.tasks,
                &self.card_sizes,
                self.review_line + 16.0,
                &HashSet::new(),
            ));
        } else if self.dragging.is_none() {
            changes.extend(normalize_todo_layout(
                &mut self.tasks,
                &self.card_sizes,
                viewport.x.max(300.0),
                self.review_line + 16.0,
            ));
        }
        self.persist_positions(store, shared, changes);
        if self.dividers.get(&folder_id) != Some(&actual) {
            self.dividers.insert(folder_id, actual);
            save_dividers(prefs, shared, &self.dividers);
        }
    }

    fn persist_positions(
        &self,
        store: &Store,
        shared: &mut UiState,
        changes: Vec<(i64, f64, f64)>,
    ) {
        let mut unique = HashSet::new();
        for (id, x, y) in changes {
            if !unique.insert(id) {
                continue;
            }
            if let Err(error) = db::update_task_position(&store.conn, id, x, y) {
                shared.error(format!("保存任务位置失败：{error}"));
            }
        }
    }

    fn stage_count(&self, stage: Stage) -> usize {
        self.tasks
            .iter()
            .filter(|task| Stage::parse(&task.stage) == stage)
            .count()
    }

    fn visible_done_ids(&self) -> HashSet<i64> {
        let Some(folder_id) = self.active_folder else {
            return HashSet::new();
        };
        let limit = self
            .done_visible
            .get(&folder_id)
            .copied()
            .unwrap_or(DONE_PAGE_SIZE);
        let mut done: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| Stage::parse(&task.stage) == Stage::Done)
            .collect();
        sort_stacked_tasks(
            &mut done,
            self.done_sort
                .get(&folder_id)
                .map(String::as_str)
                .unwrap_or("date"),
        );
        done.into_iter()
            .rev()
            .take(limit)
            .map(|task| task.id)
            .collect()
    }

    fn show_sticky(&mut self, ui: &mut egui::Ui, prefs: &mut Preferences, shared: &mut UiState) {
        let folder_id = self.active_folder.unwrap_or(0);
        let query = self.sticky_query.trim().to_lowercase();
        let mut tasks = self.tasks.clone();
        sort_sticky_tasks(&mut tasks);
        tasks.retain(|task| sticky_matches(task, &query));
        let all_order: Vec<i64> = {
            let mut all = self.tasks.clone();
            sort_sticky_tasks(&mut all);
            all.into_iter().map(|task| task.id).collect()
        };
        let restore = self.pending_scroll.take();
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("sticky-scroll", folder_id))
            .auto_shrink([false, false]);
        if let Some(offset) = restore {
            area = area.vertical_scroll_offset(offset.y);
            self.last_scroll = Vec2::new(0.0, offset.y);
        }
        let available = ui.available_width();
        let output = area.show(ui, |ui| {
            if self.tasks.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("按 Ctrl/⌘+Q 或点击上方“＋”新建便签").size(16.0));
                });
                return;
            }
            if tasks.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(format!("未找到与“{}”相关的便签", self.sticky_query.trim()));
                });
                return;
            }
            match self.sticky_view {
                StickyView::Wall => {
                    let columns = ((available / 250.0).floor() as usize).clamp(1, 6);
                    let card_width = ((available - (columns.saturating_sub(1) as f32 * 12.0))
                        / columns as f32
                        - 12.0)
                        .max(170.0);
                    egui::Grid::new(("sticky-wall", folder_id))
                        .num_columns(columns)
                        .spacing(Vec2::splat(12.0))
                        .show(ui, |ui| {
                            for (index, task) in tasks.iter().enumerate() {
                                self.sticky_card(ui, task, card_width, true, index, &all_order);
                                if (index + 1) % columns == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                }
                StickyView::List => {
                    for (index, task) in tasks.iter().enumerate() {
                        self.sticky_card(
                            ui,
                            task,
                            (available - 28.0).max(240.0),
                            false,
                            index,
                            &all_order,
                        );
                        ui.add_space(8.0);
                    }
                }
            }
        });
        self.canvas_origin = None;
        self.canvas_viewport = Some(output.inner_rect);
        self.note_scroll(output.state.offset, prefs, shared);
    }

    fn sticky_card(
        &mut self,
        ui: &mut egui::Ui,
        task: &Task,
        width: f32,
        wall: bool,
        index: usize,
        all_order: &[i64],
    ) {
        const COLORS: [(u8, u8, u8); 6] = [
            (255, 249, 196),
            (255, 224, 224),
            (223, 246, 221),
            (219, 234, 254),
            (237, 227, 255),
            (255, 231, 214),
        ];
        let parsed = parse_sticky_content(&task.content);
        let fill = if wall {
            let (r, g, b) = COLORS[index % COLORS.len()];
            Color32::from_rgb(r, g, b)
        } else {
            ui.visuals().faint_bg_color
        };
        let frame = egui::Frame::new()
            .fill(fill)
            .stroke(if self.selected_task == Some(task.id) {
                egui::Stroke::new(1.5, crate::theme::ACCENT)
            } else {
                egui::Stroke::new(1.0, crate::theme::BORDER_SOFT)
            })
            .corner_radius(10.0)
            .inner_margin(egui::Margin::same(10));
        let card = frame.show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width);
                if !parsed.title.is_empty() {
                    ui.add(
                        egui::Label::new(egui::RichText::new(&parsed.title).strong().size(16.0))
                            .wrap(),
                    );
                    ui.add_space(5.0);
                }
                if !parsed.body.is_empty() {
                    ui.add(egui::Label::new(&parsed.body).wrap());
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format_time(task.created_at))
                            .small()
                            .weak(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let delete_button = ui.small_button("×").on_hover_text("删除便签");
                        delete_button.widget_info(|| {
                            let name = if parsed.title.is_empty() {
                                &parsed.body
                            } else {
                                &parsed.title
                            };
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                format!("删除速记：{name}"),
                            )
                        });
                        if delete_button.clicked() {
                            self.confirm_delete_task = Some(task.id);
                        }
                        if ui.small_button("✏").on_hover_text("编辑正文").clicked() {
                            self.commands.push(Command::EditTask(task.id, false));
                        }
                        let position = all_order.iter().position(|id| *id == task.id).unwrap_or(0);
                        if ui
                            .add_enabled(
                                position + 1 < all_order.len(),
                                egui::Button::new("↓").small(),
                            )
                            .on_hover_text("后移")
                            .clicked()
                        {
                            self.commands.push(Command::MoveSticky(task.id, 1));
                        }
                        if ui
                            .add_enabled(position > 0, egui::Button::new("↑").small())
                            .on_hover_text("前移")
                            .clicked()
                        {
                            self.commands.push(Command::MoveSticky(task.id, -1));
                        }
                    });
                });
            });
        });
        let response = ui.interact(
            card.response.rect,
            egui::Id::new(("sticky-card", task.id)),
            Sense::click(),
        );
        response.widget_info(|| {
            let name = if parsed.title.is_empty() {
                &parsed.body
            } else {
                &parsed.title
            };
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("速记卡片：{name}"))
        });
        if response.clicked() {
            self.selected_task = Some(task.id);
        }
        if response.double_clicked() {
            self.commands.push(Command::EditTask(task.id, false));
        }
        response.context_menu(|ui| {
            if ui.button("编辑正文").clicked() {
                self.commands.push(Command::EditTask(task.id, false));
                ui.close_menu();
            }
            if ui.button("复制内容").clicked() {
                self.commands.push(Command::CopyTask(task.id));
                ui.close_menu();
            }
            if ui.button("删除便签").clicked() {
                self.confirm_delete_task = Some(task.id);
                ui.close_menu();
            }
        });
    }

    fn note_scroll(&mut self, offset: Vec2, prefs: &mut Preferences, shared: &mut UiState) {
        if (self.last_scroll - offset).length_sq() > 0.25 {
            self.last_scroll = offset;
            self.scroll_dirty = true;
            self.scroll_changed_at.get_or_insert_with(Instant::now);
            if let Some(folder_id) = self.active_folder {
                self.scroll_positions.insert(
                    folder_id,
                    ScrollPosition {
                        x: offset.x,
                        y: offset.y,
                    },
                );
            }
        }
        let should_save = self.scroll_dirty
            && self
                .scroll_changed_at
                .is_some_and(|time| time.elapsed().as_millis() >= 400);
        if should_save {
            self.save_scroll(prefs, shared, false);
        }
    }

    fn save_scroll(&mut self, prefs: &mut Preferences, shared: &mut UiState, _force: bool) {
        if let Some(folder_id) = self.active_folder {
            self.scroll_positions.insert(
                folder_id,
                ScrollPosition {
                    x: self.last_scroll.x,
                    y: self.last_scroll.y,
                },
            );
        }
        let encoded: HashMap<String, ScrollPosition> = self
            .scroll_positions
            .iter()
            .map(|(id, position)| (id.to_string(), *position))
            .collect();
        if let Err(error) = prefs.set_json(SCROLL_KEY, &encoded) {
            shared.error(format!("保存滚动位置失败：{error}"));
        }
        self.scroll_dirty = false;
        self.scroll_changed_at = None;
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(folder_id) = self.confirm_delete_folder {
            let name = self
                .folders
                .iter()
                .find(|folder| folder.id == folder_id)
                .map(|folder| folder.name.clone())
                .unwrap_or_default();
            let mut open = true;
            let result = confirm_dialog(
                ctx,
                &mut open,
                "删除任务夹",
                &format!("确定删除任务夹“{name}”？\n夹内全部任务会一并删除，此操作无法撤销。"),
                true,
            );
            if result == Some(true) {
                self.commands.push(Command::DeleteFolder(folder_id));
            }
            if !open {
                self.confirm_delete_folder = None;
            }
        }
        if let Some(task_id) = self.confirm_delete_task {
            let mut open = true;
            let result = confirm_dialog(
                ctx,
                &mut open,
                "删除任务",
                "确定删除这条内容？此操作无法撤销。",
                true,
            );
            if result == Some(true) {
                self.commands.push(Command::DeleteTask(task_id));
            }
            if !open {
                self.confirm_delete_task = None;
            }
        }
        self.show_editor(ctx);
        self.show_calendar(ctx);
        self.show_quick_note(ctx);
        if self.quick_open && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.quick_open = false;
        }
    }

    fn show_editor(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let mut visible = true;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new(if editor.sticky {
            "编辑便签"
        } else {
            "编辑任务"
        })
        .id(egui::Id::new(("task-editor", editor.task_id)))
        .open(&mut visible)
        .collapsible(false)
        .resizable(true)
        .default_width(540.0)
        .show(ctx, |ui| {
            if editor.sticky && !editor.title.is_empty() {
                ui.horizontal(|ui| {
                    ui.label("标题");
                    ui.add_enabled(
                        false,
                        egui::TextEdit::singleline(&mut editor.title.clone()).desired_width(420.0),
                    );
                });
            }
            let content_label = ui.label(if editor.sticky {
                "正文（保留原标题）"
            } else {
                "任务内容"
            });
            let response = ui
                .add(
                    egui::TextEdit::multiline(&mut editor.draft)
                        .id(egui::Id::new(("task-editor-text", editor.task_id)))
                        .hint_text("输入内容…")
                        .desired_width(500.0)
                        .desired_rows(10),
                )
                .labelled_by(content_label.id);
            if editor.focus_pending {
                response.request_focus();
                editor.focus_pending = false;
            }
            ui.horizontal(|ui| {
                if ui.button("保存（Ctrl/⌘+Enter）").clicked() {
                    save = true;
                }
                if ui.button("取消").clicked() {
                    cancel = true;
                }
                if ui
                    .button(if editor.show_history {
                        "收起历史"
                    } else {
                        "历史记录"
                    })
                    .clicked()
                {
                    editor.show_history = !editor.show_history;
                }
            });
            if ui.input(|input| input.key_pressed(egui::Key::Enter) && input.modifiers.command) {
                save = true;
            }
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                cancel = true;
            }
            if editor.show_history {
                ui.separator();
                ui.label(egui::RichText::new("编辑历史（新到旧）").strong());
                if editor.history.is_empty() {
                    ui.label("暂无历史记录");
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(190.0)
                        .show(ui, |ui| {
                            for entry in &editor.history {
                                egui::Frame::new()
                                    .fill(ui.visuals().faint_bg_color)
                                    .inner_margin(egui::Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} · {}",
                                                format_time_full(entry.changed_at),
                                                entry.change_type
                                            ))
                                            .small()
                                            .weak(),
                                        );
                                        ui.label(format!("旧：{}", entry.old_content));
                                        ui.label(format!("新：{}", entry.new_content));
                                    });
                                ui.add_space(4.0);
                            }
                        });
                }
            }
        });
        if !visible {
            cancel = true;
        }
        if save {
            if let Some(editor) = self.editor.take() {
                self.commands.push(Command::SaveEditor(editor));
            }
        } else if cancel {
            if let Some(editor) = self.editor.take() {
                self.commands.push(Command::CancelEditor(editor));
            }
        }
    }

    fn show_calendar(&mut self, ctx: &egui::Context) {
        let Some(calendar) = self.calendar.as_mut() else {
            return;
        };
        let mut visible = true;
        let mut save = false;
        let mut clear = false;
        let mut cancel = false;
        egui::Window::new("设置日历日期")
            .id(egui::Id::new(("task-calendar", calendar.task_id)))
            .open(&mut visible)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("日期格式：YYYY-MM-DD");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut calendar.draft)
                        .hint_text("例如 2026-12-31")
                        .desired_width(220.0),
                );
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("今天").clicked() {
                        calendar.draft = chrono::Local::now().format("%Y-%m-%d").to_string();
                    }
                    if ui.button("清除日期").clicked() {
                        clear = true;
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("保存").clicked() {
                        save = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        if save {
            let task_id = calendar.task_id;
            let draft = calendar.draft.trim().to_string();
            self.calendar = None;
            self.commands.push(Command::SaveCalendar(
                task_id,
                if draft.is_empty() { None } else { Some(draft) },
            ));
        } else if clear {
            let task_id = calendar.task_id;
            self.calendar = None;
            self.commands.push(Command::SaveCalendar(task_id, None));
        } else if !visible || cancel {
            self.calendar = None;
        }
    }

    fn show_quick_note(&mut self, ctx: &egui::Context) {
        if !self.quick_open {
            return;
        }
        let mut visible = self.quick_open;
        let mut save = false;
        egui::Window::new("新建速记")
            .id(egui::Id::new("quick-note"))
            .open(&mut visible)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_size(Vec2::new(390.0, 270.0))
            .show(ctx, |ui| {
                ui.label("保存到“速记夹”，不会切换当前任务夹");
                let title = ui.add(
                    egui::TextEdit::singleline(&mut self.quick_title)
                        .id(egui::Id::new("quick-note-title"))
                        .hint_text("标题（可选，最多 60 字）")
                        .desired_width(350.0),
                );
                if self.quick_focus {
                    title.request_focus();
                    self.quick_focus = false;
                }
                if self.quick_title.chars().count() > 60 {
                    self.quick_title = self.quick_title.chars().take(60).collect();
                }
                let body = ui.add(
                    egui::TextEdit::multiline(&mut self.quick_body)
                        .id(egui::Id::new("quick-note-body"))
                        .hint_text("输入便签正文…")
                        .desired_width(350.0)
                        .desired_rows(8),
                );
                if title.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    body.request_focus();
                }
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Ctrl/⌘+Enter 保存 · Esc 取消")
                            .small()
                            .weak(),
                    );
                    if ui.button("取消").clicked() {
                        self.quick_open = false;
                    }
                    if ui
                        .add_enabled(
                            !self.quick_title.trim().is_empty()
                                || !self.quick_body.trim().is_empty(),
                            egui::Button::new("保存"),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                });
                if ui.input(|input| input.key_pressed(egui::Key::Enter) && input.modifiers.command)
                {
                    save = true;
                }
            });
        self.quick_open &= visible;
        if save {
            self.quick_open = false;
            self.commands.push(Command::SaveQuickNote);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.editor.is_some()
            || self.calendar.is_some()
            || self.quick_open
            || ctx.wants_keyboard_input()
        {
            if ctx.input(|input| input.key_pressed(egui::Key::Escape))
                && self.editor.is_none()
                && self.calendar.is_none()
                && !self.quick_open
            {
                self.selected_task = None;
            }
            return;
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.selected_task = None;
        }
        if ctx.input(|input| input.key_pressed(egui::Key::C) && input.modifiers.command) {
            if let Some(id) = self.selected_task {
                self.commands.push(Command::CopyTask(id));
            }
        }
        if !self.active_is_sticky() {
            let pasted = ctx.input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                })
            });
            let text = pasted.or_else(|| {
                if ctx.input(|input| input.key_pressed(egui::Key::V) && input.modifiers.command) {
                    clipboard_text()
                } else {
                    None
                }
            });
            if let Some(text) = text {
                if !text.trim().is_empty() {
                    let (x, y) = self.canvas_pointer_position(ctx.pointer_hover_pos());
                    self.commands.push(Command::PasteTasks { text, x, y });
                }
            }
        }
    }

    fn canvas_pointer_position(&self, pointer: Option<Pos2>) -> (f32, f32) {
        if let (Some(origin), Some(viewport), Some(pointer)) =
            (self.canvas_origin, self.canvas_viewport, pointer)
        {
            if viewport.contains(pointer) {
                let point = pointer - origin;
                return (point.x.max(16.0), point.y.max(self.review_line + 24.0));
            }
        }
        (20.0, self.review_line + 24.0)
    }

    fn apply(
        &mut self,
        command: Command,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        match command {
            Command::SelectFolder(id) => self.select_folder(id, store, prefs, shared),
            Command::CreateFolder => self.create_folder(store, prefs, shared),
            Command::RenameFolder(id, name) => self.rename_folder(id, name, store, shared),
            Command::DeleteFolder(id) => self.delete_folder(id, store, prefs, shared),
            Command::SetDefaultFolder(id) => {
                self.default_folder = Some(id);
                prefs.set_string(DEFAULT_FOLDER_KEY, id.to_string());
                if let Some(folder) = self.folders.iter().find(|folder| folder.id == id) {
                    shared.toast(format!("已将“{}”设为默认任务夹", folder.name));
                }
            }
            Command::MoveFolder(id, delta) => self.move_folder(id, delta, prefs, shared),
            Command::NewTask {
                x,
                y,
                content,
                edit,
            } => self.create_task(x, y, content, edit, store, shared),
            Command::PasteTasks { text, x, y } => self.paste_tasks(&text, x, y, store, shared),
            Command::EditTask(id, history) => self.open_editor(id, history, store, shared),
            Command::SaveEditor(editor) => self.save_editor(editor, store, shared),
            Command::CancelEditor(editor) => {
                if editor.is_new {
                    if let Err(error) = db::delete_task(&store.conn, editor.task_id) {
                        shared.error(format!("清理空白任务失败：{error}"));
                    }
                    self.reload_tasks(store, shared);
                    self.refresh_folders(store, shared);
                }
            }
            Command::SetStage(id, stage) => self.change_stage(id, stage, store, prefs, shared),
            Command::FinishDrag(id) => self.finish_drag(id, store, prefs, shared),
            Command::DeleteTask(id) => match db::delete_task(&store.conn, id) {
                Ok(()) => {
                    if self
                        .editor
                        .as_ref()
                        .is_some_and(|editor| editor.task_id == id)
                    {
                        self.editor = None;
                    }
                    if self
                        .calendar
                        .as_ref()
                        .is_some_and(|calendar| calendar.task_id == id)
                    {
                        self.calendar = None;
                    }
                    self.selected_task = None;
                    self.reload_tasks(store, shared);
                    self.refresh_folders(store, shared);
                    if self.align_enabled() {
                        self.align_current(store, shared, &[]);
                    }
                    shared.toast("已删除");
                }
                Err(error) => shared.error(format!("删除失败：{error}")),
            },
            Command::CopyTask(id) => {
                if let Some(task) = self.tasks.iter().find(|task| task.id == id) {
                    match set_clipboard_text(&task.content) {
                        Ok(()) => shared.toast("已复制任务内容"),
                        Err(error) => shared.error(format!("复制失败：{error}")),
                    }
                }
            }
            Command::MoveTaskFolder(id, target) => self.move_task_folder(id, target, store, shared),
            Command::OpenCalendar(id) => {
                if let Some(task) = self.tasks.iter().find(|task| task.id == id) {
                    self.calendar = Some(CalendarState {
                        task_id: id,
                        draft: task.calendar_date.clone().unwrap_or_default(),
                    });
                }
            }
            Command::SaveCalendar(id, date) => {
                if let Some(date) = date.as_deref() {
                    if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
                        shared.error("日期无效，请使用 YYYY-MM-DD 格式");
                        if self.tasks.iter().any(|task| task.id == id) {
                            self.calendar = Some(CalendarState {
                                task_id: id,
                                draft: date.to_string(),
                            });
                        }
                        return;
                    }
                }
                match db::set_calendar_date(&store.conn, id, date.as_deref()) {
                    Ok(()) => {
                        self.reload_tasks(store, shared);
                        shared.toast("日历日期已保存");
                    }
                    Err(error) => shared.error(format!("保存日历日期失败：{error}")),
                }
            }
            Command::AlignChanged(enabled) => self.change_align(enabled, store, prefs, shared),
            Command::SaveDividers => save_dividers(prefs, shared, &self.dividers),
            Command::SaveQuickNote => self.save_quick_note(store, shared),
            Command::MoveSticky(id, delta) => self.move_sticky(id, delta, store, shared),
            Command::ResetDoneSort => {
                if let Some(folder_id) = self.active_folder {
                    self.done_sort.insert(folder_id, "date".to_string());
                    save_done_sort(prefs, shared, &self.done_sort);
                }
            }
            Command::LoadMoreDone => {
                if let Some(folder_id) = self.active_folder {
                    let total = self.stage_count(Stage::Done);
                    let visible = self
                        .done_visible
                        .get(&folder_id)
                        .copied()
                        .unwrap_or(DONE_PAGE_SIZE);
                    self.done_visible
                        .insert(folder_id, (visible + 50).min(total));
                    save_done_visible(prefs, shared, &self.done_visible);
                }
            }
            Command::SaveQuickNoteView => {
                prefs.set_string(STICKY_VIEW_KEY, self.sticky_view.as_str().to_string())
            }
        }
    }

    fn select_folder(
        &mut self,
        id: i64,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if self.active_folder == Some(id) {
            return;
        }
        self.save_scroll(prefs, shared, true);
        if let Some(editor) = self.editor.take() {
            if editor.is_new {
                if let Err(error) = db::delete_task(&store.conn, editor.task_id) {
                    shared.error(format!("清理空白任务失败：{error}"));
                }
            }
        }
        self.active_folder = Some(id);
        self.selected_task = None;
        self.dragging = None;
        self.renaming_folder = None;
        self.pending_scroll = self
            .scroll_positions
            .get(&id)
            .map(|position| Vec2::new(position.x, position.y));
        self.last_scroll = self.pending_scroll.unwrap_or(Vec2::ZERO);
        self.reload_tasks(store, shared);
    }

    fn create_folder(&mut self, store: &mut Store, prefs: &mut Preferences, shared: &mut UiState) {
        match db::create_folder(&store.conn, "") {
            Ok(folder) => {
                let id = folder.id;
                self.refresh_folders(store, shared);
                self.select_folder(id, store, prefs, shared);
                self.renaming_folder = Some(id);
                self.rename_buffer = folder.name;
                self.rename_focus = true;
            }
            Err(error) => shared.error(format!("新建任务夹失败：{error}")),
        }
    }

    fn rename_folder(&mut self, id: i64, name: String, store: &Store, shared: &mut UiState) {
        if name.trim().is_empty() {
            shared.error("任务夹名称不能为空");
            return;
        }
        if self
            .folders
            .iter()
            .find(|folder| folder.id == id)
            .is_some_and(is_sticky_folder)
        {
            self.renaming_folder = None;
            shared.error("速记夹使用固定名称，不能重命名");
            return;
        }
        match db::rename_folder(&store.conn, id, name.trim()) {
            Ok(()) => {
                self.renaming_folder = None;
                self.refresh_folders(store, shared);
                shared.toast("任务夹已重命名");
            }
            Err(error) => shared.error(format!("重命名失败：{error}")),
        }
    }

    fn delete_folder(
        &mut self,
        id: i64,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        if self
            .folders
            .iter()
            .find(|folder| folder.id == id)
            .is_some_and(is_sticky_folder)
        {
            shared.error("速记夹不可删除");
            return;
        }
        match db::delete_folder(&store.conn, id) {
            Ok(()) => {
                self.folder_order.remove(&id.to_string());
                save_folder_order(prefs, shared, &self.folder_order);
                self.dividers.remove(&id);
                self.align_by_folder.remove(&id);
                self.scroll_positions.remove(&id);
                if self.default_folder == Some(id) {
                    self.default_folder = None;
                    prefs.set_string(DEFAULT_FOLDER_KEY, String::new());
                }
                self.refresh_folders(store, shared);
                if !self.folders.iter().any(|folder| !is_sticky_folder(folder)) {
                    match db::create_folder(&store.conn, "我的任务") {
                        Ok(_) => self.refresh_folders(store, shared),
                        Err(error) => shared.error(format!("创建默认任务夹失败：{error}")),
                    }
                }
                if self.active_folder == Some(id) {
                    self.editor = None;
                    self.calendar = None;
                    self.active_folder = None;
                    if let Some(target) = ordered_folders(&self.folders, &self.folder_order)
                        .into_iter()
                        .find(|folder| !is_sticky_folder(folder))
                    {
                        self.select_folder(target.id, store, prefs, shared);
                    }
                }
                shared.toast("任务夹已删除");
            }
            Err(error) => shared.error(format!("删除任务夹失败：{error}")),
        }
    }

    fn move_folder(
        &mut self,
        id: i64,
        delta: isize,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let mut ids: Vec<i64> = ordered_folders(&self.folders, &self.folder_order)
            .into_iter()
            .filter(|folder| !is_sticky_folder(folder))
            .map(|folder| folder.id)
            .collect();
        if move_in_order(&mut ids, id, delta) {
            self.folder_order = ids
                .iter()
                .enumerate()
                .map(|(index, id)| (id.to_string(), index as i64))
                .collect();
            save_folder_order(prefs, shared, &self.folder_order);
        }
    }

    fn create_task(
        &mut self,
        x: f32,
        y: f32,
        content: String,
        edit: bool,
        store: &mut Store,
        shared: &mut UiState,
    ) {
        let Some(folder_id) = self.active_folder.filter(|_| !self.active_is_sticky()) else {
            return;
        };
        let position = self.free_position(x, y.max(self.review_line + 16.0), None);
        match db::create_task(&store.conn, folder_id, &content, position.0, position.1) {
            Ok(task) => {
                let id = task.id;
                self.tasks.push(task);
                self.refresh_folders(store, shared);
                if self.align_enabled() {
                    self.align_current(store, shared, &[id]);
                }
                if edit {
                    self.editor = Some(EditorState {
                        task_id: id,
                        title: String::new(),
                        draft: content,
                        original: String::new(),
                        sticky: false,
                        is_new: true,
                        focus_pending: true,
                        show_history: false,
                        history: Vec::new(),
                    });
                }
            }
            Err(error) => shared.error(format!("新建任务失败：{error}")),
        }
    }

    fn paste_tasks(&mut self, text: &str, x: f32, y: f32, store: &mut Store, shared: &mut UiState) {
        let Some(folder_id) = self.active_folder.filter(|_| !self.active_is_sticky()) else {
            return;
        };
        let lines = split_pasted_tasks(text);
        if lines.is_empty() {
            return;
        }
        let total = lines.len();
        let mut created = Vec::new();
        let mut cursor_y = y.max(self.review_line + 24.0);
        for line in lines {
            let position = self.free_position(x, cursor_y, None);
            match db::create_task(&store.conn, folder_id, &line, position.0, position.1) {
                Ok(task) => {
                    created.push(task.id);
                    cursor_y = position.1 as f32
                        + self
                            .card_sizes
                            .get(&task.id)
                            .copied()
                            .unwrap_or(Vec2::new(TASK_WIDTH, 96.0))
                            .y
                        + GAP;
                    self.tasks.push(task);
                }
                Err(error) => {
                    shared.error(format!("批量新建中断：{error}"));
                    break;
                }
            }
        }
        if !created.is_empty() {
            if self.align_enabled() {
                self.align_current(store, shared, &created);
            }
            self.refresh_folders(store, shared);
            shared.toast(format!("已添加 {} 个任务", created.len()));
        } else if total > 0 {
            shared.error("没有任务被创建");
        }
    }

    fn open_editor(&mut self, id: i64, show_history: bool, store: &Store, shared: &mut UiState) {
        let Some(task) = self.tasks.iter().find(|task| task.id == id).cloned() else {
            return;
        };
        let sticky = self.active_is_sticky();
        let parsed = if sticky {
            parse_sticky_content(&task.content)
        } else {
            StickyContent {
                title: String::new(),
                body: task.content.clone(),
            }
        };
        let history = match db::list_task_history(&store.conn, id) {
            Ok(history) => history,
            Err(error) => {
                shared.error(format!("读取编辑历史失败：{error}"));
                Vec::new()
            }
        };
        self.editor = Some(EditorState {
            task_id: id,
            title: parsed.title,
            draft: parsed.body,
            original: task.content,
            sticky,
            is_new: false,
            focus_pending: true,
            show_history,
            history,
        });
    }

    fn save_editor(&mut self, mut editor: EditorState, store: &mut Store, shared: &mut UiState) {
        let content = if editor.sticky {
            compose_sticky_content(&editor.title, editor.draft.trim_end())
        } else {
            editor.draft.trim_end().to_string()
        };
        if content.trim().is_empty() {
            if editor.is_new {
                if let Err(error) = db::delete_task(&store.conn, editor.task_id) {
                    shared.error(format!("清理空白任务失败：{error}"));
                }
                self.reload_tasks(store, shared);
                self.refresh_folders(store, shared);
            } else {
                shared.error("内容不能为空；如需删除请使用删除按钮");
                editor.focus_pending = true;
                self.editor = Some(editor);
            }
            return;
        }
        match store.update_task_content(editor.task_id, &editor.original, &content) {
            Ok(()) => {
                self.reload_tasks(store, shared);
                shared.toast("已保存并记录编辑历史");
            }
            Err(error) => {
                shared.error(format!("保存失败：{error}"));
                self.reload_tasks(store, shared);
            }
        }
    }

    fn change_stage(
        &mut self,
        id: i64,
        stage: Stage,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(old) = self.tasks.iter().find(|task| task.id == id).cloned() else {
            return;
        };
        if Stage::parse(&old.stage) == stage {
            return;
        }
        match db::set_stage(&store.conn, id, stage.as_str()) {
            Ok(_) => {
                if stage == Stage::Done {
                    if let Some(folder_id) = self.active_folder {
                        let total = self.stage_count(Stage::Done) + 1;
                        self.done_visible.insert(folder_id, total);
                        save_done_visible(prefs, shared, &self.done_visible);
                    }
                }
                if stage == Stage::Todo {
                    let (x, y) = self.free_position(20.0, self.review_line + 16.0, Some(id));
                    if let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) {
                        task.stage = stage.as_str().to_string();
                        task.is_completed = false;
                        task.x = x;
                        task.y = y;
                        if let Err(error) = db::update_task_position(&store.conn, id, x, y) {
                            shared.error(format!("保存任务位置失败：{error}"));
                        }
                    }
                }
                self.reload_tasks(store, shared);
                self.refresh_folders(store, shared);
                if stage == Stage::Todo && self.align_enabled() {
                    self.align_current(store, shared, &[id]);
                }
            }
            Err(error) => shared.error(format!("更新任务阶段失败：{error}")),
        }
    }

    fn finish_drag(
        &mut self,
        id: i64,
        store: &mut Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let dragging = self.dragging.take();
        let Some(task) = self.tasks.iter().find(|task| task.id == id).cloned() else {
            return;
        };
        let old_stage = dragging
            .map(|drag| drag.original_stage)
            .unwrap_or_else(|| Stage::parse(&task.stage));
        let size = self
            .card_sizes
            .get(&id)
            .copied()
            .unwrap_or(Vec2::new(TASK_WIDTH, 96.0));
        let new_stage = Stage::from_drop(
            task.y as f32 + size.y / 2.0,
            self.done_line,
            self.review_line,
        );
        if new_stage != old_stage {
            match db::set_stage(&store.conn, id, new_stage.as_str()) {
                Ok(_) => {
                    if new_stage == Stage::Done {
                        if let Some(folder_id) = self.active_folder {
                            let total = self.stage_count(Stage::Done) + 1;
                            self.done_visible.insert(folder_id, total);
                            save_done_visible(prefs, shared, &self.done_visible);
                        }
                    }
                    if new_stage == Stage::Todo {
                        let (x, y) = self.free_position(task.x as f32, task.y as f32, Some(id));
                        if let Err(error) = db::update_task_position(&store.conn, id, x, y) {
                            shared.error(format!("保存任务位置失败：{error}"));
                        }
                    } else if let Err(error) =
                        db::update_task_position(&store.conn, id, task.x, task.y)
                    {
                        shared.error(format!("保存任务位置失败：{error}"));
                    }
                    self.reload_tasks(store, shared);
                    self.refresh_folders(store, shared);
                    if new_stage == Stage::Todo && self.align_enabled() {
                        self.align_current(store, shared, &[id]);
                    }
                }
                Err(error) => {
                    shared.error(format!("更新任务阶段失败：{error}"));
                    self.reload_tasks(store, shared);
                }
            }
        } else if new_stage == Stage::Todo {
            let (x, y) = self.free_position(task.x as f32, task.y as f32, Some(id));
            if let Some(current) = self.tasks.iter_mut().find(|current| current.id == id) {
                current.x = x;
                current.y = y;
            }
            if let Err(error) = db::update_task_position(&store.conn, id, x, y) {
                shared.error(format!("保存任务位置失败：{error}"));
            }
            if self.align_enabled() {
                self.align_current(store, shared, &[]);
            }
        } else {
            if let Some(folder_id) = self.active_folder {
                self.done_sort.insert(folder_id, "manual".to_string());
                save_done_sort(prefs, shared, &self.done_sort);
            }
            let mut same: Vec<&Task> = self
                .tasks
                .iter()
                .filter(|other| Stage::parse(&other.stage) == new_stage)
                .collect();
            same.sort_by(|a, b| {
                a.y.partial_cmp(&b.y)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.id.cmp(&b.id))
            });
            let ids: Vec<i64> = same.into_iter().map(|task| task.id).collect();
            if let Err(error) = db::reorder_tasks(&mut store.conn, ids) {
                shared.error(format!("保存任务排序失败：{error}"));
            }
            self.reload_tasks(store, shared);
        }
    }

    fn free_position(&self, x: f32, y: f32, exclude: Option<i64>) -> (f64, f64) {
        let width = self
            .canvas_viewport
            .map(|rect| rect.width())
            .unwrap_or(900.0)
            .max(300.0);
        let occupied: Vec<LayoutRect> = self
            .tasks
            .iter()
            .filter(|task| Stage::parse(&task.stage) == Stage::Todo && Some(task.id) != exclude)
            .map(|task| {
                let size = self
                    .card_sizes
                    .get(&task.id)
                    .copied()
                    .unwrap_or(Vec2::new(TASK_WIDTH, 96.0));
                LayoutRect {
                    x: task.x as f32,
                    y: task.y as f32,
                    w: size.x,
                    h: size.y,
                }
            })
            .collect();
        let size = exclude
            .and_then(|id| self.card_sizes.get(&id).copied())
            .unwrap_or(Vec2::new(TASK_WIDTH, 96.0));
        let rect = find_free_rect(
            LayoutRect {
                x,
                y,
                w: size.x,
                h: size.y,
            },
            &occupied,
            width,
            self.review_line + 16.0,
        );
        (rect.x as f64, rect.y as f64)
    }

    fn change_align(
        &mut self,
        enabled: bool,
        store: &Store,
        prefs: &mut Preferences,
        shared: &mut UiState,
    ) {
        let Some(folder_id) = self.active_folder else {
            return;
        };
        self.align_by_folder.insert(folder_id, enabled);
        save_align_modes(prefs, shared, &self.align_by_folder);
        if enabled {
            let backup = self.align_backups.entry(folder_id).or_default();
            for task in self
                .tasks
                .iter()
                .filter(|task| Stage::parse(&task.stage) == Stage::Todo)
            {
                backup.entry(task.id).or_insert((task.x, task.y));
            }
            self.align_current(store, shared, &[]);
        } else if let Some(saved) = self.align_backups.remove(&folder_id) {
            let mut changes = Vec::new();
            for task in self
                .tasks
                .iter_mut()
                .filter(|task| Stage::parse(&task.stage) == Stage::Todo)
            {
                if let Some((x, y)) = saved.get(&task.id) {
                    task.x = *x;
                    task.y = *y;
                    changes.push((task.id, *x, *y));
                }
            }
            self.persist_positions(store, shared, changes);
        }
    }

    fn align_current(&mut self, store: &Store, shared: &mut UiState, append: &[i64]) {
        let append: HashSet<i64> = append.iter().copied().collect();
        let changes = align_todo_tasks(
            &mut self.tasks,
            &self.card_sizes,
            self.review_line + 16.0,
            &append,
        );
        self.persist_positions(store, shared, changes);
    }

    fn move_task_folder(
        &mut self,
        id: i64,
        target_folder: i64,
        store: &mut Store,
        shared: &mut UiState,
    ) {
        let Some(source) = self.tasks.iter().find(|task| task.id == id).cloned() else {
            return;
        };
        if source.folder_id == target_folder {
            return;
        }
        let Some(target) = self
            .folders
            .iter()
            .find(|folder| folder.id == target_folder)
            .cloned()
        else {
            return;
        };
        let source_sticky = self.active_is_sticky();
        let target_sticky = is_sticky_folder(&target);
        let content = convert_between_folders(&source.content, source_sticky, target_sticky);
        let stage = if target_sticky {
            Stage::Todo
        } else {
            Stage::parse(&source.stage)
        };
        let created = match db::create_task_with_stage(
            &store.conn,
            target_folder,
            &content,
            source.x,
            source.y,
            stage.as_str(),
        ) {
            Ok(task) => task,
            Err(error) => {
                shared.error(format!("移动任务失败：{error}"));
                return;
            }
        };
        if let Some(date) = source.calendar_date.as_deref() {
            if let Err(error) = db::set_calendar_date(&store.conn, created.id, Some(date)) {
                let _ = db::delete_task(&store.conn, created.id);
                shared.error(format!("移动任务时保存日期失败：{error}"));
                return;
            }
        }
        if let Err(error) = db::delete_task(&store.conn, source.id) {
            let _ = db::delete_task(&store.conn, created.id);
            shared.error(format!("移动任务失败：{error}"));
            return;
        }
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.task_id == id)
        {
            self.editor = None;
        }
        if self
            .calendar
            .as_ref()
            .is_some_and(|calendar| calendar.task_id == id)
        {
            self.calendar = None;
        }
        self.selected_task = None;
        self.reload_tasks(store, shared);
        self.refresh_folders(store, shared);
        shared.toast(format!("已移动到“{}”", target.name));
    }

    fn save_quick_note(&mut self, store: &mut Store, shared: &mut UiState) {
        let title = self.quick_title.trim().to_string();
        let body = self.quick_body.trim().to_string();
        if title.is_empty() && body.is_empty() {
            return;
        }
        let sticky_id = match self.ensure_sticky_folder(store, shared) {
            Some(id) => id,
            None => {
                self.quick_open = true;
                return;
            }
        };
        let content = compose_sticky_content(&title, &body);
        match db::create_task(&store.conn, sticky_id, &content, 16.0, 0.0) {
            Ok(_) => {
                if self.active_folder == Some(sticky_id) {
                    self.reload_tasks(store, shared);
                }
                self.refresh_folders(store, shared);
                self.quick_title.clear();
                self.quick_body.clear();
                shared.toast("已保存到速记夹");
            }
            Err(error) => {
                self.quick_open = true;
                shared.error(format!("保存速记失败：{error}"));
            }
        }
    }

    fn ensure_sticky_folder(&mut self, store: &Store, shared: &mut UiState) -> Option<i64> {
        if let Some(folder) = self.folders.iter().find(|folder| is_sticky_folder(folder)) {
            return Some(folder.id);
        }
        self.refresh_folders(store, shared);
        if let Some(folder) = self.folders.iter().find(|folder| is_sticky_folder(folder)) {
            return Some(folder.id);
        }
        match db::create_folder(&store.conn, "速记夹") {
            Ok(folder) => {
                let id = folder.id;
                self.folders.push(folder);
                Some(id)
            }
            Err(error) => {
                shared.error(format!("创建速记夹失败：{error}"));
                None
            }
        }
    }

    fn move_sticky(&mut self, id: i64, delta: isize, store: &mut Store, shared: &mut UiState) {
        let mut ordered = self.tasks.clone();
        sort_sticky_tasks(&mut ordered);
        let mut ids: Vec<i64> = ordered.iter().map(|task| task.id).collect();
        if !move_in_order(&mut ids, id, delta) {
            return;
        }
        if let Err(error) = db::reorder_tasks(&mut store.conn, ids) {
            shared.error(format!("保存便签顺序失败：{error}"));
            return;
        }
        self.reload_tasks(store, shared);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StickyContent {
    title: String,
    body: String,
}

fn parse_sticky_content(raw: &str) -> StickyContent {
    let text = raw.trim_start();
    let Some(after_marker) = text.strip_prefix("###") else {
        return StickyContent {
            title: String::new(),
            body: raw.to_string(),
        };
    };
    if !after_marker.chars().next().is_some_and(char::is_whitespace) {
        return StickyContent {
            title: String::new(),
            body: raw.to_string(),
        };
    };
    let after_marker = after_marker.trim_start_matches([' ', '\t']);
    if let Some(index) = after_marker.find("\r\n\r\n") {
        return StickyContent {
            title: after_marker[..index].trim().to_string(),
            body: after_marker[index + 4..].trim_start().to_string(),
        };
    }
    if let Some(index) = after_marker.find("\n\n") {
        return StickyContent {
            title: after_marker[..index].trim().to_string(),
            body: after_marker[index + 2..].trim_start().to_string(),
        };
    }
    if let Some(index) = after_marker.find(['\n', '\r']) {
        let body_start = if after_marker[index..].starts_with("\r\n") {
            index + 2
        } else {
            index + 1
        };
        return StickyContent {
            title: after_marker[..index].trim().to_string(),
            body: after_marker[body_start..].trim_start().to_string(),
        };
    }
    StickyContent {
        title: after_marker.trim().to_string(),
        body: String::new(),
    }
}

fn compose_sticky_content(title: &str, body: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        body.to_string()
    } else {
        format!("### {title}\n\n{body}")
    }
}

fn convert_between_folders(content: &str, source_sticky: bool, target_sticky: bool) -> String {
    match (source_sticky, target_sticky) {
        (false, true) => {
            let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
            let mut lines = normalized.split('\n');
            let title = lines.next().unwrap_or_default().trim();
            let body = lines.collect::<Vec<_>>().join("\n");
            compose_sticky_content(title, body.trim_start().trim_end())
        }
        (true, false) => {
            let parsed = parse_sticky_content(content);
            match (parsed.title.is_empty(), parsed.body.is_empty()) {
                (false, false) => format!("{}\n{}", parsed.title, parsed.body),
                (false, true) => parsed.title,
                _ => parsed.body,
            }
        }
        _ => content.to_string(),
    }
}

fn is_sticky_folder(folder: &Folder) -> bool {
    folder.name == "速记夹" || folder.name == "便利贴"
}

fn sticky_matches(task: &Task, lowercase_query: &str) -> bool {
    if lowercase_query.is_empty() {
        return true;
    }
    let parsed = parse_sticky_content(&task.content);
    format!("{} {}", parsed.title, parsed.body)
        .to_lowercase()
        .contains(lowercase_query)
}

fn split_pasted_tasks(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_string())
        .collect()
}

fn ordered_folders(folders: &[Folder], order: &HashMap<String, i64>) -> Vec<Folder> {
    let mut sticky: Vec<Folder> = folders
        .iter()
        .filter(|folder| is_sticky_folder(folder))
        .cloned()
        .collect();
    let mut normal: Vec<Folder> = folders
        .iter()
        .filter(|folder| !is_sticky_folder(folder))
        .cloned()
        .collect();
    sticky.sort_by_key(|folder| (folder.created_at, folder.id));
    normal.sort_by(|a, b| {
        let left = order.get(&a.id.to_string());
        let right = order.get(&b.id.to_string());
        match (left, right) {
            (Some(left), Some(right)) => left.cmp(right),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a
                .created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id)),
        }
    });
    sticky.extend(normal);
    sticky
}

fn move_in_order(ids: &mut Vec<i64>, id: i64, delta: isize) -> bool {
    let Some(index) = ids.iter().position(|candidate| *candidate == id) else {
        return false;
    };
    let target = if delta.is_negative() {
        index.saturating_sub(delta.unsigned_abs())
    } else {
        index
            .saturating_add(delta as usize)
            .min(ids.len().saturating_sub(1))
    };
    if index == target {
        return false;
    }
    let value = ids.remove(index);
    ids.insert(target, value);
    true
}

fn sort_sticky_tasks(tasks: &mut [Task]) {
    tasks.sort_by(|a, b| {
        a.sort_order
            .cmp(&b.sort_order)
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn sort_stacked_tasks(tasks: &mut [&Task], mode: &str) {
    if mode == "manual" {
        tasks.sort_by(|a, b| {
            a.y.partial_cmp(&b.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.sort_order.cmp(&b.sort_order))
                .then_with(|| a.id.cmp(&b.id))
        });
    } else {
        tasks.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
    }
}

fn layout_stacked_tasks(
    tasks: &mut [Task],
    sizes: &HashMap<i64, Vec2>,
    base: DividerPosition,
    viewport_height: f32,
    mode: &str,
    visible_done: &HashSet<i64>,
) -> (DividerPosition, Vec<(i64, f64, f64)>) {
    let default_done = (viewport_height * 0.22).max(44.0);
    let default_review = (viewport_height * 0.36).max(default_done + MIN_REVIEW_HEIGHT);
    let done_base = if base.done_y > 0.0 {
        base.done_y
    } else {
        default_done
    };
    let review_base = if base.review_y > 0.0 {
        base.review_y
    } else {
        default_review
    };
    let mut changes = Vec::new();

    let mut done: Vec<&Task> = tasks
        .iter()
        .filter(|task| Stage::parse(&task.stage) == Stage::Done && visible_done.contains(&task.id))
        .collect();
    sort_stacked_tasks(&mut done, mode);
    let done_ids: Vec<i64> = done.into_iter().map(|task| task.id).collect();
    let mut cursor = 14.0;
    for id in done_ids {
        let height = sizes
            .get(&id)
            .copied()
            .unwrap_or(Vec2::new(TASK_WIDTH, 96.0))
            .y
            .max(TASK_MIN_HEIGHT);
        if let Some(task) = tasks.iter_mut().find(|task| task.id == id) {
            if (task.x - 20.0).abs() > 0.01 || (task.y - cursor as f64).abs() > 0.01 {
                task.x = 20.0;
                task.y = cursor as f64;
                changes.push((id, task.x, task.y));
            }
        }
        cursor += height + 10.0;
    }
    let done_y = done_base.max(if cursor > 14.0 {
        cursor + 36.0
    } else {
        default_done
    });

    let mut review: Vec<&Task> = tasks
        .iter()
        .filter(|task| Stage::parse(&task.stage) == Stage::Review)
        .collect();
    sort_stacked_tasks(&mut review, mode);
    let review_ids: Vec<i64> = review.into_iter().map(|task| task.id).collect();
    cursor = done_y + 16.0;
    for id in review_ids {
        let height = sizes
            .get(&id)
            .copied()
            .unwrap_or(Vec2::new(TASK_WIDTH, 96.0))
            .y
            .max(TASK_MIN_HEIGHT);
        if let Some(task) = tasks.iter_mut().find(|task| task.id == id) {
            if (task.x - 20.0).abs() > 0.01 || (task.y - cursor as f64).abs() > 0.01 {
                task.x = 20.0;
                task.y = cursor as f64;
                changes.push((id, task.x, task.y));
            }
        }
        cursor += height + 10.0;
    }
    let review_y = review_base
        .max(done_y + MIN_REVIEW_HEIGHT)
        .max(if cursor > done_y + 16.0 {
            cursor + 36.0
        } else {
            done_y + MIN_REVIEW_HEIGHT
        });
    (DividerPosition { done_y, review_y }, changes)
}

fn normalize_todo_layout(
    tasks: &mut [Task],
    sizes: &HashMap<i64, Vec2>,
    max_width: f32,
    top: f32,
) -> Vec<(i64, f64, f64)> {
    let mut ids: Vec<i64> = tasks
        .iter()
        .filter(|task| Stage::parse(&task.stage) == Stage::Todo)
        .map(|task| task.id)
        .collect();
    ids.sort_by(|a, b| {
        let left = tasks.iter().find(|task| task.id == *a).unwrap();
        let right = tasks.iter().find(|task| task.id == *b).unwrap();
        left.y
            .partial_cmp(&right.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                left.x
                    .partial_cmp(&right.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut placed: Vec<LayoutRect> = Vec::new();
    let mut changes = Vec::new();
    for id in ids {
        let Some(task) = tasks.iter_mut().find(|task| task.id == id) else {
            continue;
        };
        let size = sizes
            .get(&id)
            .copied()
            .unwrap_or(Vec2::new(TASK_WIDTH, 96.0));
        let desired = LayoutRect {
            x: task.x as f32,
            y: task.y as f32,
            w: size.x,
            h: size.y,
        };
        let needs_adjust = desired.x < 16.0
            || desired.y < top
            || desired.right() > max_width - 16.0
            || placed.iter().any(|rect| desired.intersects(*rect));
        let actual = if needs_adjust {
            find_free_rect(desired, &placed, max_width, top)
        } else {
            desired
        };
        placed.push(actual);
        if (task.x - actual.x as f64).abs() > 0.01 || (task.y - actual.y as f64).abs() > 0.01 {
            task.x = actual.x as f64;
            task.y = actual.y as f64;
            changes.push((id, task.x, task.y));
        }
    }
    changes
}

fn align_todo_tasks(
    tasks: &mut [Task],
    sizes: &HashMap<i64, Vec2>,
    top: f32,
    append: &HashSet<i64>,
) -> Vec<(i64, f64, f64)> {
    let mut ordered: Vec<Task> = tasks
        .iter()
        .filter(|task| Stage::parse(&task.stage) == Stage::Todo)
        .cloned()
        .collect();
    ordered.sort_by(|a, b| {
        let a_new = append.contains(&a.id);
        let b_new = append.contains(&b.id);
        a_new
            .cmp(&b_new)
            .then_with(|| {
                if a_new && b_new {
                    a.created_at.cmp(&b.created_at)
                } else {
                    a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal)
                }
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut cursor = top;
    let mut changes = Vec::new();
    for ordered_task in ordered {
        if let Some(task) = tasks.iter_mut().find(|task| task.id == ordered_task.id) {
            if (task.x - 20.0).abs() > 0.01 || (task.y - cursor as f64).abs() > 0.01 {
                task.x = 20.0;
                task.y = cursor as f64;
                changes.push((task.id, task.x, task.y));
            }
            cursor += sizes
                .get(&task.id)
                .copied()
                .unwrap_or(Vec2::new(TASK_WIDTH, 96.0))
                .y
                .max(TASK_MIN_HEIGHT)
                + GAP;
        }
    }
    changes
}

fn normal_card_size(ui: &egui::Ui, task: &Task) -> Vec2 {
    let galley = ui.fonts(|fonts| {
        fonts.layout(
            task.content.clone(),
            FontId::proportional(14.0),
            Color32::WHITE,
            TASK_WIDTH - 20.0,
        )
    });
    Vec2::new(TASK_WIDTH, (galley.size().y + 64.0).max(88.0))
}

fn paint_divider(
    _ui: &egui::Ui,
    painter: &egui::Painter,
    left: f32,
    right: f32,
    y: f32,
    label: &str,
) {
    painter.line_segment(
        [Pos2::new(left + 12.0, y), Pos2::new(right - 12.0, y)],
        Stroke::new(1.0, crate::theme::BORDER),
    );
    painter.text(
        Pos2::new(left + 20.0, y - 6.0),
        egui::Align2::LEFT_BOTTOM,
        label,
        FontId::proportional(11.5),
        crate::theme::TEXT_FAINT,
    );
}

fn format_time(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp_millis(timestamp)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%m/%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn format_time_full(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp_millis(timestamp)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

fn load_dividers(prefs: &Preferences) -> HashMap<i64, DividerPosition> {
    let Some(values) = prefs.get_json::<HashMap<String, serde_json::Value>>(DIVIDER_KEY) else {
        return HashMap::new();
    };
    values
        .into_iter()
        .filter_map(|(id, value)| {
            let id = id.parse().ok()?;
            let position = if let Some(number) = value.as_f64() {
                DividerPosition {
                    done_y: number as f32,
                    review_y: 0.0,
                }
            } else {
                serde_json::from_value(value).ok()?
            };
            Some((id, position))
        })
        .collect()
}

fn load_scroll_positions(prefs: &Preferences) -> HashMap<i64, ScrollPosition> {
    prefs
        .get_json::<HashMap<String, ScrollPosition>>(SCROLL_KEY)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(id, position)| Some((id.parse().ok()?, position)))
        .collect()
}

fn load_align_modes(prefs: &Preferences) -> HashMap<i64, bool> {
    let Some(values) = prefs.get_json::<HashMap<String, serde_json::Value>>(ALIGN_KEY) else {
        return HashMap::new();
    };
    values
        .into_iter()
        .filter_map(|(id, value)| {
            let enabled = value
                .as_bool()
                .or_else(|| value.as_i64().map(|value| value != 0))
                .unwrap_or(false);
            Some((id.parse().ok()?, enabled))
        })
        .collect()
}

fn load_done_visible(prefs: &Preferences) -> HashMap<i64, usize> {
    prefs
        .get_json::<HashMap<String, usize>>(DONE_VISIBLE_KEY)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(id, value)| Some((id.parse().ok()?, value)))
        .collect()
}

fn save_dividers(
    prefs: &mut Preferences,
    shared: &mut UiState,
    values: &HashMap<i64, DividerPosition>,
) {
    let encoded: HashMap<String, DividerPosition> = values
        .iter()
        .map(|(id, value)| (id.to_string(), *value))
        .collect();
    if let Err(error) = prefs.set_json(DIVIDER_KEY, &encoded) {
        shared.error(format!("保存分界线失败：{error}"));
    }
}

fn save_folder_order(prefs: &mut Preferences, shared: &mut UiState, values: &HashMap<String, i64>) {
    if let Err(error) = prefs.set_json(FOLDER_ORDER_KEY, values) {
        shared.error(format!("保存任务夹顺序失败：{error}"));
    }
}

fn save_done_sort(prefs: &mut Preferences, shared: &mut UiState, values: &HashMap<i64, String>) {
    let encoded: HashMap<String, String> = values
        .iter()
        .map(|(id, value)| (id.to_string(), value.clone()))
        .collect();
    if let Err(error) = prefs.set_json(DONE_SORT_KEY, &encoded) {
        shared.error(format!("保存排序偏好失败：{error}"));
    }
}

fn save_done_visible(prefs: &mut Preferences, shared: &mut UiState, values: &HashMap<i64, usize>) {
    let encoded: HashMap<String, usize> = values
        .iter()
        .map(|(id, value)| (id.to_string(), *value))
        .collect();
    if let Err(error) = prefs.set_json(DONE_VISIBLE_KEY, &encoded) {
        shared.error(format!("保存已完成分页失败：{error}"));
    }
}

fn save_align_modes(prefs: &mut Preferences, shared: &mut UiState, values: &HashMap<i64, bool>) {
    let encoded: HashMap<String, i64> = values
        .iter()
        .filter(|(_, enabled)| **enabled)
        .map(|(id, enabled)| (id.to_string(), i64::from(*enabled)))
        .collect();
    if let Err(error) = prefs.set_json(ALIGN_KEY, &encoded) {
        shared.error(format!("保存对齐偏好失败：{error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: i64, stage: Stage, x: f64, y: f64) -> Task {
        Task {
            id,
            folder_id: 1,
            content: format!("任务 {id}"),
            is_completed: stage == Stage::Done,
            stage: stage.as_str().to_string(),
            created_at: id,
            sort_order: id,
            x,
            y,
            calendar_date: None,
        }
    }

    #[test]
    fn sticky_content_roundtrip_and_plain_fallback() {
        let parsed = parse_sticky_content("  ###  标题  \n\n  第一行\n第二行");
        assert_eq!(parsed.title, "标题");
        assert_eq!(parsed.body, "第一行\n第二行");
        assert_eq!(
            compose_sticky_content(&parsed.title, &parsed.body),
            "### 标题\n\n第一行\n第二行"
        );
        assert_eq!(parse_sticky_content("普通文本").body, "普通文本");
        assert_eq!(parse_sticky_content("### 仅标题").body, "");
        assert_eq!(compose_sticky_content("", "只有正文"), "只有正文");
    }

    #[test]
    fn sticky_search_covers_title_and_body_case_insensitively() {
        let mut note = task(1, Stage::Todo, 0.0, 0.0);
        note.content = compose_sticky_content("Meeting", "讨论 Rust GUI");
        assert!(sticky_matches(&note, "meeting"));
        assert!(sticky_matches(&note, "gui"));
        assert!(!sticky_matches(&note, "不存在"));
    }

    #[test]
    fn stage_cycle_and_drop_boundaries_are_consistent() {
        assert_eq!(Stage::Todo.next(), Stage::Review);
        assert_eq!(Stage::Review.next(), Stage::Done);
        assert_eq!(Stage::Done.next(), Stage::Todo);
        assert_eq!(Stage::from_drop(99.0, 100.0, 250.0), Stage::Done);
        assert_eq!(Stage::from_drop(100.0, 100.0, 250.0), Stage::Review);
        assert_eq!(Stage::from_drop(249.0, 100.0, 250.0), Stage::Review);
        assert_eq!(Stage::from_drop(250.0, 100.0, 250.0), Stage::Todo);
        assert_eq!(Stage::parse("legacy"), Stage::Todo);
    }

    #[test]
    fn paste_split_handles_crlf_blank_lines_and_trailing_space() {
        let text = " 第一项  \r\n\r\n第二项\t\n   \n第三项\r第四项";
        assert_eq!(
            split_pasted_tasks(text),
            vec!["第一项", "第二项", "第三项", "第四项"]
        );
        assert!(split_pasted_tasks(" \n\t\r\n").is_empty());
    }

    #[test]
    fn folder_and_sticky_reordering_preserve_all_ids() {
        let mut ids = vec![1, 2, 3, 4];
        assert!(move_in_order(&mut ids, 1, 1));
        assert_eq!(ids, vec![2, 1, 3, 4]);
        assert!(move_in_order(&mut ids, 4, -2));
        assert_eq!(ids, vec![2, 4, 1, 3]);
        assert!(!move_in_order(&mut ids, 3, 10));
        assert_eq!(ids, vec![2, 4, 1, 3]);
        let mut notes = vec![
            task(3, Stage::Todo, 0.0, 0.0),
            task(1, Stage::Todo, 0.0, 0.0),
            task(2, Stage::Todo, 0.0, 0.0),
        ];
        sort_sticky_tasks(&mut notes);
        assert_eq!(
            notes.iter().map(|note| note.id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn free_layout_resolves_resize_and_edit_overlaps() {
        let mut tasks = vec![
            task(1, Stage::Todo, 300.0, 300.0),
            task(2, Stage::Todo, 300.0, 300.0),
            task(3, Stage::Todo, 300.0, 300.0),
        ];
        let sizes = [
            (1, Vec2::new(220.0, 90.0)),
            (2, Vec2::new(220.0, 140.0)),
            (3, Vec2::new(220.0, 70.0)),
        ]
        .into_iter()
        .collect();
        let changes = normalize_todo_layout(&mut tasks, &sizes, 520.0, 250.0);
        assert_eq!(changes.len(), 3);
        let rects: Vec<LayoutRect> = tasks
            .iter()
            .map(|task| {
                let size = sizes[&task.id];
                LayoutRect {
                    x: task.x as f32,
                    y: task.y as f32,
                    w: size.x,
                    h: size.y,
                }
            })
            .collect();
        for (index, rect) in rects.iter().enumerate() {
            assert!(rect.y >= 250.0);
            assert!(rect.right() <= 504.0);
            assert!(!rects[..index].iter().any(|other| rect.intersects(*other)));
        }
    }

    #[test]
    fn stacked_layout_orders_stages_and_expands_dividers() {
        let mut tasks = vec![
            task(1, Stage::Done, 400.0, 0.0),
            task(2, Stage::Done, 400.0, 0.0),
            task(3, Stage::Review, 400.0, 0.0),
            task(4, Stage::Todo, 20.0, 500.0),
        ];
        let sizes = tasks
            .iter()
            .map(|task| (task.id, Vec2::new(220.0, 100.0)))
            .collect();
        let visible = [1, 2].into_iter().collect();
        let (lines, changes) = layout_stacked_tasks(
            &mut tasks,
            &sizes,
            DividerPosition::default(),
            600.0,
            "date",
            &visible,
        );
        assert_eq!(changes.len(), 3);
        assert_eq!(tasks[0].y, 14.0);
        assert_eq!(tasks[1].y, 124.0);
        assert!(lines.done_y >= 260.0);
        assert!(tasks[2].y >= lines.done_y as f64 + 16.0);
        assert!(lines.review_y >= lines.done_y + MIN_REVIEW_HEIGHT);
        assert_eq!(tasks[3].y, 500.0);
    }

    #[test]
    fn cross_folder_conversion_keeps_sticky_format_contract() {
        assert_eq!(
            convert_between_folders("标题\n正文\n第二行", false, true),
            "### 标题\n\n正文\n第二行"
        );
        assert_eq!(
            convert_between_folders("### 标题\n\n正文", true, false),
            "标题\n正文"
        );
        assert_eq!(
            convert_between_folders("### 标题\n\n正文", true, true),
            "### 标题\n\n正文"
        );
    }
}
