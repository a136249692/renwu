use egui_kittest::{kittest::Queryable, Harness};
use glass_canvas_native::app::NativeApp;
use glass_canvas_native::db;
use glass_canvas_native::prefs::Preferences;
use glass_canvas_native::store::Store;
use glass_canvas_native::widgets::SharedImage;
use std::collections::{BTreeMap, BTreeSet};

const GROUPS_KEY: &str = "glassCanvas.mindGroups";

type Groups = BTreeMap<String, BTreeMap<String, Vec<i64>>>;

fn store_with_nodes(
    nodes: &[(&str, f64, f64)],
) -> (tempfile::TempDir, Store, db::Mindmap, Vec<db::MindmapNode>) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
    let map = db::create_mindmap(&store.conn, "原生 UI 验收").unwrap();
    let nodes = nodes
        .iter()
        .map(|(content, x, y)| {
            db::create_mindmap_node(&store.conn, map.id, content, *x, *y).unwrap()
        })
        .collect();
    (tmp, store, map, nodes)
}

fn mind_ui(store: Store) -> Harness<'static, NativeApp> {
    let app = NativeApp::with_store(store);
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1400.0, 900.0))
        .with_step_dt(0.01)
        .with_max_steps(16)
        .build_state(|ctx, app: &mut NativeApp| app.ui(ctx), app);
    harness.get_by_label("🧠 思维").click();
    harness.run();
    harness
}

fn node_label(node: &db::MindmapNode) -> String {
    format!("思维节点 {}：{}", node.id, node.content)
}

fn widget_center(widget: egui_kittest::kittest::Node<'_>) -> egui::Pos2 {
    let bounds = widget.raw_bounds().expect("交互控件必须有屏幕坐标");
    egui::Pos2::new(
        ((bounds.x0 + bounds.x1) * 0.5) as f32,
        ((bounds.y0 + bounds.y1) * 0.5) as f32,
    )
}

fn label_center(harness: &Harness<'_, NativeApp>, label: &str) -> egui::Pos2 {
    widget_center(harness.get_by_label(label))
}

fn pointer_button(
    harness: &mut Harness<'_, NativeApp>,
    pos: egui::Pos2,
    pressed: bool,
    modifiers: egui::Modifiers,
) {
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    });
    harness.step();
}

fn click_at(harness: &mut Harness<'_, NativeApp>, pos: egui::Pos2, modifiers: egui::Modifiers) {
    harness.run_steps(35);
    harness.input_mut().modifiers = modifiers;
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pos));
    pointer_button(harness, pos, true, modifiers);
    pointer_button(harness, pos, false, modifiers);
    harness.input_mut().modifiers = egui::Modifiers::default();
    harness.run();
}

fn double_click_at(harness: &mut Harness<'_, NativeApp>, pos: egui::Pos2) {
    harness.run_steps(35);
    let modifiers = egui::Modifiers::default();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pos));
    harness.step();
    for pressed in [true, false, true, false] {
        pointer_button(harness, pos, pressed, modifiers);
    }
    harness.run();
}

fn drag_between(harness: &mut Harness<'_, NativeApp>, start: egui::Pos2, end: egui::Pos2) {
    let modifiers = egui::Modifiers::default();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(start));
    harness.step();
    pointer_button(harness, start, true, modifiers);
    let moved = start + egui::Vec2::new(12.0, 0.0);
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(moved));
    harness.step();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(end));
    harness.step();
    pointer_button(harness, end, false, modifiers);
    harness.run();
}

fn click_label(harness: &mut Harness<'_, NativeApp>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

fn click_node(
    harness: &mut Harness<'_, NativeApp>,
    node: &db::MindmapNode,
    modifiers: egui::Modifiers,
) {
    let center = label_center(harness, &node_label(node));
    click_at(harness, center, modifiers);
}

fn double_click_node(harness: &mut Harness<'_, NativeApp>, node: &db::MindmapNode) {
    let center = label_center(harness, &node_label(node));
    double_click_at(harness, center);
}

fn command_click_node(harness: &mut Harness<'_, NativeApp>, node: &db::MindmapNode) {
    harness.run_steps(35);
    let label = node_label(node);
    let widget = harness.get_by_label(&label);
    widget.key_down(egui_kittest::kittest::Key::Command);
    widget.simulate_click();
    widget.key_up(egui_kittest::kittest::Key::Command);
    harness.run();
}

fn png(color: [u8; 4]) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(5, 3, image::Rgba(color));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

#[test]
fn canvas_creates_edits_and_deletes_a_real_node() {
    let (_tmp, store, map, _nodes) = store_with_nodes(&[]);
    let mut harness = mind_ui(store);

    let canvas = label_center(&harness, "思维导图画布");
    double_click_at(&mut harness, canvas);
    harness
        .get_by_role(accesskit::Role::MultilineTextInput)
        .type_text("原生新建\n第二行");
    harness.run();
    harness.get_by_label("适应画布").simulate_click();
    harness.run();

    let mut created = harness.state().store.nodes(map.id).unwrap();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].content, "原生新建\n第二行");
    let node = created.remove(0);

    drop(harness);
    let store = Store::open_at(_tmp.path().to_path_buf()).unwrap();
    let mut harness = mind_ui(store);
    double_click_node(&mut harness, &node);
    harness
        .get_by_role(accesskit::Role::MultilineTextInput)
        .type_text("\n已编辑");
    harness.run();
    harness.get_by_label("适应画布").simulate_click();
    harness.run();
    let edited = harness.state().store.nodes(map.id).unwrap().remove(0);
    assert_eq!(edited.content, "原生新建\n第二行\n已编辑");

    click_label(&mut harness, &format!("删除节点 {}", node.id));
    assert!(harness.state().store.nodes(map.id).unwrap().is_empty());
}

