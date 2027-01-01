mod app;
mod ascii;
mod camera;
mod export;
mod record;
mod render;

use eframe::egui;

fn main() -> eframe::Result {
    let start_with_test_pattern = std::env::args().any(|arg| arg == "--test-pattern");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ASCII Cam")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "ascii_cam",
        options,
        Box::new(move |cc| Ok(Box::new(app::AsciiCamApp::new(cc, start_with_test_pattern)))),
    )
}
