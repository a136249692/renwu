use egui_kittest::{
    kittest::{Key, Node, Queryable},
    Harness,
};
use glass_canvas_native::{
    app::NativeApp,
    db::{self, ImageItem},
    prefs::Preferences,
    store::Store,
};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
};

const GROUPS_KEY: &str = "glassCanvas.imageGroups";
const BIG_GROUPS_KEY: &str = "glassCanvas.imageBigGroups";
const NOTES_KEY: &str = "glassCanvas.imageNotes";

struct Fixture {
    tmp: tempfile::TempDir,
    app: NativeApp,
    folder_ids: Vec<i64>,
    items: Vec<ImageItem>,
}

fn fixture(image_count: usize, folder_count: usize) -> Fixture {
    fixture_with_legacy_note(image_count, folder_count, None)
}

fn fixture_with_legacy_note(
    image_count: usize,
    folder_count: usize,
    legacy_note: Option<&str>,
) -> Fixture {
    assert!(image_count <= 4 && folder_count > 0);
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
    let folder_ids = (0..folder_count)
        .map(|index| {
            db::create_image_folder(&store.conn, &format!("验收图片夹 {}", index + 1))
                .unwrap()
                .id
        })
        .collect::<Vec<_>>();
    if let Some(note) = legacy_note {
        let mut prefs = Preferences::load(tmp.path());
        let mut notes = BTreeMap::new();
        notes.insert(folder_ids[0].to_string(), note.to_string());
        prefs.set_json(NOTES_KEY, &notes).unwrap();
    }
    let xs = [20.0, 300.0, 620.0, 80.0];
    let ys = [40.0, 140.0, 60.0, 320.0];
    let widths = [100.0, 140.0, 80.0, 120.0];
    let heights = [80.0, 120.0, 160.0, 90.0];
    for index in 0..image_count {
        let item = db::save_image(
            &store.conn,
            &store.data_dir,
            folder_ids[0],
            &format!("source-{index}.png"),
            &format!("原图 {}", index + 1),
            &png(index as u8),
        )
        .unwrap();
        db::update_image_item(
            &store.conn,
            item.id,
            xs[index],
            ys[index],
            widths[index],
            heights[index],
            &item.title,
            index as i64 + 1,
        )
        .unwrap();
    }
    let items = store.image_items(folder_ids[0]).unwrap();
    let app = NativeApp::with_store(store);
    Fixture {
        tmp,
        app,
        folder_ids,
        items,
    }
}

fn png(seed: u8) -> Vec<u8> {
    let image = image::RgbaImage::from_fn(4, 3, |x, y| {
        image::Rgba([30 + seed * 40, (x * 50) as u8, (y * 70) as u8, 255])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn harness(app: NativeApp) -> Harness<'static, NativeApp> {
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1400.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(120)
        .build_state(|ctx, app| app.ui(ctx), app);
    harness.get_by_label("🎨 图片").click();
    harness.run();
    harness
}

fn card_label(item: &ImageItem) -> String {
    format!("图片卡片 {}：{}", item.id, item.title)
}

fn folder_label(folder_index: usize, total: usize) -> String {
    format!("验收图片夹 {}  ({total})", folder_index + 1)
}

fn select_items(harness: &mut Harness<'static, NativeApp>, items: &[ImageItem]) {
    for (index, item) in items.iter().enumerate() {
        harness.input_mut().modifiers.command = index > 0;
        harness.get_by_label(&card_label(item)).click();
        harness.run();
    }
    harness.input_mut().modifiers.command = false;
}

fn node_center(node: &Node<'_>) -> egui::Pos2 {
    let bounds = node.raw_bounds().expect("widget should have bounds");
    egui::Pos2::new(
        ((bounds.x0 + bounds.x1) * 0.5) as f32,
        ((bounds.y0 + bounds.y1) * 0.5) as f32,
    )
}

fn double_click(harness: &mut Harness<'static, NativeApp>, label: &str) {
    let pos = node_center(&harness.get_by_label(label));
    for _ in 0..2 {
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(pos));
        harness.run_steps(1);
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        harness.run_steps(1);
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        });
        harness.run_steps(1);
    }
    harness.run_steps(1);
}

