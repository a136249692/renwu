use egui_kittest::{kittest::Queryable, Harness};
use glass_canvas_native::app::NativeApp;
use glass_canvas_native::db::{self, Folder, Task};
use glass_canvas_native::prefs::Preferences;
use glass_canvas_native::store::Store;
use std::collections::HashMap;
use tempfile::TempDir;

fn fixture(content: &str) -> (TempDir, NativeApp, Folder, Folder, Folder, Task) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
    let work = db::create_folder(&store.conn, "工作").unwrap();
    let archive = db::create_folder(&store.conn, "归档").unwrap();
    let sticky = db::create_folder(&store.conn, "速记夹").unwrap();
    let task = db::create_task(&store.conn, work.id, content, 20.0, 320.0).unwrap();
    let app = NativeApp::with_store(store);
    (tmp, app, work, archive, sticky, task)
}

fn harness(app: NativeApp) -> Harness<'static, NativeApp> {
    Harness::builder()
        .with_size([1280.0, 900.0])
        .build_state(|ctx, app| app.ui(ctx), app)
}

fn disk_prefs(tmp: &TempDir) -> Preferences {
    Preferences::load(tmp.path())
}

fn widget_center(harness: &Harness<'_, NativeApp>, label: &'static str) -> egui::Pos2 {
    let bounds = harness.get_by_label(label).raw_bounds().unwrap();
    egui::Pos2::new(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    )
}

fn drag_widget(harness: &mut Harness<'_, NativeApp>, label: &'static str, delta: egui::Vec2) {
    let start = widget_center(harness, label);
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(start));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::default(),
    });
    harness.step();
    for step in 1..=8 {
        let position = start + delta * (step as f32 / 8.0);
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(position));
        harness.step();
    }
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: start + delta,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    });
    harness.step();
    harness.run();
}

#[test]
fn edit_task_persists_history_and_displays_it_in_the_editor() {
    let (_tmp, app, work, _archive, _sticky, task) = fixture("原始任务");
    let mut harness = harness(app);

    harness.get_by_label("任务卡片：原始任务").click();
    harness.run();
    harness.get_by_label("编辑").click();
    harness.run();
    let editor = harness.get_by_label("任务内容");
    editor.type_text("（已编辑）");
    harness.run();
    harness.get_by_label("保存（Ctrl/⌘+Enter）").click();
    harness.run();

    let saved = harness
        .state()
        .store
        .tasks(work.id)
        .unwrap()
        .into_iter()
        .find(|item| item.id == task.id)
        .unwrap();
    assert_eq!(saved.content, "原始任务（已编辑）");
    let history = db::list_task_history(&harness.state().store.conn, task.id).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].old_content, "原始任务");
    assert_eq!(history[0].new_content, "原始任务（已编辑）");
    assert_eq!(history[0].change_type, "edit");

    harness.get_by_label("历史").click();
    harness.run();
    assert!(harness.query_by_label("编辑历史（新到旧）").is_some());
    assert!(harness.query_by_label("旧：原始任务").is_some());
    assert!(harness.query_by_label("新：原始任务（已编辑）").is_some());
}

