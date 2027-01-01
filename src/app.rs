use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::ascii::{AsciiConfig, AsciiFrame, ColorMode, RgbFrame, frame_to_ascii};
use crate::camera::{
    CaptureHandle, CaptureShared, CaptureSource, CaptureStatus, lock, start_capture,
};
use crate::export;
use crate::record::{GifRecorder, RECORD_DELAY_CS};
use crate::render::{RenderedImage, render_ascii};

const RAMP_PRESETS: &[(&str, &str)] = &[
    ("Standard", " .:-=+*#%@"),
    ("Blocks", " ░▒▓█"),
    ("Dense", " .,:;i1tfLCG08@"),
    ("Minimal", " .:+#"),
];

const RECORD_INTERVAL: Duration = Duration::from_millis(100);

pub struct AsciiCamApp {
    ctx: egui::Context,
    cfg: AsciiConfig,
    applied_cfg: AsciiConfig,
    source: CaptureSource,
    camera_index: u32,
    capture: Option<CaptureHandle>,
    shared: Option<Arc<CaptureShared>>,
    last_raw: Option<RgbFrame>,
    ascii: Option<AsciiFrame>,
    rendered: Option<RenderedImage>,
    texture: Option<egui::TextureHandle>,
    dirty: bool,
    recorder: Option<GifRecorder>,
    record_dims: Option<(u32, u32)>,
    last_record_at: Option<Instant>,
    last_message: String,
}

