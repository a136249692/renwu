use egui_kittest::{kittest::Queryable, Harness};
use glass_canvas_native::{app::NativeApp, db, store::Store};

#[test]
fn image_wall_cut_pastes_into_mind_node_and_refreshes_source_view() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
    let folder = db::create_image_folder(&store.conn, "剪切来源").unwrap();
    let map = db::create_mindmap(&store.conn, "目标导图").unwrap();
    let node = db::create_mindmap_node(&store.conn, map.id, "目标节点", 20.0, 20.0).unwrap();
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        4,
        2,
        image::Rgba([10, 160, 230, 255]),
    ))
    .write_to(&mut encoded, image::ImageFormat::Png)
    .unwrap();
    let bytes = encoded.into_inner();
    let item = db::save_image(
        &store.conn,
        &store.data_dir,
        folder.id,
        "source.png",
        "来源图片",
        &bytes,
    )
    .unwrap();
    let source_path = db::images_root(&store.data_dir).join(&item.file_path);
    let app = NativeApp::with_store(store);
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1400.0, 900.0))
        .build_state(|ctx, app| app.ui(ctx), app);

    harness.get_by_label("🎨 图片").click();
    harness.run();
    harness
        .get_by_label(&format!("图片卡片 {}：来源图片", item.id))
        .click();
    harness.run();
    harness.get_by_label("剪切").click();
    harness.run();
    assert_eq!(
        harness.state().store.image_items(folder.id).unwrap().len(),
        1
    );
    assert!(source_path.exists());

    harness.get_by_label("💡 思维").click();
    harness.run();
    harness
        .get_by_label(&format!("思维节点 {}：目标节点", node.id))
        .click();
    harness.run();
    harness.get_by_label("粘贴图片").click();
    harness.run();

    assert!(harness
        .state()
        .store
        .image_items(folder.id)
        .unwrap()
        .is_empty());
    assert!(!source_path.exists());
    let images = db::list_map_node_images(&harness.state().store.conn, map.id).unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].node_id, node.id);
    let copied_path = db::images_root(&harness.state().store.data_dir).join(&images[0].file_path);
    assert_eq!(std::fs::read(copied_path).unwrap(), bytes);

    harness.get_by_label("🎨 图片").click();
    harness.run();
    assert!(harness
        .query_by_label(&format!("图片卡片 {}：来源图片", item.id))
        .is_none());
    assert!(harness.query_by_label("0 张 · 已选 0 张").is_some());
}

#[test]
fn mind_image_copy_pastes_into_image_wall_without_deleting_source() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open_at(tmp.path().to_path_buf()).unwrap();
    let folder = db::create_image_folder(&store.conn, "复制目标").unwrap();
    let map = db::create_mindmap(&store.conn, "来源导图").unwrap();
    let node = db::create_mindmap_node(&store.conn, map.id, "图片节点", 20.0, 20.0).unwrap();
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        3,
        5,
        image::Rgba([220, 90, 30, 255]),
    ))
    .write_to(&mut encoded, image::ImageFormat::Png)
    .unwrap();
    let bytes = encoded.into_inner();
    let source =
        db::save_mindmap_node_image(&store.conn, &store.data_dir, node.id, "mind.png", &bytes)
            .unwrap();
    let app = NativeApp::with_store(store);
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1400.0, 900.0))
        .build_state(|ctx, app| app.ui(ctx), app);

    harness.get_by_label("💡 思维").click();
    harness.run();
    harness
        .get_by_label(&format!("思维节点 {}：图片节点", node.id))
        .click();
    harness.run();
    harness
        .get_by_label(&format!("查看节点 {} 图片", node.id))
        .click();
    harness.run();
    harness.get_by_label("复制").click();
    harness.run();
    harness.press_key(egui::Key::Escape);
    harness.run();

    harness.get_by_label("🎨 图片").click();
    harness.run();
    harness.get_by_label("粘贴").click();
    harness.run();

    let pasted = harness.state().store.image_items(folder.id).unwrap();
    assert_eq!(pasted.len(), 1);
    let pasted_path = db::images_root(&harness.state().store.data_dir).join(&pasted[0].file_path);
    assert_eq!(std::fs::read(pasted_path).unwrap(), bytes);
    assert!(db::images_root(&harness.state().store.data_dir)
        .join(&source.file_path)
        .exists());
    assert_eq!(
        db::list_map_node_images(&harness.state().store.conn, map.id)
            .unwrap()
            .len(),
        1
    );
}