#[test]
fn calendar_stage_and_delete_controls_update_sqlite() {
    let (_tmp, app, work, _archive, _sticky, task) = fixture("待验收任务");
    let mut harness = harness(app);

    harness.get_by_label("任务卡片：待验收任务").click();
    harness.run();
    harness.get_by_label("日历日期").click();
    harness.run();
    harness
        .get_by_role(accesskit::Role::TextInput)
        .type_text("2027-01-02");
    harness.run();
    harness.get_by_label("保存").click();
    harness.run();

    let saved = harness.state().store.tasks(work.id).unwrap().remove(0);
    assert_eq!(saved.calendar_date.as_deref(), Some("2027-01-02"));
    let calendar = db::list_calendar_tasks(&harness.state().store.conn).unwrap();
    assert_eq!(calendar.len(), 1);
    assert_eq!(calendar[0].id, task.id);

    harness.get_by_label("? 待确认").click();
    harness.run();
    let review = harness.state().store.tasks(work.id).unwrap().remove(0);
    assert_eq!(review.stage, "review");
    assert!(!review.is_completed);

    harness.get_by_label("✓ 完成").click();
    harness.run();
    let done = harness.state().store.tasks(work.id).unwrap().remove(0);
    assert_eq!(done.stage, "done");
    assert!(done.is_completed);

    harness.get_by_label("↩ 恢复").click();
    harness.run();
    let restored = harness.state().store.tasks(work.id).unwrap().remove(0);
    assert_eq!(restored.stage, "todo");
    assert!(!restored.is_completed);

    harness.get_by_label("删除任务：待验收任务").click();
    harness.run();
    harness.get_by_label("确认删除").click();
    harness.run();
    assert!(harness.state().store.tasks(work.id).unwrap().is_empty());
    let remaining: i64 = harness
        .state()
        .store
        .conn
        .query_row("SELECT COUNT(*) FROM tasks WHERE id=?1", [task.id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(remaining, 0);
}

#[test]
fn sticky_create_search_view_and_delete_use_real_widgets_and_storage() {
    let (tmp, app, _work, _archive, sticky, _task) = fixture("普通任务");
    let shopping = db::create_task(
        &app.store.conn,
        sticky.id,
        "### 购物清单\n\nMilk and coffee",
        16.0,
        0.0,
    )
    .unwrap();
    let release = db::create_task(
        &app.store.conn,
        sticky.id,
        "### 发布检查\n\n检查 NEON 部署",
        16.0,
        0.0,
    )
    .unwrap();
    let mut harness = harness(app);

    harness.get_by_label("选择任务夹：速记夹").click();
    harness.run();
    harness.get_by_label("＋").click();
    harness.run();
    harness
        .get_all_by_role(accesskit::Role::TextInput)
        .last()
        .unwrap()
        .type_text("新增速记");
    harness
        .get_by_role(accesskit::Role::MultilineTextInput)
        .type_text("由真实控件创建");
    harness.run();
    harness.get_by_label("保存").click();
    harness.run();

    let notes = harness.state().store.tasks(sticky.id).unwrap();
    assert_eq!(notes.len(), 3);
    assert!(notes
        .iter()
        .any(|note| note.content == "### 新增速记\n\n由真实控件创建"));

    harness
        .get_by_role(accesskit::Role::TextInput)
        .type_text("neon");
    harness.run();
    assert!(harness.query_by_label("发布检查").is_some());
    assert!(harness.query_by_label("购物清单").is_none());
    assert!(harness.query_by_label("新增速记").is_none());
    assert!(harness.query_by_label("1 / 3 张便签").is_some());

    harness.get_by_label("≡ 列表").click();
    harness.run();
    assert_eq!(
        disk_prefs(&tmp).get_string("glassCanvas.stickyViewMode", "wall"),
        "list"
    );

    harness.get_by_label("删除速记：发布检查").click();
    harness.run();
    harness.get_by_label("确认删除").click();
    harness.run();
    let remaining = harness.state().store.tasks(sticky.id).unwrap();
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().any(|note| note.id == shopping.id));
    assert!(remaining.iter().all(|note| note.id != release.id));
    assert!(remaining
        .iter()
        .any(|note| note.content == "### 新增速记\n\n由真实控件创建"));
}

#[test]
fn moving_between_normal_and_sticky_folders_converts_content_and_preserves_date() {
    let (tmp, app, work, archive, sticky, task) = fixture("跨夹标题\n跨夹正文");
    db::set_stage(&app.store.conn, task.id, "review").unwrap();
    db::set_calendar_date(&app.store.conn, task.id, Some("2027-02-03")).unwrap();
    let mut harness = harness(app);

    harness.get_by_label("任务卡片：跨夹标题\n跨夹正文").click();
    harness.run();
    harness.get_by_role(accesskit::Role::ComboBox).click();
    harness.run();
    harness.get_by_label("速记夹").click();
    harness.run();

    assert!(harness.state().store.tasks(work.id).unwrap().is_empty());
    let converted = harness.state().store.tasks(sticky.id).unwrap().remove(0);
    assert_eq!(converted.content, "### 跨夹标题\n\n跨夹正文");
    assert_eq!(converted.stage, "todo");
    assert_eq!(converted.calendar_date.as_deref(), Some("2027-02-03"));

    harness.get_by_label("选择任务夹：速记夹").click();
    harness.run();
    harness.get_by_label("速记卡片：跨夹标题").click();
    harness.run();
    harness.get_by_role(accesskit::Role::ComboBox).click();
    harness.run();
    harness.get_by_label("归档").click();
    harness.run();

    assert!(harness.state().store.tasks(sticky.id).unwrap().is_empty());
    let restored = harness.state().store.tasks(archive.id).unwrap().remove(0);
    assert_eq!(restored.content, "跨夹标题\n跨夹正文");
    assert_eq!(restored.stage, "todo");
    assert_eq!(restored.calendar_date.as_deref(), Some("2027-02-03"));
    assert!(harness.state().store.tasks(work.id).unwrap().is_empty());

    let scroll = disk_prefs(&tmp)
        .get_json::<HashMap<String, serde_json::Value>>("glassCanvas.scroll")
        .unwrap();
    assert!(scroll.contains_key(&work.id.to_string()));
}

#[test]
fn alignment_and_default_folder_controls_restore_positions_and_write_preferences() {
    let (tmp, app, work, archive, _sticky, first) = fixture("第一个任务");
    let second = db::create_task(&app.store.conn, work.id, "第二个任务", 420.0, 520.0).unwrap();
    let mut harness = harness(app);
    let originals: HashMap<i64, (f64, f64)> = harness
        .state()
        .store
        .tasks(work.id)
        .unwrap()
        .into_iter()
        .map(|task| (task.id, (task.x, task.y)))
        .collect();
    assert_eq!(originals.len(), 2);

    harness.get_by_label("靠左对齐").click();
    harness.run();
    let aligned = harness.state().store.tasks(work.id).unwrap();
    assert!(aligned.iter().all(|task| task.x == 20.0));
    assert!(aligned
        .iter()
        .any(|task| task.id == second.id && (task.x, task.y) != originals[&second.id]));
    let align = disk_prefs(&tmp)
        .get_json::<HashMap<String, i64>>("glassCanvas.alignModeByFolder")
        .unwrap();
    assert_eq!(align.get(&work.id.to_string()), Some(&1));

    harness.get_by_label("靠左对齐").click();
    harness.run();
    let restored = harness.state().store.tasks(work.id).unwrap();
    for task in restored {
        assert_eq!((task.x, task.y), originals[&task.id]);
    }
    assert_eq!(originals[&first.id], (20.0, 320.0));
    let align = disk_prefs(&tmp)
        .get_json::<HashMap<String, i64>>("glassCanvas.alignModeByFolder")
        .unwrap();
    assert!(!align.contains_key(&work.id.to_string()));

    harness.get_by_label("设为默认任务夹：归档").click();
    harness.run();
    assert_eq!(
        disk_prefs(&tmp).get_string("glassCanvas.defaultFolder", ""),
        archive.id.to_string()
    );
}

#[test]
fn drag_card_between_stages_and_adjust_divider_persists_layout() {
    let (tmp, app, work, _archive, _sticky, task) = fixture("拖动任务");
    let mut harness = harness(app);

    drag_widget(
        &mut harness,
        "任务卡片：拖动任务",
        egui::Vec2::new(100.0, -150.0),
    );
    let review = harness.state().store.tasks(work.id).unwrap().remove(0);
    assert_eq!(review.id, task.id);
    assert_eq!(review.stage, "review");
    assert!(!review.is_completed);
    assert_eq!(review.x, 20.0);
    let dividers = disk_prefs(&tmp)
        .get_json::<HashMap<String, serde_json::Value>>("glassCanvas.dividers")
        .unwrap();
    let review_done_y = dividers[&work.id.to_string()]["doneY"].as_f64().unwrap();
    assert!((review.y - (review_done_y + 16.0)).abs() < 0.01);

    drag_widget(
        &mut harness,
        "任务卡片：拖动任务",
        egui::Vec2::new(60.0, -180.0),
    );
    let done = harness.state().store.tasks(work.id).unwrap().remove(0);
    assert_eq!(done.stage, "done");
    assert!(done.is_completed);
    assert_eq!((done.x, done.y), (20.0, 14.0));

    let before = disk_prefs(&tmp)
        .get_json::<HashMap<String, serde_json::Value>>("glassCanvas.dividers")
        .unwrap();
    let before_done_y = before[&work.id.to_string()]["doneY"].as_f64().unwrap();
    drag_widget(&mut harness, "已完成阶段分界线", egui::Vec2::new(0.0, 36.0));
    let after = disk_prefs(&tmp)
        .get_json::<HashMap<String, serde_json::Value>>("glassCanvas.dividers")
        .unwrap();
    let position = &after[&work.id.to_string()];
    let after_done_y = position["doneY"].as_f64().unwrap();
    let after_review_y = position["reviewY"].as_f64().unwrap();
    assert!((after_done_y - (before_done_y + 36.0)).abs() < 0.1);
    assert!(
        after_review_y + 0.001 >= after_done_y + 120.0,
        "分割线间距不足：{position:?}"
    );
    let persisted = harness.state().store.tasks(work.id).unwrap().remove(0);
    assert_eq!(persisted.stage, "done");
    assert_eq!((persisted.x, persisted.y), (20.0, 14.0));
}

#[test]
fn paste_event_splits_crlf_blank_lines_and_places_tasks_without_overlap() {
    let (_tmp, app, work, _archive, _sticky, _task) = fixture("原始任务");
    let mut harness = harness(app);
    let pointer = widget_center(&harness, "任务卡片：原始任务");
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pointer));
    harness.step();
    harness.input_mut().events.push(egui::Event::Paste(
        "\r\n第一条  \r\n\r\n   \r\n第二条\r\n第三条   \r\n".to_string(),
    ));
    harness.run();

    let tasks = harness.state().store.tasks(work.id).unwrap();
    assert_eq!(tasks.len(), 4);
    for content in ["第一条", "第二条", "第三条"] {
        let created = tasks.iter().find(|task| task.content == content).unwrap();
        assert_eq!(created.stage, "todo");
        assert!(!created.is_completed);
    }
    assert!(!tasks.iter().any(|task| task.content.trim().is_empty()));
    for (index, left) in tasks.iter().enumerate() {
        for right in tasks.iter().skip(index + 1) {
            let overlaps = left.x < right.x + 220.0
                && left.x + 220.0 > right.x
                && left.y < right.y + 88.0
                && left.y + 88.0 > right.y;
            assert!(
                !overlaps,
                "任务位置重叠：{} {:?} / {} {:?}",
                left.content,
                (left.x, left.y),
                right.content,
                (right.x, right.y)
            );
        }
    }
}

