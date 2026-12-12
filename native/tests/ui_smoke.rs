use egui_kittest::{kittest::Queryable, Harness};
use glass_canvas_native::app::{AppMode, NativeApp};
use glass_canvas_native::db;
use glass_canvas_native::store::Store;

fn app() -> (tempfile::TempDir, NativeApp) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
    let folder = db::create_folder(&store.conn, "验收任务夹").unwrap();
    db::create_task(&store.conn, folder.id, "验收任务", 20.0, 120.0).unwrap();
    let map = db::create_mindmap(&store.conn, "验收导图").unwrap();
    db::create_mindmap_node(&store.conn, map.id, "验收节点", 20.0, 20.0).unwrap();
    db::create_image_folder(&store.conn, "验收图片夹").unwrap();
    let app = NativeApp::with_store(store);
    (tmp, app)
}

#[test]
fn native_window_switches_all_modes_and_opens_settings() {
    let (_tmp, app) = app();
    let mut harness = Harness::new_state(|ctx, app| app.ui(ctx), app);
    assert_eq!(harness.state().mode, AppMode::Tasks);

    harness.get_by_label("💡 思维").click();
    harness.run();
    assert_eq!(harness.state().mode, AppMode::Mind);

    harness.get_by_label("🎨 图片").click();
    harness.run();
    assert_eq!(harness.state().mode, AppMode::Images);

    harness.get_by_label("📋 任务").click();
    harness.run();
    assert_eq!(harness.state().mode, AppMode::Tasks);

    harness.get_by_label("⚙ 设置").click();
    harness.run();
    assert!(harness.state().ui.settings_open);
    harness.get_by_label("常驻显示卡片操作按钮").click();
    harness.run();
    let settings = harness
        .state()
        .prefs
        .get_json::<serde_json::Value>("glassCanvas.settings")
        .unwrap();
    assert_eq!(
        settings.get("cardActions").and_then(|v| v.as_bool()),
        Some(true)
    );
}

#[test]
fn task_create_and_stage_change_through_real_widgets() {
    let (_tmp, app) = app();
    let mut harness = Harness::new_state(|ctx, app| app.ui(ctx), app);
    let folder = harness
        .state()
        .store
        .folders()
        .unwrap()
        .into_iter()
        .find(|f| f.name == "验收任务夹")
        .unwrap();

    harness.get_by_label("＋ 新建").click();
    harness.run();
    harness.get_by_label("任务内容").type_text("原生新增任务");
    harness.run();
    harness.get_by_label("保存（Ctrl/⌘+Enter）").click();
    harness.run();
    let tasks = harness.state().store.tasks(folder.id).unwrap();
    assert!(tasks
        .iter()
        .any(|t| t.content == "原生新增任务" && t.stage == "todo"));

    harness.get_all_by_label("? 待确认").last().unwrap().click();
    harness.run();
    let tasks = harness.state().store.tasks(folder.id).unwrap();
    assert!(tasks
        .iter()
        .any(|t| t.content == "原生新增任务" && t.stage == "review"));
}

#[test]
fn quick_note_saves_without_leaving_current_folder() {
    let (_tmp, app) = app();
    let mut harness = Harness::new_state(|ctx, app| app.ui(ctx), app);
    let active = harness
        .state()
        .store
        .folders()
        .unwrap()
        .into_iter()
        .find(|f| f.name == "验收任务夹")
        .unwrap()
        .id;
    harness.state_mut().tasks.open_quick_note();
    harness.run();
    harness
        .get_by_role(accesskit::Role::TextInput)
        .type_text("速记标题");
    harness
        .get_by_role(accesskit::Role::MultilineTextInput)
        .type_text("速记正文");
    harness.run();
    harness.get_by_label("保存").click();
    harness.run();
    let state = harness.state();
    let sticky = state
        .store
        .folders()
        .unwrap()
        .into_iter()
        .find(|f| f.name == "速记夹")
        .unwrap();
    let notes = state.store.tasks(sticky.id).unwrap();
    assert!(notes
        .iter()
        .any(|t| t.content == "### 速记标题\n\n速记正文"));
    assert_eq!(state.store.tasks(active).unwrap().len(), 1);
}

#[test]
fn mindmap_create_rename_and_font_controls_use_real_database() {
    let (_tmp, app) = app();
    let mut harness = Harness::new_state(|ctx, app| app.ui(ctx), app);
    harness.get_by_label("💡 思维").click();
    harness.run();
    harness.get_by_label("＋ 新建思维导图").click();
    harness.run();
    harness
        .get_by_role(accesskit::Role::TextInput)
        .type_text(" · 原生");
    harness.run();
    harness.get_by_label("保存").click();
    harness.run();
    assert!(harness
        .state()
        .store
        .maps()
        .unwrap()
        .iter()
        .any(|m| m.name.contains("原生")));
    let before = harness
        .state()
        .store
        .maps()
        .unwrap()
        .into_iter()
        .find(|m| m.name.contains("原生"))
        .unwrap()
        .font_size;
    harness.get_by_label("A＋").click();
    harness.run();
    let after = harness
        .state()
        .store
        .maps()
        .unwrap()
        .into_iter()
        .find(|m| m.name.contains("原生"))
        .unwrap()
        .font_size;
    assert_eq!(after, before + 1);
}

#[test]
fn dropped_png_is_imported_to_image_folder_and_disk() {
    let (_tmp, app) = app();
    let mut harness = Harness::new_state(|ctx, app| app.ui(ctx), app);
    harness.get_by_label("🎨 图片").click();
    harness.run();
    let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 120, 240, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let png_bytes = bytes.into_inner();
    harness.input_mut().dropped_files.push(egui::DroppedFile {
        path: None,
        name: "drop.png".into(),
        mime: "image/png".into(),
        bytes: Some(png_bytes.clone().into()),
        last_modified: None,
    });
    harness.run_steps(8);
    let state = harness.state();
    let folder = state.store.image_folders().unwrap().remove(0);
    let items = state.store.image_items(folder.id).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].file_name.ends_with(".png"));
    assert_eq!(items[0].title, "拖入图片");
    let path = state
        .store
        .data_dir
        .join("images")
        .join(&items[0].file_path);
    assert_eq!(std::fs::read(path).unwrap(), png_bytes);
}

#[test]
fn settings_title_and_auto_update_are_persisted_to_disk() {
    let (tmp, app) = app();
    let mut harness = Harness::new_state(|ctx, app| app.ui(ctx), app);
    harness.get_by_label("⚙ 设置").click();
    harness.run();

    harness
        .get_by_role(accesskit::Role::TextInput)
        .type_text(" · 原生");
    harness.get_by_label("冷启动自动检查更新").click();
    harness.run();

    let prefs = glass_canvas_native::prefs::Preferences::load(tmp.path());
    assert_eq!(
        prefs.get_string("glassCanvas.appTitle", ""),
        "玻光画布 · 原生"
    );
    assert!(!prefs.get_bool("glassCanvas.update.auto", true));
    assert!(harness.query_by_label("玻光画布 · 原生").is_some());
}