fn replace_singleline(harness: &mut Harness<'static, NativeApp>, text: &str) {
    let input = harness.get_by_role(accesskit::Role::TextInput);
    input.key_combination(&[Key::Command, Key::A]);
    input.type_text(text);
    input.key_press(Key::Enter);
    harness.run_steps(11);
}

fn drag_card_into_big_group(harness: &mut Harness<'static, NativeApp>, item: &ImageItem) {
    let header = harness.get_by_role_and_label(accesskit::Role::Button, "大组：大组 1 · 0 组");
    let header_bounds = header.raw_bounds().unwrap();
    let target = egui::Pos2::new(
        ((header_bounds.x0 + header_bounds.x1) * 0.5) as f32,
        header_bounds.y1 as f32 + 140.0,
    );
    let start = node_center(&harness.get_by_label(&card_label(item)));
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(start));
    harness.run_steps(1);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::default(),
    });
    harness.run_steps(1);
    for step in 1..=8 {
        let pos = start + (target - start) * (step as f32 / 8.0);
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(pos));
        harness.run_steps(1);
    }
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: target,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    });
    harness.run();
}

fn image_path(data_dir: &Path, item: &ImageItem) -> PathBuf {
    db::images_root(data_dir).join(&item.file_path)
}

fn disk_prefs(data_dir: &Path) -> Preferences {
    Preferences::load(data_dir)
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.001,
        "expected {expected}, got {actual}"
    );
}

fn assert_non_overlapping(items: &[ImageItem]) {
    for (index, a) in items.iter().enumerate() {
        for b in &items[index + 1..] {
            let separated = a.x + a.width <= b.x
                || b.x + b.width <= a.x
                || a.y + a.height + 28.0 <= b.y
                || b.y + b.height + 28.0 <= a.y;
            assert!(separated, "{} overlaps {}", a.id, b.id);
        }
    }
}

#[test]
fn selection_alignment_and_arrangement_persist_to_sqlite() {
    let fixture = fixture(3, 1);
    let mut harness = harness(fixture.app);
    let folder_id = fixture.folder_ids[0];
    select_items(&mut harness, &fixture.items);
    assert!(harness.query_by_label("3 张 · 已选 3 张").is_some());

    let expected_left = fixture
        .items
        .iter()
        .map(|item| item.x)
        .fold(f64::INFINITY, f64::min);
    harness.get_by_label("左").click();
    harness.run();
    let aligned = harness.state().store.image_items(folder_id).unwrap();
    assert_eq!(aligned.len(), 3);
    for item in &aligned {
        assert_close(item.x, expected_left);
        let old = fixture.items.iter().find(|old| old.id == item.id).unwrap();
        assert_close(item.y, old.y);
    }

    harness.get_by_label("横向整理").click();
    harness.run();
    let grid = harness.state().store.image_items(folder_id).unwrap();
    assert_non_overlapping(&grid);
    assert!(
        grid.iter()
            .map(|item| item.x as i64)
            .collect::<std::collections::HashSet<_>>()
            .len()
            >= 2
    );

    harness.get_by_label("纵向整理").click();
    harness.run();
    let vertical = harness.state().store.image_items(folder_id).unwrap();
    assert_non_overlapping(&vertical);
    let left = vertical[0].x;
    assert!(vertical.iter().all(|item| (item.x - left).abs() < 0.001));
    let mut by_y = vertical.iter().collect::<Vec<_>>();
    by_y.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    assert!(by_y.windows(2).all(|pair| pair[0].y < pair[1].y));
}

#[test]
fn grouping_selects_members_together_and_ungrouping_persists() {
    let fixture = fixture(2, 1);
    let mut harness = harness(fixture.app);
    let folder_id = fixture.folder_ids[0];
    select_items(&mut harness, &fixture.items);
    harness.get_by_label("分组").click();
    harness.run();

    let groups = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, Vec<i64>>>(GROUPS_KEY)
        .unwrap();
    assert_eq!(groups.len(), 1);
    let mut members = groups.values().next().unwrap().clone();
    members.sort_unstable();
    let mut expected = fixture.items.iter().map(|item| item.id).collect::<Vec<_>>();
    expected.sort_unstable();
    assert_eq!(members, expected);

    let before = harness.state().store.image_items(folder_id).unwrap();
    harness.get_by_label(&card_label(&fixture.items[0])).click();
    harness.run();
    assert!(harness.query_by_label("2 张 · 已选 2 张").is_some());
    let after = harness.state().store.image_items(folder_id).unwrap();
    for item in after {
        let old_z = before.iter().find(|old| old.id == item.id).unwrap().z;
        assert!(item.z > old_z);
    }

    harness.get_by_label("解散").click();
    harness.run();
    let groups = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, Vec<i64>>>(GROUPS_KEY)
        .unwrap();
    assert!(groups.is_empty());
    harness.get_by_label(&card_label(&fixture.items[1])).click();
    harness.run();
    assert!(harness.query_by_label("2 张 · 已选 1 张").is_some());
}

