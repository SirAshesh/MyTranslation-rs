use image::{Pixel, RgbImage};
use std::collections::VecDeque;

const WINDOW_PAD: i64 = 6;
const REGION_SLACK: i64 = 3;
const INK_CONTRAST: u8 = 90;
const MIN_BACKGROUND_LUMA: u8 = 150;
const MIN_AREA: usize = 3;
const MAX_AREA: usize = 400;
const OUTPUT_PAD: f32 = 2.0;
const MAX_SPECKS: usize = 6;

type Window = (i64, i64, i64, i64);

fn luma_window(img: &RgbImage, region: &[f32; 4]) -> Window {
    let clamp = |value: i64, limit: u32| value.clamp(0, limit as i64 - 1);
    (
        clamp(region[0] as i64 - WINDOW_PAD, img.width()),
        clamp(region[1] as i64 - WINDOW_PAD, img.height()),
        clamp(region[2].ceil() as i64 + WINDOW_PAD, img.width()),
        clamp(region[3].ceil() as i64 + WINDOW_PAD, img.height()),
    )
}

fn median(values: &mut [u8]) -> u8 {
    values.sort_unstable();
    values[values.len() / 2]
}

fn residual_in_region(img: &RgbImage, region: &[f32; 4]) -> Vec<[f32; 4]> {
    let (x1, y1, x2, y2) = luma_window(img, region);
    let (width, height) = ((x2 - x1 + 1) as usize, (y2 - y1 + 1) as usize);
    let luma: Vec<u8> = (0..width * height)
        .map(|index| {
            let x = x1 as u32 + (index % width) as u32;
            let y = y1 as u32 + (index / width) as u32;
            img.get_pixel(x, y).to_luma()[0]
        })
        .collect();
    let background = median(&mut luma.clone());
    if background < MIN_BACKGROUND_LUMA {
        return Vec::new();
    }
    let is_ink = |index: usize| luma[index] < background - INK_CONTRAST.min(background);
    let allowed = (
        region[0] as i64 - REGION_SLACK,
        region[1] as i64 - REGION_SLACK,
        region[2].ceil() as i64 + REGION_SLACK,
        region[3].ceil() as i64 + REGION_SLACK,
    );

    let mut seen = vec![false; width * height];
    let mut found = Vec::new();
    for seed in (0..width * height).filter(|&index| is_ink(index)) {
        if seen[seed] {
            continue;
        }
        seen[seed] = true;
        let mut queue = VecDeque::from([seed]);
        let (mut area, mut left, mut top, mut right, mut bottom) =
            (0usize, usize::MAX, usize::MAX, 0usize, 0usize);
        while let Some(index) = queue.pop_front() {
            let (x, y) = (index % width, index / width);
            area += 1;
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let next = ny * width + nx;
                    if !seen[next] && is_ink(next) {
                        seen[next] = true;
                        queue.push_back(next);
                    }
                }
            }
        }
        let touches_window_edge = left == 0 || top == 0 || right + 1 == width || bottom + 1 == height;
        let (gx1, gy1) = (x1 + left as i64, y1 + top as i64);
        let (gx2, gy2) = (x1 + right as i64, y1 + bottom as i64);
        let inside = gx1 >= allowed.0 && gy1 >= allowed.1 && gx2 <= allowed.2 && gy2 <= allowed.3;
        if !touches_window_edge && inside && (MIN_AREA..=MAX_AREA).contains(&area) {
            found.push([
                gx1 as f32 - OUTPUT_PAD,
                gy1 as f32 - OUTPUT_PAD,
                gx2 as f32 + 1.0 + OUTPUT_PAD,
                gy2 as f32 + 1.0 + OUTPUT_PAD,
            ]);
        }
    }
    if found.len() > MAX_SPECKS {
        found.clear();
    }
    found
}

pub fn residual_ink_regions(img: &RgbImage, cleaned: &[[f32; 4]]) -> Vec<[f32; 4]> {
    cleaned
        .iter()
        .flat_map(|region| residual_in_region(img, region))
        .collect()
}

#[cfg(test)]
mod tests;
