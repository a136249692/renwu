use glass_canvas_native::widgets;

#[test]
#[ignore = "requires a real desktop clipboard; run explicitly under a display server"]
fn operating_system_clipboard_roundtrips_text_and_png() {
    let text = format!("glass-canvas-native clipboard {}", std::process::id());
    widgets::set_clipboard_text(&text).unwrap();
    assert_eq!(widgets::clipboard_text().as_deref(), Some(text.as_str()));

    let rgba = vec![255, 0, 0, 255, 0, 255, 0, 255];
    let png = widgets::rgba_to_png(2, 1, &rgba).unwrap();
    widgets::set_clipboard_image(&png).unwrap();
    let copied = widgets::clipboard_image().expect("clipboard must contain an image");
    let decoded = widgets::decode_color_image(&copied).unwrap();
    assert_eq!(decoded.size, [2, 1]);
    assert_eq!(
        decoded.pixels,
        vec![egui::Color32::RED, egui::Color32::GREEN]
    );
}