#[test]
fn big_group_drag_layout_rename_slideshow_and_delete_use_real_ui() {
    let fixture = fixture(2, 1);
    let mut harness = harness(fixture.app);
    let folder_id = fixture.folder_ids[0];
    select_items(&mut harness, &fixture.items);
    harness.get_by_label("分组").click();
    harness.run();
    let groups = harness
        .state()
        .prefs
        .get_json::<BTreeMap<String, Vec<i64>>>(GROUPS_KEY)
        .unwrap();
    let group_id = groups.keys().next().unwrap().clone();

    harness.get_by_label("新建大组").click();
    harness.run();
    drag_card_into_big_group(&mut harness, &fixture.items[0]);
    harness.run();

    let all_big = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, Vec<serde_json::Value>>>(BIG_GROUPS_KEY)
        .unwrap();
    let big = &all_big[&folder_id.to_string()][0];
    assert_eq!(big["groupIds"][0].as_str().unwrap(), group_id);
    let arranged = harness.state().store.image_items(folder_id).unwrap();
    assert!(arranged.iter().all(|item| {
        let old = fixture.items.iter().find(|old| old.id == item.id).unwrap();
        (item.x - old.x).abs() > 0.001 || (item.width - old.width).abs() > 0.001
    }));

    harness.get_all_by_label("改名").last().unwrap().click();
    harness.run();
    replace_singleline(&mut harness, "项目集");
    harness.get_by_label("3 列").click();
    harness.run();
    let all_big = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, Vec<serde_json::Value>>>(BIG_GROUPS_KEY)
        .unwrap();
    let big = &all_big[&folder_id.to_string()][0];
    assert_eq!(big["name"].as_str(), Some("项目集"));
    assert_eq!(big["cols"].as_u64(), Some(4));

    let big_label = harness
        .get_by_role_and_label(accesskit::Role::Button, "大组：项目集 · 1 组")
        .label()
        .unwrap()
        .to_string();
    double_click(&mut harness, &big_label);
    assert!(harness.query_by_label("组 1 / 1 · 图片 1 / 2").is_some());
    harness.get_by_label("下一张").click();
    harness.run();
    assert!(harness.query_by_label("组 1 / 1 · 图片 2 / 2").is_some());
    harness.get_by_label("关闭").click();
    harness.run();
    assert!(harness.query_by_label_contains("组 1 / 1 · 图片").is_none());

    harness.get_by_label("删").click();
    harness.run();
    harness.get_by_label("确认删除").click();
    harness.run();
    let all_big = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, Vec<serde_json::Value>>>(BIG_GROUPS_KEY)
        .unwrap();
    assert!(all_big[&folder_id.to_string()].is_empty());
    assert_eq!(
        harness.state().store.image_items(folder_id).unwrap().len(),
        2
    );
}

#[test]
fn image_folder_notes_autosave_and_remain_per_folder() {
    let fixture = fixture(0, 2);
    let mut harness = harness(fixture.app);
    harness.get_by_label("图片夹笔记").click();
    harness.run();
    harness
        .get_by_role(accesskit::Role::MultilineTextInput)
        .type_text("第一夹的验收笔记\n第二行");
    harness.run();
    let notes = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, String>>(NOTES_KEY)
        .unwrap();
    assert_eq!(
        notes
            .get(&fixture.folder_ids[0].to_string())
            .map(String::as_str),
        Some("第一夹的验收笔记\n第二行")
    );
    harness.get_by_label("收起笔记").click();
    harness.run();

    harness.get_by_label(&folder_label(1, 0)).click();
    harness.run();
    harness.get_by_label("图片夹笔记").click();
    harness.run();
    let input = harness.get_by_role(accesskit::Role::MultilineTextInput);
    assert_eq!(input.value().as_deref(), Some(""));
    input.type_text("第二夹独立笔记");
    harness.run();
    harness.get_by_label("收起笔记").click();
    harness.run();

    harness.get_by_label(&folder_label(0, 0)).click();
    harness.run();
    harness.get_by_label("图片夹笔记").click();
    harness.run();
    assert_eq!(
        harness
            .get_by_role(accesskit::Role::MultilineTextInput)
            .value()
            .as_deref(),
        Some("第一夹的验收笔记\n第二行")
    );
    let notes = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, String>>(NOTES_KEY)
        .unwrap();
    assert_eq!(
        notes
            .get(&fixture.folder_ids[1].to_string())
            .map(String::as_str),
        Some("第二夹独立笔记")
    );
}

