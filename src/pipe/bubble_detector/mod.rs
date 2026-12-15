use super::model_store::ModelSpec;
use super::onnx_session::load_session;
use crate::model::Bubble;
use image::imageops::{self, FilterType};
use image::RgbImage;
use ort::session::Session;
use ort::value::Tensor;
use std::fmt::Display;
use std::path::Path;
use std::sync::Mutex;

pub const BUBBLE_DETECTOR_SPEC: ModelSpec = ModelSpec {
    file_name: "detector-v4-s_int8.onnx",
    url: "https://huggingface.co/ogkalu/comic-text-and-bubble-detector/resolve/main/detector-v4-s_int8.onnx",
    sha256: "5fe9e4f576e49d4e7e8b0e029d6d3cdc252abd4694113e1cae120e62c931ea79",
    size_bytes: 11_120_765,
};

const INPUT_SIDE: u32 = 640;
const MIN_SCORE: f32 = 0.5;
const TEXT_BUBBLE_MIN_SCORE: f32 = 0.35;
const BUBBLE_CLASS: i64 = 0;
const TEXT_BUBBLE_CLASS: i64 = 1;
const TEXT_FREE_CLASS: i64 = 2;

const MIN_TEXT_COVERAGE: f32 = 0.5;

pub type Rect = [f32; 4];

#[derive(Debug, Default)]
pub struct BubbleZones {
    bubbles: Vec<Rect>,
    text_in_bubble: Vec<Rect>,
    text_free: Vec<Rect>,
}

fn any_contains(rects: &[Rect], x: f32, y: f32) -> bool {
    rects
        .iter()
        .any(|r| r[0] <= x && x <= r[2] && r[1] <= y && y <= r[3])
}

fn rect_area(rect: &Rect) -> f32 {
    (rect[2] - rect[0]).max(0.0) * (rect[3] - rect[1]).max(0.0)
}

fn overlap_area(a: &Rect, b: &Rect) -> f32 {
    rect_area(&[
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ])
}

fn detection_error(error: impl Display) -> String {
    format!("Bubble detector inference failed: {}", error)
}

impl BubbleZones {
    pub fn holds(&self, bubble: &Bubble) -> bool {
        let x = (bubble.x1 + bubble.x2) / 2.0;
        let y = (bubble.y1 + bubble.y2) / 2.0;
        any_contains(&self.text_in_bubble, x, y)
            || (any_contains(&self.bubbles, x, y) && !any_contains(&self.text_free, x, y))
    }
}

impl BubbleZones {
    pub fn uncovered_text(&self, covered: &[Bubble], max_area: f32) -> Vec<Rect> {
        self.text_in_bubble
            .iter()
            .filter(|zone| {
                let inked: f32 = covered
                    .iter()
                    .flat_map(|bubble| &bubble.lines)
                    .map(|line| overlap_area(zone, &[line.x1, line.y1, line.x2, line.y2]))
                    .sum();
                inked < MIN_TEXT_COVERAGE * rect_area(zone) && rect_area(zone) <= max_area
            })
            .copied()
            .collect()
    }
}

pub struct BubbleDetector {
    session: Mutex<Session>,
}

impl BubbleDetector {
    pub fn load(model_dir: &Path) -> Result<Self, String> {
        let path = BUBBLE_DETECTOR_SPEC.installed_path(model_dir).ok_or_else(|| {
            format!(
                "Bubble detector model is not installed in {}",
                model_dir.display()
            )
        })?;
        Ok(Self {
            session: Mutex::new(load_session(&path)?),
        })
    }

    pub fn detect(&self, img: &RgbImage) -> Result<BubbleZones, String> {
        let resized = imageops::resize(img, INPUT_SIDE, INPUT_SIDE, FilterType::Triangle);
        let side = INPUT_SIDE as usize;
        let mut pixels = Vec::with_capacity(side * side * 3);
        for channel in 0..3 {
            pixels.extend(resized.pixels().map(|p| p[channel] as f32 / 255.0));
        }
        let images =
            Tensor::from_array(([1usize, 3, side, side], pixels)).map_err(detection_error)?;
        let sizes = Tensor::from_array(([1usize, 2], vec![img.width() as i64, img.height() as i64]))
            .map_err(detection_error)?;

        let mut session = self
            .session
            .lock()
            .map_err(|_| "Bubble detector session lock was poisoned".to_string())?;
        let outputs = session
            .run(ort::inputs!["images" => images, "orig_target_sizes" => sizes])
            .map_err(detection_error)?;
        let (_, labels) = outputs["labels"]
            .try_extract_tensor::<i64>()
            .map_err(detection_error)?;
        let (_, boxes) = outputs["boxes"]
            .try_extract_tensor::<f32>()
            .map_err(detection_error)?;
        let (_, scores) = outputs["scores"]
            .try_extract_tensor::<f32>()
            .map_err(detection_error)?;

        let mut zones = BubbleZones::default();
        for index in (0..scores.len()).filter(|&i| scores[i] >= TEXT_BUBBLE_MIN_SCORE) {
            let rect = [
                boxes[4 * index],
                boxes[4 * index + 1],
                boxes[4 * index + 2],
                boxes[4 * index + 3],
            ];
            match labels[index] {
                BUBBLE_CLASS if scores[index] >= MIN_SCORE => zones.bubbles.push(rect),
                TEXT_BUBBLE_CLASS => zones.text_in_bubble.push(rect),
                TEXT_FREE_CLASS if scores[index] >= MIN_SCORE => zones.text_free.push(rect),
                _ => {}
            }
        }
        Ok(zones)
    }
}

#[cfg(test)]
mod tests;
