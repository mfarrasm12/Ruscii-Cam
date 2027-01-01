use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use gif::{DisposalMethod, Encoder, Frame, Repeat};

use crate::export;
use crate::render::RenderedImage;

pub const RECORD_DELAY_CS: u16 = 10;

pub struct GifRecorder {
    path: PathBuf,
    encoder: Option<Encoder<BufWriter<File>>>,
    width: u16,
    height: u16,
    delay_cs: u16,
    frames: u64,
}

impl GifRecorder {
    pub fn new(delay_cs: u16) -> Result<Self, String> {
        Self::new_in(Path::new("recordings"), delay_cs)
    }

    pub fn new_in(dir: &Path, delay_cs: u16) -> Result<Self, String> {
        fs::create_dir_all(dir)
            .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
        let path = dir.join(format!("ascii_{}.gif", export::timestamp()));
        Ok(Self {
            path,
            encoder: None,
            width: 0,
            height: 0,
            delay_cs: delay_cs.max(1),
            frames: 0,
        })
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn push(&mut self, image: &RenderedImage) -> Result<(), String> {
        let width =
            u16::try_from(image.width).map_err(|_| "frame is too wide for GIF".to_string())?;
        let height =
            u16::try_from(image.height).map_err(|_| "frame is too tall for GIF".to_string())?;
        if width == 0 || height == 0 {
            return Err("frame is empty".to_string());
        }
        let expected = width as usize * height as usize * 4;
        if image.rgba.len() != expected {
            return Err("pixel buffer size does not match frame size".to_string());
        }

        if self.encoder.is_none() {
            let file = File::create(&self.path)
                .map_err(|error| format!("could not create {}: {error}", self.path.display()))?;
            let mut encoder = Encoder::new(BufWriter::new(file), width, height, &[])
                .map_err(|error| format!("could not start GIF: {error}"))?;
            encoder
                .set_repeat(Repeat::Infinite)
                .map_err(|error| format!("could not start GIF: {error}"))?;
            self.width = width;
            self.height = height;
            self.encoder = Some(encoder);
        }

        if width != self.width || height != self.height {
            return Err("grid size changed while recording".to_string());
        }

        let rgb = image.to_rgb();
        let mut frame = Frame::from_rgb_speed(width, height, &rgb, 10);
        frame.delay = self.delay_cs;
        frame.dispose = DisposalMethod::Background;

        let encoder = self
            .encoder
            .as_mut()
            .ok_or_else(|| "GIF encoder was not initialized".to_string())?;
        encoder
            .write_frame(&frame)
            .map_err(|error| format!("could not write GIF frame: {error}"))?;
        self.frames += 1;
        Ok(())
    }

    fn finalize(&mut self) -> Result<(PathBuf, u64), String> {
        if let Some(encoder) = self.encoder.take() {
            let mut writer = encoder
                .into_inner()
                .map_err(|error| format!("could not finish GIF: {error}"))?;
            writer
                .flush()
                .map_err(|error| format!("could not flush GIF: {error}"))?;
        }
        Ok((self.path.clone(), self.frames))
    }

    pub fn finish(mut self) -> Result<(PathBuf, u64), String> {
        self.finalize()
    }
}

impl Drop for GifRecorder {
    fn drop(&mut self) {
        let _ = self.finalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ascii::{AsciiFrame, Cell};
    use crate::render::render_ascii;

    #[test]
    fn recorder_writes_a_playable_gif() {
        let dir = std::env::temp_dir().join(format!("ascii_cam_gif_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let ascii = AsciiFrame {
            cols: 4,
            rows: 2,
            cells: vec![
                Cell {
                    ch: '#',
                    fg: [255, 255, 255],
                };
                8
            ],
        };
        let rendered = render_ascii(&ascii);

        let mut recorder = GifRecorder::new_in(&dir, RECORD_DELAY_CS).expect("recorder starts");
        recorder.push(&rendered).expect("first frame written");
        recorder.push(&rendered).expect("second frame written");
        assert_eq!(recorder.frames(), 2);

        let (path, frames) = recorder.finish().expect("recorder finishes");
        assert_eq!(frames, 2);
        assert!(path.exists());

        let bytes = fs::read(&path).expect("gif readable");
        assert!(bytes.starts_with(b"GIF89a"));
        assert!(bytes.len() > 40);

        let _ = fs::remove_dir_all(&dir);
    }
}
