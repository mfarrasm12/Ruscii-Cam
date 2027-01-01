use std::fs;
use std::path::{Path, PathBuf};

use crate::ascii::AsciiFrame;
use crate::render::RenderedImage;

pub fn timestamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S_%3f").to_string()
}

pub fn save_snapshot(
    ascii: &AsciiFrame,
    rendered: &RenderedImage,
) -> Result<(PathBuf, PathBuf), String> {
    save_snapshot_in(Path::new("snapshots"), ascii, rendered)
}

pub fn save_snapshot_in(
    dir: &Path,
    ascii: &AsciiFrame,
    rendered: &RenderedImage,
) -> Result<(PathBuf, PathBuf), String> {
    if rendered.width == 0 || rendered.height == 0 {
        return Err("the picture is empty".to_string());
    }
    fs::create_dir_all(dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;

    let stem = format!("ascii_{}", timestamp());
    let png_path = dir.join(format!("{stem}.png"));
    let txt_path = dir.join(format!("{stem}.txt"));

    image::save_buffer(
        &png_path,
        &rendered.rgba,
        rendered.width,
        rendered.height,
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|error| format!("could not write {}: {error}", png_path.display()))?;

    fs::write(&txt_path, ascii.to_text())
        .map_err(|error| format!("could not write {}: {error}", txt_path.display()))?;

    Ok((png_path, txt_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ascii::{AsciiConfig, frame_to_ascii};
    use crate::render::render_ascii;

    #[test]
    fn snapshot_writes_png_and_txt() {
        let dir =
            std::env::temp_dir().join(format!("ascii_cam_snapshot_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let frame = crate::ascii::RgbFrame {
            width: 16,
            height: 16,
            rgb: vec![200; 16 * 16 * 3],
        };
        let ascii = frame_to_ascii(
            &frame,
            &AsciiConfig {
                cols: 8,
                ..AsciiConfig::default()
            },
        );
        let rendered = render_ascii(&ascii);

        let (png_path, txt_path) = save_snapshot_in(&dir, &ascii, &rendered).expect("save works");
        assert!(png_path.exists());
        assert!(txt_path.exists());

        let png_bytes = fs::read(&png_path).expect("png readable");
        assert!(png_bytes.starts_with(&[0x89, b'P', b'N', b'G']));

        let text = fs::read_to_string(&txt_path).expect("txt readable");
        assert_eq!(text, ascii.to_text());

        let _ = fs::remove_dir_all(&dir);
    }
}