#[test]
fn port_drag_creates_an_edge_and_curve_click_deletes_it() {
    let (_tmp, store, map, nodes) =
        store_with_nodes(&[("起点", 30.0, 40.0), ("终点", 430.0, 40.0)]);
    let mut harness = mind_ui(store);
    let a = &nodes[0];
    let b = &nodes[1];

    let start = label_center(&harness, &format!("节点 {} 右侧连线端口", a.id));
    let end = label_center(&harness, &node_label(b));
    drag_between(&mut harness, start, end);

    let edges = harness.state().store.edges(map.id).unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!((edges[0].from_id, edges[0].to_id), (a.id, b.id));

    let a_right = label_center(&harness, &format!("节点 {} 右侧连线端口", a.id));
    let b_left = label_center(&harness, &format!("节点 {} 左侧连线端口", b.id));
    let curve_midpoint =
        egui::Pos2::new((a_right.x + b_left.x) * 0.5, (a_right.y + b_left.y) * 0.5);
    click_at(&mut harness, curve_midpoint, egui::Modifiers::default());
    click_label(&mut harness, "删除所选");
    assert!(harness.state().store.edges(map.id).unwrap().is_empty());
    assert_eq!(harness.state().store.nodes(map.id).unwrap().len(), 2);
}

#[test]
fn multi_select_group_tidy_and_ungroup_persist_real_state() {
    let (_tmp, store, map, nodes) = store_with_nodes(&[
        ("甲", 60.0, 80.0),
        ("乙", 500.0, 20.0),
        ("组外节点", 800.0, 300.0),
    ]);
    let mut harness = mind_ui(store);
    let a = &nodes[0];
    let b = &nodes[1];
    let outsider = &nodes[2];

    click_node(&mut harness, a, egui::Modifiers::default());
    assert_eq!(
        harness.get_by_label(&node_label(a)).toggled(),
        Some(accesskit::Toggled::True)
    );
    assert_eq!(
        harness.get_by_label(&node_label(b)).toggled(),
        Some(accesskit::Toggled::False)
    );
    command_click_node(&mut harness, b);
    assert_eq!(
        harness.get_by_label(&node_label(a)).toggled(),
        Some(accesskit::Toggled::True)
    );
    assert_eq!(
        harness.get_by_label(&node_label(b)).toggled(),
        Some(accesskit::Toggled::True)
    );
    click_label(&mut harness, "分组");

    let prefs = Preferences::load(_tmp.path());
    let groups = prefs.get_json::<Groups>(GROUPS_KEY).unwrap();
    let members = groups
        .get(&map.id.to_string())
        .unwrap()
        .values()
        .next()
        .unwrap()
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(members, [a.id, b.id].into_iter().collect());
    assert!(_tmp.path().join("config/storage.json").is_file());

    click_node(&mut harness, a, egui::Modifiers::default());
    click_label(&mut harness, "网格整理");
    let tidied = harness.state().store.nodes(map.id).unwrap();
    let tidied_a = tidied.iter().find(|node| node.id == a.id).unwrap();
    let tidied_b = tidied.iter().find(|node| node.id == b.id).unwrap();
    let untouched = tidied.iter().find(|node| node.id == outsider.id).unwrap();
    assert_eq!((tidied_b.x, tidied_b.y), (60.0, 20.0));
    assert_eq!((tidied_a.x, tidied_a.y), (294.0, 20.0));
    assert_eq!((untouched.x, untouched.y), (800.0, 300.0));

    click_label(&mut harness, "解散");
    let prefs = Preferences::load(_tmp.path());
    let groups = prefs.get_json::<Groups>(GROUPS_KEY).unwrap_or_default();
    assert!(!groups.contains_key(&map.id.to_string()));
}

