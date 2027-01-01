use font8x8::{BASIC_FONTS, BLOCK_FONTS, BOX_FONTS, UnicodeFonts};

use crate::ascii::{AsciiFrame, BACKGROUND};

pub const GLYPH_SIZE: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RenderedImage {
    pub fn to_rgb(&self) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(self.rgba.len() / 4 * 3);
        for pixel in self.rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&pixel[..3]);
        }
        rgb
    }
}

fn glyph(ch: char) -> [u8; 8] {
    BASIC_FONTS
        .get(ch)
        .or_else(|| BLOCK_FONTS.get(ch))
        .or_else(|| BOX_FONTS.get(ch))
        .or_else(|| BASIC_FONTS.get('?'))
        .unwrap_or([0; 8])
}

pub fn render_ascii(ascii: &AsciiFrame) -> RenderedImage {
    let width = ascii.cols * GLYPH_SIZE;
    let height = ascii.rows * GLYPH_SIZE;
    let mut rgba = vec![0u8; width * height * 4];

    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[0] = BACKGROUND[0];
        pixel[1] = BACKGROUND[1];
        pixel[2] = BACKGROUND[2];
        pixel[3] = 255;
    }

    if ascii.cols == 0 {
        return RenderedImage {
            width: width as u32,
            height: height as u32,
            rgba,
        };
    }

    let stride_pixels = width;
    for (index, cell) in ascii.cells.iter().enumerate() {
        let cx = index % ascii.cols;
        let cy = index / ascii.cols;
        if cy >= ascii.rows {
            break;
        }

        let rows = glyph(cell.ch);
        let origin_x = cx * GLYPH_SIZE;
        let origin_y = cy * GLYPH_SIZE;

        for (gy, bits) in rows.iter().enumerate() {
            if *bits == 0 {
                continue;
            }
            let row_start = (origin_y + gy) * stride_pixels;
            for gx in 0..GLYPH_SIZE {
                if bits & (1u8 << gx) != 0 {
                    let p = (row_start + origin_x + gx) * 4;
                    rgba[p] = cell.fg[0];
                    rgba[p + 1] = cell.fg[1];
                    rgba[p + 2] = cell.fg[2];
                    rgba[p + 3] = 255;
                }
            }
        }
    }

    RenderedImage {
        width: width as u32,
        height: height as u32,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ascii::Cell;

    fn single_cell(ch: char, fg: [u8; 3]) -> AsciiFrame {
        AsciiFrame {
            cols: 1,
            rows: 1,
            cells: vec![Cell { ch, fg }],
        }
    }

    fn background_pixel() -> [u8; 4] {
        [BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255]
    }

    #[test]
    fn blank_cell_renders_only_background() {
        let image = render_ascii(&single_cell(' ', [255, 0, 0]));
        assert_eq!(image.width, 8);
        assert_eq!(image.height, 8);
        assert_eq!(image.rgba.len(), 8 * 8 * 4);
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..] == background_pixel()[..])
        );
    }

    #[test]
    fn filled_glyph_draws_foreground_pixels() {
        let fg = [200, 40, 60];
        let image = render_ascii(&single_cell('#', fg));
        let fg_count = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[..3] == fg[..])
            .count();
        let bg_count = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[..] == background_pixel()[..])
            .count();
        assert!(fg_count > 0, "glyph should draw some pixels");
        assert!(bg_count > 0, "glyph should leave some background visible");
        assert_eq!(fg_count + bg_count, 64);
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
    }

    #[test]
    fn full_block_glyph_covers_the_whole_cell() {
        let fg = [80, 255, 130];
        let image = render_ascii(&single_cell('\u{2588}', fg));
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3] == fg[..])
        );
    }

    #[test]
    fn unknown_glyphs_fall_back_to_question_mark() {
        assert_eq!(glyph('\u{1F600}'), glyph('?'));
        let image = render_ascii(&single_cell('\u{1F600}', [255, 255, 255]));
        assert_eq!(image.rgba.len(), 8 * 8 * 4);
    }

    #[test]
    fn multiple_cells_are_laid_out_in_a_grid() {
        let ascii = AsciiFrame {
            cols: 2,
            rows: 2,
            cells: vec![
                Cell {
                    ch: '#',
                    fg: [255, 0, 0],
                },
                Cell {
                    ch: ' ',
                    fg: [0, 255, 0],
                },
                Cell {
                    ch: ' ',
                    fg: [0, 0, 255],
                },
                Cell {
                    ch: '#',
                    fg: [255, 255, 255],
                },
            ],
        };
        let image = render_ascii(&ascii);
        assert_eq!(image.width, 16);
        assert_eq!(image.height, 16);
        let pixel = |x: usize, y: usize| {
            let p = (y * 16 + x) * 4;
            [image.rgba[p], image.rgba[p + 1], image.rgba[p + 2]]
        };
        let cell_contains = |x0: usize, y0: usize, color: [u8; 3]| {
            (y0..y0 + 8).any(|y| (x0..x0 + 8).any(|x| pixel(x, y) == color))
        };
        assert!(cell_contains(0, 0, [255, 0, 0]));
        assert!(!cell_contains(8, 0, [255, 0, 0]));
        assert!(!cell_contains(8, 0, [0, 255, 0]));
        assert!(cell_contains(8, 0, BACKGROUND));
        assert!(!cell_contains(0, 8, [0, 0, 255]));
        assert!(cell_contains(0, 8, BACKGROUND));
        assert!(cell_contains(8, 8, [255, 255, 255]));
    }

    #[test]
    fn rgb_conversion_drops_alpha() {
        let image = render_ascii(&single_cell(' ', [0, 0, 0]));
        let rgb = image.to_rgb();
        assert_eq!(rgb.len(), 8 * 8 * 3);
        assert_eq!(&rgb[..3], &BACKGROUND[..]);
    }
}