#[test]
fn rich_note_toolbar_expand_restore_and_legacy_html_roundtrip() {
    let fixture = fixture_with_legacy_note(0, 1, Some("<em>旧斜</em>"));
    let folder_id = fixture.folder_ids[0];
    let mut harness = harness(fixture.app);
    harness.get_by_label("图片夹笔记").click();
    harness.run();
    let input = harness.get_by_role(accesskit::Role::MultilineTextInput);
    assert_eq!(input.value().as_deref(), Some("<i>旧斜</i>"));

    harness.get_by_label("收起笔记").click();
    harness.run();
    let saved = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, String>>(NOTES_KEY)
        .unwrap();
    assert_eq!(
        saved.get(&folder_id.to_string()).map(String::as_str),
        Some("<i>旧斜</i>")
    );

    harness.get_by_label("图片夹笔记").click();
    harness.run();
    let input = harness.get_by_role(accesskit::Role::MultilineTextInput);
    input.key_combination(&[Key::Command, Key::A]);
    harness.run_steps(6);
    harness.get_by_label("加粗").click();
    harness.run();
    let input = harness.get_by_role(accesskit::Role::MultilineTextInput);
    assert_eq!(input.value().as_deref(), Some("<b><i>旧斜</i></b>"));
    let saved = disk_prefs(fixture.tmp.path())
        .get_json::<BTreeMap<String, String>>(NOTES_KEY)
        .unwrap();
    assert_eq!(
        saved.get(&folder_id.to_string()).map(String::as_str),
        Some("<b><i>旧斜</i></b>")
    );

    let normal = input.raw_bounds().unwrap();
    harness.get_by_label("放大编辑笔记").click();
    harness.run();
    let expanded = harness
        .get_by_role(accesskit::Role::MultilineTextInput)
        .raw_bounds()
        .unwrap();
    assert!(expanded.x1 - expanded.x0 > normal.x1 - normal.x0 + 100.0);
    assert!(harness.query_by_label("还原笔记面板大小").is_some());
    harness.get_by_label("还原笔记面板大小").click();
    harness.run();
    let restored = harness
        .get_by_role(accesskit::Role::MultilineTextInput)
        .raw_bounds()
        .unwrap();
    assert!((restored.x1 - restored.x0 - (normal.x1 - normal.x0)).abs() < 2.0);

    harness.get_by_label("收起笔记").click();
    harness.run();
    harness.get_by_label("图片夹笔记").click();
    harness.run();
    assert_eq!(
        harness
            .get_by_role(accesskit::Role::MultilineTextInput)
            .value()
            .as_deref(),
        Some("<b><i>旧斜</i></b>")
    );
}

#[test]
fn title_editing_and_card_delete_update_database_and_disk() {
    let fixture = fixture(1, 1);
    let old = fixture.items[0].clone();
    let old_path = image_path(fixture.tmp.path(), &old);
    let mut harness = harness(fixture.app);
    double_click(&mut harness, &card_label(&old));
    replace_singleline(&mut harness, "  新标题  ");

    let renamed = harness
        .state()
        .store
        .image_items(fixture.folder_ids[0])
        .unwrap()
        .remove(0);
    assert_eq!(renamed.title, "新标题");
    assert!(harness.query_by_label(&card_label(&renamed)).is_some());

    harness.get_by_label("×").click();
    harness.run();
    harness.get_by_label("确认删除").click();
    harness.run();
    assert!(harness
        .state()
        .store
        .image_items(fixture.folder_ids[0])
        .unwrap()
        .is_empty());
    assert!(!old_path.exists());
}

