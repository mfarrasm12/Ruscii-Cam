use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use nokhwa::Camera;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
};

use crate::ascii::RgbFrame;

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    Webcam(u32),
    TestPattern,
}

impl CaptureSource {
    pub fn label(self) -> String {
        match self {
            CaptureSource::Webcam(index) => format!("Webcam {index}"),
            CaptureSource::TestPattern => "Test pattern".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureStatus {
    Connecting,
    Running(String),
    Error(String),
}

pub struct CaptureShared {
    pub latest: Mutex<Option<RgbFrame>>,
    pub status: Mutex<CaptureStatus>,
}

pub struct CaptureHandle {
    shared: Arc<CaptureShared>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn shared(&self) -> Arc<CaptureShared> {
        Arc::clone(&self.shared)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }

    pub fn detach(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.join.take();
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.detach();
    }
}

pub fn start_capture(source: CaptureSource, ctx: egui::Context) -> CaptureHandle {
    let shared = Arc::new(CaptureShared {
        latest: Mutex::new(None),
        status: Mutex::new(CaptureStatus::Connecting),
    });
    let stop = Arc::new(AtomicBool::new(false));

    let thread_shared = Arc::clone(&shared);
    let thread_stop = Arc::clone(&stop);
    let thread_ctx = ctx.clone();

    let spawned = thread::Builder::new()
        .name("ascii-cam-capture".to_string())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match source {
                CaptureSource::TestPattern => {
                    run_test_pattern(&thread_shared, &thread_stop, &thread_ctx);
                }
                CaptureSource::Webcam(index) => {
                    run_webcam(index, &thread_shared, &thread_stop, &thread_ctx);
                }
            }));
            if let Err(payload) = result {
                let detail = payload
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown error".to_string());
                set_status(
                    &thread_shared,
                    &thread_ctx,
                    CaptureStatus::Error(format!("Capture stopped unexpectedly: {detail}")),
                );
            }
        });

    match spawned {
        Ok(join) => CaptureHandle {
            shared,
            stop,
            join: Some(join),
        },
        Err(error) => {
            set_status(
                &shared,
                &ctx,
                CaptureStatus::Error(format!("Could not start capture thread: {error}")),
            );
            CaptureHandle {
                shared,
                stop,
                join: None,
            }
        }
    }
}

fn set_status(shared: &CaptureShared, ctx: &egui::Context, status: CaptureStatus) {
    *lock(&shared.status) = status;
    ctx.request_repaint();
}

fn store_frame(shared: &CaptureShared, ctx: &egui::Context, frame: RgbFrame) {
    *lock(&shared.latest) = Some(frame);
    ctx.request_repaint();
}

fn run_test_pattern(shared: &CaptureShared, stop: &AtomicBool, ctx: &egui::Context) {
    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 240;

    set_status(
        shared,
        ctx,
        CaptureStatus::Running("Test pattern (no webcam needed)".to_string()),
    );

    let started = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let time = started.elapsed().as_secs_f32();
        store_frame(shared, ctx, test_pattern_frame(time, WIDTH, HEIGHT));
        thread::sleep(Duration::from_millis(33));
    }
}

static DECODABLE_FORMATS: &[FrameFormat] = &[
    FrameFormat::YUYV,
    FrameFormat::NV12,
    FrameFormat::RAWBGR,
    FrameFormat::GRAY,
];

fn closest_format(
    width: u32,
    height: u32,
    format: FrameFormat,
    fps: u32,
) -> RequestedFormat<'static> {
    RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(CameraFormat::new(
        Resolution::new(width, height),
        format,
        fps,
    )))
}

fn format_requests() -> [RequestedFormat<'static>; 7] {
    [
        closest_format(640, 480, FrameFormat::YUYV, 30),
        closest_format(640, 480, FrameFormat::NV12, 30),
        closest_format(1280, 720, FrameFormat::YUYV, 30),
        closest_format(1280, 720, FrameFormat::NV12, 30),
        closest_format(640, 480, FrameFormat::RAWBGR, 30),
        closest_format(320, 240, FrameFormat::YUYV, 30),
        RequestedFormat::with_formats(RequestedFormatType::None, DECODABLE_FORMATS),
    ]
}

