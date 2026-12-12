use crate::images::ImagesState;
use crate::mindmap::MindState;
use crate::prefs::Preferences;
use crate::store::Store;
use crate::tasks::TasksState;
use crate::theme;
use crate::update::UpdateState;
use crate::widgets::{confirm_dialog, ImageClipboard, Toast};
use eframe::egui;
use egui::{Context, FontFamily, RichText};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Tasks,
    Mind,
    Images,
}

pub struct UiState {
    pub toast: Option<Toast>,
    pub shared_clip: ImageClipboard,
    pub images_dirty: bool,
    pub settings_open: bool,
    pub restore_open: bool,
    pub update: UpdateState,
}

impl UiState {
    pub fn toast(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast::new(message, false));
    }
    pub fn error(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast::new(message, true));
    }
}

pub struct NativeApp {
    pub store: Store,
    pub prefs: Preferences,
    pub mode: AppMode,
    pub tasks: TasksState,
    pub mind: MindState,
    pub images: ImagesState,
    pub ui: UiState,
    window_title: String,
    title_draft: String,
}

impl NativeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_cjk_fonts(&cc.egui_ctx);
        crate::theme::apply(&cc.egui_ctx);
        let store = Store::open().expect("无法初始化本地 SQLite 数据库");
        let mut app = Self::with_store(store);
        if app.prefs.get_bool("glassCanvas.update.auto", true) {
            let dismissed = app.prefs.get_i64("glassCanvas.update.dismissed", 0);
            let age = crate::db::now_millis().saturating_sub(dismissed);
            if dismissed == 0 || age >= 24 * 3600 * 1000 {
                app.ui.update.check(env!("CARGO_PKG_VERSION"), true);
            }
        }
        app
    }

    /// 测试与无头 GUI 验收使用同一个真实应用状态，只是不触发网络更新检查。
    pub fn with_store(store: Store) -> Self {
        let prefs = Preferences::load(&store.data_dir);
        let title_draft = prefs.get_string("glassCanvas.appTitle", "玻光画布");
        Self {
            tasks: TasksState::new(&store, &prefs),
            mind: MindState::new(&store, &prefs),
            images: ImagesState::new(&store, &prefs),
            store,
            prefs,
            mode: AppMode::Tasks,
            ui: UiState {
                toast: None,
                shared_clip: ImageClipboard::default(),
                images_dirty: false,
                settings_open: false,
                restore_open: false,
                update: UpdateState::default(),
            },
            window_title: String::new(),
            title_draft,
        }
    }

    fn reload_all(&mut self) {
        self.prefs = Preferences::load(&self.store.data_dir);
        self.title_draft = self.prefs.get_string("glassCanvas.appTitle", "玻光画布");
        self.tasks = TasksState::new(&self.store, &self.prefs);
        self.mind = MindState::new(&self.store, &self.prefs);
        self.images = ImagesState::new(&self.store, &self.prefs);
    }

    fn settings(&mut self, ctx: &Context) {
        if !self.ui.settings_open {
            return;
        }
        let mut open = self.ui.settings_open;
        egui::Window::new("设置")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("外观")
                        .size(12.0)
                        .color(theme::TEXT_FAINT)
                        .strong(),
                );
                ui.horizontal(|ui| {
                    ui.label("应用标题");
                    let response = ui.add_sized(
                        [220.0, 26.0],
                        egui::TextEdit::singleline(&mut self.title_draft),
                    );
                    if response.changed() {
                        let title = self.title_draft.trim().chars().take(20).collect::<String>();
                        if !title.is_empty() {
                            self.prefs.set_string("glassCanvas.appTitle", title);
                        }
                    }
                    if response.lost_focus() {
                        let title: String = if self.title_draft.trim().is_empty() {
                            "玻光画布".into()
                        } else {
                            self.title_draft.trim().chars().take(20).collect()
                        };
                        self.title_draft = title.clone();
                        self.prefs.set_string("glassCanvas.appTitle", title);
                    }
                });
                let mut card_actions = self
                    .prefs
                    .get_json::<serde_json::Value>("glassCanvas.settings")
                    .and_then(|v| v.get("cardActions")?.as_bool())
                    .unwrap_or(false);
                if ui
                    .checkbox(&mut card_actions, "常驻显示卡片操作按钮")
                    .changed()
                {
                    let _ = self.prefs.set_json(
                        "glassCanvas.settings",
                        &serde_json::json!({ "cardActions": card_actions }),
                    );
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new("数据与备份")
                        .size(12.0)
                        .color(theme::TEXT_FAINT)
                        .strong(),
                );
                ui.label(
                    egui::RichText::new(format!("数据目录：{}", self.store.data_dir.display()))
                        .size(12.5)
                        .color(theme::TEXT_MUTED),
                );
                if ui.add(theme::soft_button("打开数据目录")).clicked() {
                    if let Err(e) = self.store.open_data_dir() {
                        self.ui.error(format!("打开失败：{e}"));
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button("完整备份").clicked() {
                        let name = format!(
                            "玻光画布备份-{}.zip",
                            chrono::Local::now().format("%Y%m%d-%H%M")
                        );
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name(&name)
                            .add_filter("Zip", &["zip"])
                            .save_file()
                        {
                            match self.store.backup(&path, self.prefs.values().clone()) {
                                Ok(report) => self.ui.toast(format!(
                                    "备份完成：{} 张图片，{} 字节",
                                    report.image_count, report.size
                                )),
                                Err(e) => self.ui.error(format!("备份失败：{e}")),
                            }
                        }
                    }
                    if ui.button("从备份恢复").clicked() {
                        self.ui.restore_open = true;
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("检查更新").clicked() {
                        self.ui.update.check(env!("CARGO_PKG_VERSION"), false);
                    }
                    ui.label(format!("当前版本 v{}", env!("CARGO_PKG_VERSION")));
                });
                let mut auto = self.prefs.get_bool("glassCanvas.update.auto", true);
                if ui.checkbox(&mut auto, "冷启动自动检查更新").changed() {
                    self.prefs.set_bool("glassCanvas.update.auto", auto);
                }
                if !self.ui.update.status.is_empty() {
                    ui.label(self.ui.update.status.clone());
                }
                ui.add_space(8.0);
                ui.label(RichText::new("纯 Rust 原生版 · 数据与旧版完全兼容").weak());
            });
        self.ui.settings_open = open;
    }

    fn restore(&mut self, ctx: &Context) {
        if confirm_dialog(
            ctx,
            &mut self.ui.restore_open,
            "从备份恢复",
            "将覆盖当前数据库、图片与配置。确定继续？",
            true,
        ) == Some(true)
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Zip", &["zip"])
                .pick_file()
            {
                match self.store.restore(&path) {
                    Ok(report) => {
                        if let Some(storage) = report.storage {
                            self.prefs.replace_all(storage);
                        }
                        self.reload_all();
                        self.ui.toast("备份已恢复，所有模块已重新加载");
                    }
                    Err(e) => self.ui.error(format!("恢复失败：{e}")),
                }
            }
        }
    }

    fn update_window(&mut self, ctx: &Context) {
        let was_busy = self.ui.update.checking || self.ui.update.downloading;
        self.ui.update.poll();
        if was_busy || self.ui.update.checking || self.ui.update.downloading {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !self.ui.update.visible {
            return;
        }
        let mut open = self.ui.update.visible;
        egui::Window::new("应用更新")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(460.0)
            .show(ctx, |ui| {
                if self.ui.update.checking {
                    ui.label("正在检查更新…");
                    return;
                }
                if let Some(info) = self.ui.update.info.clone() {
                    ui.heading(format!("发现新版本 v{}", info.version));
                    ui.label(if info.notes.is_empty() {
                        "（此版本没有更新说明）"
                    } else {
                        &info.notes
                    });
                    ui.add_space(12.0);
                    if self.ui.update.downloading {
                        ui.spinner();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("稍后").clicked() {
                            self.prefs
                                .set_i64("glassCanvas.update.dismissed", crate::db::now_millis());
                            self.ui.update.visible = false;
                        }
                        if ui
                            .add_enabled(
                                !self.ui.update.downloading,
                                egui::Button::new("下载并安装"),
                            )
                            .clicked()
                        {
                            self.ui.update.download();
                        }
                    });
                } else {
                    ui.label(if self.ui.update.status.is_empty() {
                        "未获取到更新信息"
                    } else {
                        &self.ui.update.status
                    });
                    if ui.button("关闭").clicked() {
                        self.ui.update.visible = false;
                    }
                }
                if !self.ui.update.status.is_empty() && self.ui.update.info.is_some() {
                    ui.label(self.ui.update.status.clone());
                }
            });
        self.ui.update.visible = open;
    }
}