#[test]
fn internal_copy_paste_preserves_titles_and_bytes_without_system_paste() {
    let fixture = fixture(2, 2);
    let source_id = fixture.folder_ids[0];
    let destination_id = fixture.folder_ids[1];
    let original_bytes = fixture
        .items
        .iter()
        .map(|item| {
            (
                item.title.clone(),
                fs::read(image_path(fixture.tmp.path(), item)).unwrap(),
            )
        })
        .collect::<HashMap<_, _>>();
    let mut harness = harness(fixture.app);
    select_items(&mut harness, &fixture.items);
    harness.get_by_label("复制").click();
    harness.run();
    assert!(!harness.state().ui.shared_clip.cut);
    assert_eq!(harness.state().ui.shared_clip.items.len(), 2);
    assert!(harness
        .state()
        .ui
        .shared_clip
        .items
        .iter()
        .all(|item| original_bytes.contains_key(&item.title)));

    harness.get_by_label(&folder_label(1, 0)).click();
    harness.run();
    harness.get_by_label("粘贴").click();
    harness.run();

    assert_eq!(
        harness.state().store.image_items(source_id).unwrap().len(),
        2
    );
    let pasted = harness.state().store.image_items(destination_id).unwrap();
    assert_eq!(pasted.len(), 2);
    assert!(harness.query_by_label("2 张 · 已选 2 张").is_some());
    for item in pasted {
        assert!(!fixture.items.iter().any(|source| source.id == item.id));
        let bytes = fs::read(image_path(fixture.tmp.path(), &item)).unwrap();
        assert_eq!(&bytes, original_bytes.get(&item.title).unwrap());
    }
}

#[test]
fn combine_and_uncombine_restore_original_files_layout_and_titles() {
    let fixture = fixture(2, 1);
    let folder_id = fixture.folder_ids[0];
    let original_bytes = fixture
        .items
        .iter()
        .map(|item| {
            (
                item.title.clone(),
                fs::read(image_path(fixture.tmp.path(), item)).unwrap(),
            )
        })
        .collect::<HashMap<_, _>>();
    let original_paths = fixture
        .items
        .iter()
        .map(|item| image_path(fixture.tmp.path(), item))
        .collect::<Vec<_>>();
    let mut harness = harness(fixture.app);
    select_items(&mut harness, &fixture.items);
    let before_combine = harness.state().store.image_items(folder_id).unwrap();
    harness.get_by_label("组合 PNG").click();
    harness.run();
    harness.get_by_label("确认").click();
    harness.run();

    let combined = harness.state().store.image_items(folder_id).unwrap();
    assert_eq!(combined.len(), 1);
    let combo = combined[0].clone();
    assert_eq!(combo.title, "组合图片");
    let combo_path = image_path(fixture.tmp.path(), &combo);
    let combo_bytes = fs::read(&combo_path).unwrap();
    let decoded = image::load_from_memory(&combo_bytes).unwrap();
    assert_eq!(decoded.width() as f64, combo.width);
    assert_eq!(decoded.height() as f64, combo.height);
    assert!(original_paths.iter().all(|path| !path.exists()));
    let snapshot_root = fixture.tmp.path().join("images").join(".combine_snapshots");
    let snapshot_index = snapshot_root.join(format!("{}.json", combo.id));
    let snapshot_files = snapshot_root.join(combo.id.to_string());
    assert!(snapshot_index.exists());
    assert_eq!(fs::read_dir(&snapshot_files).unwrap().count(), 2);
    assert!(harness.query_by_label("1 张 · 已选 1 张").is_some());

    harness.get_by_label("拆分").click();
    harness.run();
    harness.get_by_label("确认").click();
    harness.run();
    let restored = harness.state().store.image_items(folder_id).unwrap();
    assert_eq!(restored.len(), 2);
    for item in restored {
        let old = before_combine
            .iter()
            .find(|old| old.title == item.title)
            .unwrap();
        assert_close(item.x, old.x);
        assert_close(item.y, old.y);
        assert_close(item.width, old.width);
        assert_close(item.height, old.height);
        assert_eq!(item.z, old.z);
        assert_eq!(
            fs::read(image_path(fixture.tmp.path(), &item)).unwrap(),
            original_bytes[&item.title]
        );
    }
    assert!(!combo_path.exists());
    assert!(!snapshot_index.exists());
    assert!(!snapshot_files.exists());
}