impl AsciiCamApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_with_test_pattern: bool) -> Self {
        let cfg = AsciiConfig::default();
        let source = if start_with_test_pattern {
            CaptureSource::TestPattern
        } else {
            CaptureSource::Webcam(0)
        };
        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            applied_cfg: cfg.clone(),
            cfg,
            source,
            camera_index: 0,
            capture: None,
            shared: None,
            last_raw: None,
            ascii: None,
            rendered: None,
            texture: None,
            dirty: false,
            recorder: None,
            record_dims: None,
            last_record_at: None,
            last_message: String::new(),
        };
        app.restart_capture();
        app
    }

    fn restart_capture(&mut self) {
        if let Some(mut old) = self.capture.take() {
            old.stop();
        }
        self.shared = None;
        self.last_message = format!("Connecting: {}", self.source.label());
        let handle = start_capture(self.source, self.ctx.clone());
        self.shared = Some(handle.shared());
        self.capture = Some(handle);
    }

    fn ingest(&mut self) {
        let Some(shared) = &self.shared else {
            return;
        };
        let frame = lock(&shared.latest).take();
        if let Some(frame) = frame {
            self.last_raw = Some(frame);
            self.dirty = true;
        }
    }

    fn rebuild_if_needed(&mut self) {
        let config_changed = self.cfg != self.applied_cfg;
        if !self.dirty && !config_changed {
            return;
        }
        self.applied_cfg = self.cfg.clone();
        self.dirty = false;

        let Some(raw) = &self.last_raw else {
            return;
        };

        let ascii = frame_to_ascii(raw, &self.cfg);
        let rendered = render_ascii(&ascii);

        let image = egui::ColorImage::from_rgba_unmultiplied(
            [rendered.width as usize, rendered.height as usize],
            &rendered.rgba,
        );
        if let Some(texture) = self.texture.as_mut() {
            texture.set(image, egui::TextureOptions::NEAREST);
        } else {
            let handle = self
                .ctx
                .load_texture("ascii_frame", image, egui::TextureOptions::NEAREST);
            self.texture = Some(handle);
        }

        self.ascii = Some(ascii);
        self.rendered = Some(rendered);
    }

    fn record_if_due(&mut self) {
        if self.recorder.is_none() {
            return;
        }
        let due = self
            .last_record_at
            .is_none_or(|last| last.elapsed() >= RECORD_INTERVAL);
        if !due {
            return;
        }

        let Some(dims) = self
            .rendered
            .as_ref()
            .map(|image| (image.width, image.height))
        else {
            return;
        };

        if let Some(recorded_dims) = self.record_dims
            && recorded_dims != dims
        {
            self.stop_recording(Some("stopped: grid size changed".to_string()));
            return;
        }

        let result = match (self.recorder.as_mut(), self.rendered.as_ref()) {
            (Some(recorder), Some(rendered)) => recorder.push(rendered),
            _ => return,
        };

        match result {
            Ok(()) => {
                self.record_dims.get_or_insert(dims);
                self.last_record_at = Some(Instant::now());
            }
            Err(error) => self.stop_recording(Some(format!("stopped: {error}"))),
        }
    }

    fn stop_recording(&mut self, note: Option<String>) {
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        self.record_dims = None;
        self.last_record_at = None;

        let suffix = note.map(|text| format!(" ({text})")).unwrap_or_default();

        match recorder.finish() {
            Ok((path, frames)) if frames > 0 => {
                self.last_message = format!("Saved {} ({frames} frames){suffix}", path.display());
            }
            Ok(_) => {
                self.last_message =
                    format!("Recording stopped before any frames were saved{suffix}");
            }
            Err(error) => self.last_message = format!("Recording failed: {error}{suffix}"),
        }
    }

    fn toggle_recording(&mut self) {
        if self.recorder.is_some() {
            self.stop_recording(None);
            return;
        }
        match GifRecorder::new(RECORD_DELAY_CS) {
            Ok(recorder) => {
                self.last_message = format!("Recording to {} ...", recorder.path().display());
                self.recorder = Some(recorder);
                self.record_dims = None;
                self.last_record_at = None;
            }
            Err(error) => self.last_message = format!("Could not start recording: {error}"),
        }
    }

    fn save_snapshot(&mut self) {
        let (Some(ascii), Some(rendered)) = (&self.ascii, &self.rendered) else {
            self.last_message = "Nothing to save yet - waiting for the first frame".to_string();
            return;
        };
        match export::save_snapshot(ascii, rendered) {
            Ok((png, txt)) => {
                self.last_message = format!("Saved {} and {}", png.display(), txt.display());
            }
            Err(error) => self.last_message = format!("Snapshot failed: {error}"),
        }
    }

    fn shutdown(&mut self) {
        self.stop_recording(None);
        if let Some(mut capture) = self.capture.take() {
            capture.detach();
        }
        self.shared = None;
    }

    fn side_panel(
        &mut self,
        ui: &mut egui::Ui,
        restart: &mut bool,
        snapshot: &mut bool,
        toggle_record: &mut bool,
    ) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.heading("ASCII Cam");
                ui.label(
                    egui::RichText::new("Webcam \u{2192} live ASCII art")
                        .small()
                        .weak(),
                );
                ui.add_space(8.0);

                ui.heading("Camera");
                let status = self
                    .shared
                    .as_ref()
                    .map(|shared| lock(&shared.status).clone());
                match &status {
                    Some(CaptureStatus::Connecting) => {
                        ui.label("Connecting to capture source\u{2026}");
                    }
                    Some(CaptureStatus::Running(text)) => {
                        ui.colored_label(egui::Color32::from_rgb(120, 230, 140), text.as_str());
                    }
                    Some(CaptureStatus::Error(text)) => {
                        ui.colored_label(egui::Color32::from_rgb(255, 120, 120), text.as_str());
                    }
                    None => {
                        ui.label("No capture source.");
                    }
                }

                ui.horizontal(|ui| {
                    let is_pattern = matches!(self.source, CaptureSource::TestPattern);
                    if ui.selectable_label(!is_pattern, "Webcam").clicked() && is_pattern {
                        self.source = CaptureSource::Webcam(self.camera_index);
                        *restart = true;
                    }
                    if ui.selectable_label(is_pattern, "Test pattern").clicked() && !is_pattern {
                        self.source = CaptureSource::TestPattern;
                        *restart = true;
                    }
                });

                if let CaptureSource::Webcam(index) = &mut self.source
                    && ui
                        .add(egui::Slider::new(index, 0..=9).text("Camera index"))
                        .changed()
                {
                    self.camera_index = *index;
                    *restart = true;
                }

                if ui.button("Reconnect").clicked() {
                    *restart = true;
                }
                ui.label(
                    egui::RichText::new(
                        "No webcam, or the camera is busy? Switch to the test pattern.",
                    )
                    .small()
                    .weak(),
                );

                ui.separator();
                ui.heading("Characters");

                let mut preset = RAMP_PRESETS
                    .iter()
                    .position(|(_, ramp)| *ramp == self.cfg.ramp);
                let preset_label = preset.map_or("Custom", |index| RAMP_PRESETS[index].0);
                egui::ComboBox::from_id_salt("ramp_preset")
                    .selected_text(preset_label)
                    .show_ui(ui, |ui| {
                        for (index, (name, _)) in RAMP_PRESETS.iter().enumerate() {
                            ui.selectable_value(&mut preset, Some(index), *name);
                        }
                    });
                if let Some(index) = preset
                    && self.cfg.ramp != RAMP_PRESETS[index].1
                {
                    self.cfg.ramp = RAMP_PRESETS[index].1.to_string();
                }

                ui.label("Ramp (dark \u{2192} bright)");
                ui.text_edit_singleline(&mut self.cfg.ramp);
                ui.label(
                    egui::RichText::new("Paste any characters; unknown ones fall back to '?'.")
                        .small()
                        .weak(),
                );

                ui.add(egui::Slider::new(&mut self.cfg.cols, 40..=200).text("Grid width (chars)"));

                ui.separator();
                ui.heading("Image");
                ui.add(
                    egui::Slider::new(&mut self.cfg.brightness, -100.0..=100.0).text("Brightness"),
                );
                ui.add(egui::Slider::new(&mut self.cfg.contrast, 0.5..=3.0).text("Contrast"));
                ui.checkbox(&mut self.cfg.invert, "Invert ramp");
                ui.checkbox(&mut self.cfg.dither, "Ordered dithering (Bayer 4x4)");
                ui.checkbox(&mut self.cfg.mirror, "Mirror horizontally");

                ui.separator();
                ui.heading("Color");
                ui.horizontal(|ui| {
                    for mode in ColorMode::ALL {
                        ui.selectable_value(&mut self.cfg.color_mode, mode, mode.label());
                    }
                });

                ui.separator();
                ui.heading("Export");
                let has_image = self.rendered.is_some();
                let recording = self.recorder.is_some();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(has_image, egui::Button::new("Save snapshot"))
                        .clicked()
                    {
                        *snapshot = true;
                    }
                    let label = if recording {
                        "Stop recording"
                    } else {
                        "Record GIF"
                    };
                    if ui
                        .add_enabled(has_image || recording, egui::Button::new(label))
                        .clicked()
                    {
                        *toggle_record = true;
                    }
                });
                if let Some(recorder) = &self.recorder {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 110, 110),
                        format!("\u{25cf} REC  {} frames", recorder.frames()),
                    );
                }
                ui.label(
                    egui::RichText::new(
                        "Snapshots: snapshots/ (PNG + TXT). Recordings: recordings/ (GIF, 10 fps).",
                    )
                    .small()
                    .weak(),
                );

                if !self.last_message.is_empty() {
                    ui.separator();
                    ui.label(
                        egui::RichText::new(self.last_message.clone())
                            .small()
                            .monospace(),
                    );
                }
            });
    }

    fn draw_view(&self, ui: &mut egui::Ui) {
        let Some(texture) = &self.texture else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    "Waiting for the first frame\u{2026}\n\
                     Check the camera status on the left, or switch to the test pattern.",
                );
            });
            return;
        };

        let available = ui.available_size();
        let tex_size = texture.resolution_vec2();
        let scale = ((available.x - 8.0).max(1.0) / tex_size.x)
            .min((available.y - 8.0).max(1.0) / tex_size.y);
        let size = tex_size * scale;
        ui.centered_and_justified(|ui| {
            ui.add(egui::Image::new((texture.id(), size)));
        });
    }
}

impl eframe::App for AsciiCamApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.ingest();

        let mut restart = false;
        let mut snapshot = false;
        let mut toggle_record = false;

        egui::Panel::left("controls_panel")
            .resizable(true)
            .default_size(330.0)
            .show(ui, |ui| {
                self.side_panel(ui, &mut restart, &mut snapshot, &mut toggle_record);
            });

        if restart {
            self.restart_capture();
        }
        self.rebuild_if_needed();
        if snapshot {
            self.save_snapshot();
        }
        if toggle_record {
            self.toggle_recording();
        }
        self.record_if_due();

        egui::CentralPanel::default().show(ui, |ui| {
            self.draw_view(ui);
        });

        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    fn on_exit(&mut self) {
        self.shutdown();
    }
}

impl Drop for AsciiCamApp {
    fn drop(&mut self) {
        self.shutdown();
    }
}