fn run_webcam(index: u32, shared: &CaptureShared, stop: &AtomicBool, ctx: &egui::Context) {
    let mut last_error = String::from("no supported frame format was found");

    for request in format_requests() {
        if stop.load(Ordering::SeqCst) {
            return;
        }

        let mut camera = match Camera::new(CameraIndex::Index(index), request) {
            Ok(camera) => camera,
            Err(error) => {
                last_error = error.to_string();
                continue;
            }
        };

        if let Err(error) = camera.open_stream() {
            last_error = format!("could not open the camera stream: {error}");
            continue;
        }

        let format = camera.camera_format();
        let resolution = format.resolution();
        set_status(
            shared,
            ctx,
            CaptureStatus::Running(format!(
                "Camera {index}: {}x{} @ {} fps ({})",
                resolution.width_x,
                resolution.height_y,
                format.frame_rate(),
                format.format()
            )),
        );

        match capture_loop(&mut camera, shared, stop, ctx) {
            Ok(()) => return,
            Err(error) => {
                let _ = camera.stop_stream();
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                last_error = error;
            }
        }
    }

    if !stop.load(Ordering::SeqCst) {
        set_status(
            shared,
            ctx,
            CaptureStatus::Error(format!(
                "Could not capture from camera {index}: {last_error}. Try closing other apps that use the webcam, pick another camera index, or switch to the test pattern."
            )),
        );
    }
}

fn capture_loop(
    camera: &mut Camera,
    shared: &CaptureShared,
    stop: &AtomicBool,
    ctx: &egui::Context,
) -> Result<(), String> {
    let mut consecutive_errors: u32 = 0;

    while !stop.load(Ordering::SeqCst) {
        let decoded = camera
            .frame()
            .and_then(|buffer| buffer.decode_image::<RgbFormat>());

        match decoded {
            Ok(image) => {
                let (width, height) = (image.width(), image.height());
                let rgb = image.into_raw();
                let expected = width as usize * height as usize * 3;
                if width == 0 || height == 0 || rgb.len() != expected {
                    consecutive_errors += 1;
                    if consecutive_errors >= 90 {
                        return Err("the camera returned malformed frames".to_string());
                    }
                    thread::sleep(Duration::from_millis(30));
                    continue;
                }
                consecutive_errors = 0;
                store_frame(shared, ctx, RgbFrame { width, height, rgb });
            }
            Err(error) => {
                consecutive_errors += 1;
                if consecutive_errors >= 90 {
                    return Err(format!("too many failed frames ({error})"));
                }
                thread::sleep(Duration::from_millis(30));
            }
        }
    }

    Ok(())
}

pub fn test_pattern_frame(time: f32, width: u32, height: u32) -> RgbFrame {
    let w = width as usize;
    let h = height as usize;
    let mut rgb = vec![0u8; w * h * 3];
    let wf = width.max(1) as f32;
    let hf = height.max(1) as f32;
    let aspect = wf / hf;

    let spot_x = 0.5 + 0.36 * (time * 0.7).cos();
    let spot_y = 0.5 + 0.34 * (time * 0.9).sin();

    for y in 0..h {
        let fy = y as f32 / hf;
        for x in 0..w {
            let fx = x as f32 / wf;

            let wave = ((fx * 7.0 + time * 1.7).sin()
                + (fy * 5.0 - time * 1.1).sin()
                + ((fx + fy) * 6.0 + time * 0.9).sin())
                / 3.0;
            let base = (wave * 0.5 + 0.5).clamp(0.0, 1.0);

            let dx = (fx - spot_x) * aspect;
            let dy = fy - spot_y;
            let spot = (1.0 - (dx * dx + dy * dy) / 0.035).clamp(0.0, 1.0);
            let value = (base * (0.2 + 0.8 * spot) + spot * 0.55).clamp(0.0, 1.0);

            let r = value * (0.55 + 0.45 * (time * 0.8 + fx * 3.0).sin()) * 255.0;
            let g = value * (0.55 + 0.45 * (time * 1.0 + fy * 3.0).sin()) * 255.0;
            let b = value * (0.60 + 0.40 * (time * 1.3).cos()) * 255.0;

            let i = (y * w + x) * 3;
            rgb[i] = r.clamp(0.0, 255.0) as u8;
            rgb[i + 1] = g.clamp(0.0, 255.0) as u8;
            rgb[i + 2] = b.clamp(0.0, 255.0) as u8;
        }
    }

    RgbFrame { width, height, rgb }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pattern_has_correct_dimensions_and_ranges() {
        let frame = test_pattern_frame(0.0, 64, 48);
        assert_eq!(frame.width, 64);
        assert_eq!(frame.height, 48);
        assert_eq!(frame.rgb.len(), 64 * 48 * 3);
    }

    #[test]
    fn test_pattern_animates() {
        let first = test_pattern_frame(0.0, 32, 24);
        let second = test_pattern_frame(0.5, 32, 24);
        assert_ne!(first.rgb, second.rgb);
    }

    #[test]
    fn format_requests_avoid_mjpeg() {
        let requests = format_requests();
        assert_eq!(requests.len(), 7);
        for request in requests {
            if let RequestedFormatType::Closest(format) = request.requested_format_type() {
                assert_ne!(format.format(), FrameFormat::MJPEG);
            }
        }
    }
}