#[test]
fn scrolling_survives_folder_switch_and_restores_visible_card_position() {
    let (tmp, app, work, archive, _sticky, _task) = fixture("滚动任务");
    let mut harness = harness(app);
    let before = widget_center(&harness, "任务卡片：滚动任务");

    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(before));
    harness.step();
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::Vec2::new(0.0, -180.0),
        modifiers: egui::Modifiers::default(),
    });
    harness.run_steps(10);
    let scrolled = widget_center(&harness, "任务卡片：滚动任务");
    let expected_offset = before.y - scrolled.y;
    assert!(expected_offset > 80.0, "画布未实际滚动：{expected_offset}");

    harness.get_by_label("选择任务夹：归档").click();
    harness.run();
    harness.get_by_label("选择任务夹：工作").click();
    harness.run();
    let restored = widget_center(&harness, "任务卡片：滚动任务");
    assert!(
        (restored.y - scrolled.y).abs() < 1.0,
        "滚动恢复坐标：before={before:?}, scrolled={scrolled:?}, restored={restored:?}"
    );

    let positions = disk_prefs(&tmp)
        .get_json::<HashMap<String, serde_json::Value>>("glassCanvas.scroll")
        .unwrap();
    let saved_y = positions[&work.id.to_string()]["y"].as_f64().unwrap() as f32;
    assert!((saved_y - expected_offset).abs() < 1.0);
    assert!(positions.contains_key(&archive.id.to_string()));
}