impl eframe::App for NativeApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

impl NativeApp {
    pub fn ui(&mut self, ctx: &Context) {
        crate::theme::ensure_applied(ctx);
        let title = format!(
            "{} · 任务管理",
            self.prefs.get_string("glassCanvas.appTitle", "玻光画布")
        );
        if title != self.window_title {
            self.window_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Q) && i.modifiers.command) {
            self.tasks.open_quick_note();
        }
        egui::TopBottomPanel::top("app-top")
            .frame(
                egui::Frame::NONE
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(9.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.5, theme::ACCENT);
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(
                            self.prefs.get_string("glassCanvas.appTitle", "玻光画布"),
                        )
                        .size(16.5)
                        .strong()
                        .color(theme::TEXT),
                    );
                    ui.add_space(14.0);
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(28, 31, 38, 14))
                        .corner_radius(11.0)
                        .inner_margin(egui::Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (mode, label, hint) in [
                                    (AppMode::Tasks, "📋 任务", "任务与速记"),
                                    (AppMode::Mind, "💡 思维", "思维导图"),
                                    (AppMode::Images, "🎨 图片", "图片墙"),
                                ] {
                                    if ui
                                        .add(theme::tab_button(label, self.mode == mode))
                                        .on_hover_text(hint)
                                        .clicked()
                                    {
                                        self.mode = mode;
                                    }
                                }
                            });
                        });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(theme::soft_button("⚙ 设置"))
                            .on_hover_text("设置、备份与更新")
                            .clicked()
                        {
                            self.ui.settings_open = true;
                        }
                    });
                });
                theme::panel_underline(ui);
            });
        if self.mode == AppMode::Images && self.ui.images_dirty {
            self.images = ImagesState::new(&self.store, &self.prefs);
            self.ui.images_dirty = false;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG))
            .show(ctx, |ui| {
                theme::paint_backdrop(ui);
                match self.mode {
                    AppMode::Tasks => {
                        self.tasks
                            .show(ui, &mut self.store, &mut self.prefs, &mut self.ui)
                    }
                    AppMode::Mind => {
                        self.mind
                            .show(ui, &mut self.store, &mut self.prefs, &mut self.ui)
                    }
                    AppMode::Images => {
                        self.images
                            .show(ui, &mut self.store, &mut self.prefs, &mut self.ui)
                    }
                }
            });
        self.settings(ctx);
        self.restore(ctx);
        self.update_window(ctx);
        if self.ui.toast.as_ref().is_some_and(Toast::is_expired) {
            self.ui.toast = None;
        }
        if let Some(toast) = &self.ui.toast {
            toast.show(ctx);
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}

fn install_cjk_fonts(ctx: &Context) {
    let candidates: &[&str] = if cfg!(windows) {
        &["C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/simhei.ttf"]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/opentype/noto-cjk-otf/NotoSansCJKsc-Regular.otf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
    };
    let Some(bytes) = candidates.iter().find_map(|path| std::fs::read(path).ok()) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("cjk".into(), egui::FontData::from_owned(bytes).into());
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .push("cjk".into());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("cjk".into());
    ctx.set_fonts(fonts);
}