#[test]
fn zoom_and_fit_buttons_save_the_view_to_sqlite() {
    let (_tmp, store, map, _nodes) =
        store_with_nodes(&[("左上", -100.0, -50.0), ("右下", 1900.0, 1100.0)]);
    let mut harness = mind_ui(store);

    click_label(&mut harness, "＋");
    let zoomed = harness
        .state()
        .store
        .maps()
        .unwrap()
        .into_iter()
        .find(|item| item.id == map.id)
        .unwrap();
    assert!((zoomed.zoom - 1.15).abs() < 0.0001);

    click_label(&mut harness, "适应画布");
    let fitted = harness
        .state()
        .store
        .maps()
        .unwrap()
        .into_iter()
        .find(|item| item.id == map.id)
        .unwrap();
    assert!(fitted.zoom < zoomed.zoom);
    assert!((0.2..=1.2).contains(&fitted.zoom));
    assert_ne!((fitted.pan_x, fitted.pan_y), (zoomed.pan_x, zoomed.pan_y));

    let connection = rusqlite::Connection::open(_tmp.path().join("tasks.db")).unwrap();
    let persisted = connection
        .query_row(
            "SELECT pan_x, pan_y, zoom FROM mindmaps WHERE id=?1",
            [map.id],
            |row| {
                Ok((
                    row.get::<_, f64>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, f64>(2)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(persisted, (fitted.pan_x, fitted.pan_y, fitted.zoom));
}

#[test]
fn shared_clip_images_reach_disk_and_lightbox_deletes_the_current_image() {
    let (_tmp, store, map, nodes) = store_with_nodes(&[("图片节点", 40.0, 40.0)]);
    let mut harness = mind_ui(store);
    let node = &nodes[0];
    click_label(&mut harness, &node_label(node));

    let red = png([240, 30, 40, 255]);
    let blue = png([20, 80, 240, 255]);
    harness.state_mut().ui.shared_clip.items = vec![
        SharedImage {
            file_name: "red.png".into(),
            title: String::new(),
            bytes: red.clone(),
            source: None,
        },
        SharedImage {
            file_name: "blue.png".into(),
            title: String::new(),
            bytes: blue.clone(),
            source: None,
        },
    ];
    click_label(&mut harness, "粘贴图片");

    let images = db::list_map_node_images(&harness.state().store.conn, map.id).unwrap();
    assert_eq!(images.len(), 2);
    for (image, expected) in images.iter().zip([&red, &blue]) {
        let path = db::images_root(&harness.state().store.data_dir).join(&image.file_path);
        assert_eq!(std::fs::read(path).unwrap(), *expected);
    }

    click_label(&mut harness, &format!("查看节点 {} 图片", node.id));
    let first = format!("1 / 2 · {}", images[0].file_name);
    assert!(harness.query_by_label(&first).is_some());
    click_label(&mut harness, "下一张 ›");
    let second = format!("2 / 2 · {}", images[1].file_name);
    assert!(harness.query_by_label(&second).is_some());

    let deleted_path = db::images_root(&harness.state().store.data_dir).join(&images[1].file_path);
    click_label(&mut harness, "删除");
    assert!(!deleted_path.exists());
    let remaining = db::list_map_node_images(&harness.state().store.conn, map.id).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, images[0].id);
    assert!(db::images_root(&harness.state().store.data_dir)
        .join(&remaining[0].file_path)
        .is_file());

    harness.press_key(egui::Key::Escape);
    harness.run();
    assert!(harness.query_by_label("思维节点图片").is_none());
}

#[test]
fn block_copy_paste_duplicates_layout_and_image_files_without_system_clipboard() {
    let (_tmp, store, map, nodes) =
        store_with_nodes(&[("块甲", 40.0, 40.0), ("块乙", 400.0, 120.0)]);
    let source_png = png([80, 190, 100, 255]);
    let source_name = glass_canvas_native::store::unique_image_name("source.png");
    let source_image = db::save_mindmap_node_image(
        &store.conn,
        &store.data_dir,
        nodes[0].id,
        &source_name,
        &source_png,
    )
    .unwrap();
    let mut harness = mind_ui(store);
    let a = &nodes[0];
    let b = &nodes[1];

    click_node(&mut harness, a, egui::Modifiers::default());
    command_click_node(&mut harness, b);
    click_label(&mut harness, "复制块");
    assert_eq!(harness.state().store.nodes(map.id).unwrap().len(), 2);
    click_label(&mut harness, "粘贴块");

    let all_nodes = harness.state().store.nodes(map.id).unwrap();
    assert_eq!(all_nodes.len(), 4);
    assert_eq!(
        all_nodes
            .iter()
            .filter(|node| node.content == "块甲")
            .count(),
        2
    );
    assert_eq!(
        all_nodes
            .iter()
            .filter(|node| node.content == "块乙")
            .count(),
        2
    );
    let copied_a = all_nodes
        .iter()
        .find(|node| node.content == "块甲" && node.id != a.id)
        .unwrap();
    let copied_b = all_nodes
        .iter()
        .find(|node| node.content == "块乙" && node.id != b.id)
        .unwrap();
    assert!(((copied_b.x - copied_a.x) - 360.0).abs() < 0.001);
    assert!(((copied_b.y - copied_a.y) - 80.0).abs() < 0.001);

    let copied_images = db::list_map_node_images(&harness.state().store.conn, map.id).unwrap();
    assert_eq!(copied_images.len(), 2);
    let copied_image = copied_images
        .iter()
        .find(|image| image.node_id == copied_a.id)
        .unwrap();
    assert_ne!(copied_image.file_path, source_image.file_path);
    for image in [&source_image, copied_image] {
        let path = db::images_root(&harness.state().store.data_dir).join(&image.file_path);
        assert_eq!(std::fs::read(path).unwrap(), source_png);
    }
}
