#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Mono,
    Green,
    Amber,
    Color,
}

impl ColorMode {
    pub const ALL: [ColorMode; 4] = [
        ColorMode::Mono,
        ColorMode::Green,
        ColorMode::Amber,
        ColorMode::Color,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Mono => "Mono",
            ColorMode::Green => "Green",
            ColorMode::Amber => "Amber",
            ColorMode::Color => "Color",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AsciiConfig {
    pub cols: u32,
    pub ramp: String,
    pub invert: bool,
    pub brightness: f32,
    pub contrast: f32,
    pub dither: bool,
    pub mirror: bool,
    pub color_mode: ColorMode,
}

impl Default for AsciiConfig {
    fn default() -> Self {
        Self {
            cols: 96,
            ramp: " .:-=+*#%@".to_string(),
            invert: false,
            brightness: 0.0,
            contrast: 1.0,
            dither: false,
            mirror: false,
            color_mode: ColorMode::Mono,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RgbFrame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: [u8; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsciiFrame {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
}

impl AsciiFrame {
    pub fn to_text(&self) -> String {
        let mut text = String::with_capacity((self.cols + 1) * self.rows);
        for row in 0..self.rows {
            if row > 0 {
                text.push('\n');
            }
            for cell in &self.cells[row * self.cols..(row + 1) * self.cols] {
                text.push(cell.ch);
            }
        }
        text
    }
}

pub const BACKGROUND: [u8; 3] = [10, 10, 14];

const BAYER4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

pub fn frame_to_ascii(frame: &RgbFrame, cfg: &AsciiConfig) -> AsciiFrame {
    let ramp: Vec<char> = if cfg.ramp.is_empty() {
        vec![' ']
    } else {
        cfg.ramp.chars().collect()
    };

    let frame_width = frame.width as usize;
    let frame_height = frame.height as usize;
    if frame_width == 0 || frame_height == 0 || frame.rgb.len() < frame_width * frame_height * 3 {
        return AsciiFrame {
            cols: cfg.cols.max(1) as usize,
            rows: 0,
            cells: Vec::new(),
        };
    }

    let cols = cfg.cols.max(1) as usize;
    let rows = ((cols * frame_height + frame_width / 2) / frame_width).max(1);

    let levels = ramp.len();
    let step = if levels > 1 {
        255.0 / (levels as f32 - 1.0)
    } else {
        0.0
    };

    let mut cells = Vec::with_capacity(cols * rows);
    for cy in 0..rows {
        let y0 = cy * frame_height / rows;
        let y1 = (((cy + 1) * frame_height) / rows)
            .max(y0 + 1)
            .min(frame_height);
        for cx in 0..cols {
            let source_col = if cfg.mirror { cols - 1 - cx } else { cx };
            let x0 = source_col * frame_width / cols;
            let x1 = (((source_col + 1) * frame_width) / cols)
                .max(x0 + 1)
                .min(frame_width);

            let mut sum = [0u64; 3];
            let mut count = 0u64;
            for y in y0..y1 {
                let row_start = y * frame_width * 3;
                for x in x0..x1 {
                    let i = row_start + x * 3;
                    sum[0] += u64::from(frame.rgb[i]);
                    sum[1] += u64::from(frame.rgb[i + 1]);
                    sum[2] += u64::from(frame.rgb[i + 2]);
                    count += 1;
                }
            }
            let count = count.max(1) as f32;
            let r = sum[0] as f32 / count;
            let g = sum[1] as f32 / count;
            let b = sum[2] as f32 / count;

            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let mut lum =
                ((luma - 128.0) * cfg.contrast + 128.0 + cfg.brightness).clamp(0.0, 255.0);
            if cfg.invert {
                lum = 255.0 - lum;
            }
            if cfg.dither {
                let threshold = (f32::from(BAYER4[cy % 4][cx % 4]) + 0.5) / 16.0 - 0.5;
                lum = (lum + threshold * step).clamp(0.0, 255.0);
            }

            let index = if levels <= 1 {
                0
            } else {
                ((lum / 255.0) * (levels as f32 - 1.0)).round() as usize
            }
            .min(levels - 1);

            let fg = match cfg.color_mode {
                ColorMode::Mono => [235, 235, 245],
                ColorMode::Green => [80, 255, 130],
                ColorMode::Amber => [255, 176, 0],
                ColorMode::Color => {
                    let max_channel = r.max(g).max(b);
                    if max_channel < 1.0 {
                        [0, 0, 0]
                    } else {
                        let gain = 255.0 / max_channel;
                        [(r * gain) as u8, (g * gain) as u8, (b * gain) as u8]
                    }
                }
            };

            cells.push(Cell {
                ch: ramp[index],
                fg,
            });
        }
    }

    AsciiFrame { cols, rows, cells }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_frame(width: u32, height: u32, rgb: [u8; 3]) -> RgbFrame {
        let mut pixels = Vec::with_capacity((width * height * 3) as usize);
        for _ in 0..width * height {
            pixels.extend_from_slice(&rgb);
        }
        RgbFrame {
            width,
            height,
            rgb: pixels,
        }
    }

    #[test]
    fn dimensions_follow_frame_aspect_ratio() {
        let frame = solid_frame(640, 480, [128, 128, 128]);
        let cfg = AsciiConfig {
            cols: 96,
            ..AsciiConfig::default()
        };
        let ascii = frame_to_ascii(&frame, &cfg);
        assert_eq!(ascii.cols, 96);
        assert_eq!(ascii.rows, 72);
        assert_eq!(ascii.cells.len(), 96 * 72);
    }

    #[test]
    fn white_maps_to_last_ramp_char_and_black_to_first() {
        let cfg = AsciiConfig {
            cols: 8,
            ramp: " .#".to_string(),
            ..AsciiConfig::default()
        };
        let white = frame_to_ascii(&solid_frame(16, 8, [255, 255, 255]), &cfg);
        let black = frame_to_ascii(&solid_frame(16, 8, [0, 0, 0]), &cfg);
        assert!(white.cells.iter().all(|cell| cell.ch == '#'));
        assert!(black.cells.iter().all(|cell| cell.ch == ' '));
    }

    #[test]
    fn invert_flips_the_ramp() {
        let cfg = AsciiConfig {
            cols: 8,
            ramp: " .#".to_string(),
            invert: true,
            ..AsciiConfig::default()
        };
        let white = frame_to_ascii(&solid_frame(16, 8, [255, 255, 255]), &cfg);
        assert!(white.cells.iter().all(|cell| cell.ch == ' '));
    }

    #[test]
    fn brightness_clamps_to_ramp_ends() {
        let bright = AsciiConfig {
            cols: 8,
            ramp: " .#".to_string(),
            brightness: 1000.0,
            ..AsciiConfig::default()
        };
        let dark = AsciiConfig {
            cols: 8,
            ramp: " .#".to_string(),
            brightness: -1000.0,
            ..AsciiConfig::default()
        };
        let frame = solid_frame(16, 8, [120, 120, 120]);
        assert!(
            frame_to_ascii(&frame, &bright)
                .cells
                .iter()
                .all(|cell| cell.ch == '#')
        );
        assert!(
            frame_to_ascii(&frame, &dark)
                .cells
                .iter()
                .all(|cell| cell.ch == ' ')
        );
    }

    #[test]
    fn mirror_flips_columns() {
        let cfg = AsciiConfig {
            cols: 8,
            ramp: " .#".to_string(),
            ..AsciiConfig::default()
        };
        let mut frame = solid_frame(8, 2, [0, 0, 0]);
        for y in 0..2usize {
            for x in 0..4usize {
                let i = (y * 8 + x) * 3;
                frame.rgb[i] = 255;
                frame.rgb[i + 1] = 255;
                frame.rgb[i + 2] = 255;
            }
        }
        let normal = frame_to_ascii(&frame, &cfg);
        let first_row: String = normal.cells[..8].iter().map(|cell| cell.ch).collect();
        assert_eq!(first_row, "####    ");

        let mirrored = frame_to_ascii(
            &frame,
            &AsciiConfig {
                mirror: true,
                ..cfg
            },
        );
        let mirrored_row: String = mirrored.cells[..8].iter().map(|cell| cell.ch).collect();
        assert_eq!(mirrored_row, "    ####");
    }

    #[test]
    fn empty_ramp_and_degenerate_frames_do_not_panic() {
        let cfg = AsciiConfig {
            cols: 8,
            ramp: String::new(),
            ..AsciiConfig::default()
        };
        let ascii = frame_to_ascii(&solid_frame(16, 8, [200, 200, 200]), &cfg);
        assert!(ascii.cells.iter().all(|cell| cell.ch == ' '));

        let empty = RgbFrame {
            width: 0,
            height: 0,
            rgb: Vec::new(),
        };
        let ascii = frame_to_ascii(&empty, &cfg);
        assert_eq!(ascii.rows, 0);
        assert_eq!(ascii.to_text(), "");
    }

    #[test]
    fn single_character_ramp_and_dithering_work() {
        let cfg = AsciiConfig {
            cols: 16,
            ramp: "*".to_string(),
            dither: true,
            ..AsciiConfig::default()
        };
        let ascii = frame_to_ascii(&solid_frame(32, 16, [100, 150, 90]), &cfg);
        assert!(ascii.cells.iter().all(|cell| cell.ch == '*'));
    }

    #[test]
    fn color_mode_normalizes_cell_color() {
        let cfg = AsciiConfig {
            cols: 4,
            ramp: " #".to_string(),
            color_mode: ColorMode::Color,
            ..AsciiConfig::default()
        };
        let ascii = frame_to_ascii(&solid_frame(8, 8, [200, 100, 50]), &cfg);
        let fg = ascii.cells[0].fg;
        assert_eq!(fg[0], 255);
        assert!((126..=128).contains(&fg[1]));
        assert!((62..=64).contains(&fg[2]));
    }

    #[test]
    fn text_has_one_line_per_row() {
        let cfg = AsciiConfig {
            cols: 10,
            ..AsciiConfig::default()
        };
        let ascii = frame_to_ascii(&solid_frame(20, 20, [128, 128, 128]), &cfg);
        let text = ascii.to_text();
        assert_eq!(text.lines().count(), ascii.rows);
        assert!(text.lines().all(|line| line.chars().count() == ascii.cols));
    }
}
