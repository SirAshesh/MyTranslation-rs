use super::neural_model::NeuralModel;
use crate::pipe::onnx_session::load_session;
use image::imageops::{self, FilterType};
use image::{GrayImage, ImageBuffer, Luma, Pixel, Rgb, RgbImage};
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::fmt::Display;
use std::path::Path;
use std::sync::Mutex;

const MODEL_SIDE: u32 = 512;
const CONTEXT_PAD: u32 = 64;
const FEATHER_RADIUS: i64 = 1;
const GRAYSCALE_TOLERANCE: u8 = 6;
const FLAT_BIN: u8 = 16;
const FLAT_TOLERANCE: i32 = 14;
const FLAT_SHARE: f32 = 0.6;
const INK_GROW: i64 = 2;
const LINEART_REACH: i64 = 2;

type PixelWindow = (u32, u32, u32, u32);

pub struct NeuralInpainter {
    model: NeuralModel,
    session: Mutex<Session>,
}

fn inference_error(error: impl Display) -> String {
    format!("Inpaint model inference failed: {}", error)
}

fn resized_to<P>(
    image: &ImageBuffer<P, Vec<u8>>,
    side: u32,
    filter: FilterType,
) -> ImageBuffer<P, Vec<u8>>
where
    P: Pixel<Subpixel = u8> + 'static,
{
    if image.dimensions() == (side, side) {
        return image.clone();
    }
    imageops::resize(image, side, side, filter)
}

fn mask_bounds(mask: &[bool], width: usize, origin: (u32, u32)) -> Option<PixelWindow> {
    let mut bounds: Option<PixelWindow> = None;
    for (index, _) in mask.iter().enumerate().filter(|(_, &hole)| hole) {
        let x = origin.0 + (index % width) as u32;
        let y = origin.1 + (index / width) as u32;
        bounds = Some(match bounds {
            Some((x1, y1, x2, y2)) => (x1.min(x), y1.min(y), x2.max(x), y2.max(y)),
            None => (x, y, x, y),
        });
    }
    bounds
}

fn context_window(bounds: PixelWindow, img_width: u32, img_height: u32) -> PixelWindow {
    let (x1, y1, x2, y2) = bounds;
    let hole_side = (x2 - x1 + 1).max(y2 - y1 + 1);
    let side = MODEL_SIDE.max(hole_side + 2 * CONTEXT_PAD);
    let width = side.min(img_width);
    let height = side.min(img_height);
    let left = ((x1 + x2) / 2).saturating_sub(width / 2).min(img_width - width);
    let top = ((y1 + y2) / 2).saturating_sub(height / 2).min(img_height - height);
    (left, top, width, height)
}

fn flat_background(source: &RgbImage, hole: &GrayImage) -> Option<(Rgb<u8>, GrayImage)> {
    let covered: Vec<(u32, u32, &Rgb<u8>)> = hole
        .enumerate_pixels()
        .filter(|(_, _, flag)| flag[0] > 0)
        .map(|(x, y, _)| (x, y, source.get_pixel(x, y)))
        .collect();
    let mut bins: HashMap<[u8; 3], usize> = HashMap::new();
    for (_, _, pixel) in &covered {
        *bins.entry(pixel.0.map(|v| v / FLAT_BIN)).or_default() += 1;
    }
    let (&bin, _) = bins.iter().max_by_key(|(_, count)| **count)?;
    let members: Vec<&Rgb<u8>> = covered
        .iter()
        .filter(|(_, _, pixel)| pixel.0.map(|v| v / FLAT_BIN) == bin)
        .map(|(_, _, pixel)| *pixel)
        .collect();
    let color = Rgb([0, 1, 2].map(|channel| {
        (members.iter().map(|p| p[channel] as u32).sum::<u32>() / members.len() as u32) as u8
    }));
    let is_ink = |pixel: &Rgb<u8>| {
        (0..3).any(|c| (pixel[c] as i32 - color[c] as i32).abs() > FLAT_TOLERANCE)
    };
    if (members.len() as f32) < FLAT_SHARE * covered.len() as f32 {
        return None;
    }
    let (width, height) = hole.dimensions();
    let neighbours = |x: u32, y: u32, radius: i64| {
        (-radius..=radius)
            .flat_map(move |dy| (-radius..=radius).map(move |dx| (x as i64 + dx, y as i64 + dy)))
            .filter(move |&(nx, ny)| nx >= 0 && ny >= 0 && nx < width as i64 && ny < height as i64)
            .map(|(nx, ny)| (nx as u32, ny as u32))
    };
    let in_hole = |x: u32, y: u32| hole.get_pixel(x, y)[0] > 0;
    let ink_at = |x: u32, y: u32| is_ink(source.get_pixel(x, y));

    let mut lineart = GrayImage::new(width, height);
    for (x, y, _) in covered.iter().filter(|(x, y, pixel)| {
        is_ink(pixel)
            && neighbours(*x, *y, LINEART_REACH).any(|(nx, ny)| !in_hole(nx, ny) && ink_at(nx, ny))
    }) {
        lineart.put_pixel(*x, *y, Luma([255]));
    }

    let mut ink = GrayImage::new(width, height);
    for (x, y, _) in covered
        .iter()
        .filter(|(x, y, pixel)| is_ink(pixel) && lineart.get_pixel(*x, *y)[0] == 0)
    {
        for (nx, ny) in neighbours(*x, *y, INK_GROW) {
            if in_hole(nx, ny) && lineart.get_pixel(nx, ny)[0] == 0 {
                ink.put_pixel(nx, ny, Luma([255]));
            }
        }
    }
    Some((color, ink))
}

fn is_grayscale(image: &RgbImage) -> bool {
    image.pixels().all(|pixel| {
        let max = pixel.0.iter().max().copied().unwrap_or(0);
        let min = pixel.0.iter().min().copied().unwrap_or(0);
        max - min <= GRAYSCALE_TOLERANCE
    })
}

fn hole_coverage(hole: &GrayImage, x: u32, y: u32) -> f32 {
    if hole.get_pixel(x, y)[0] > 0 {
        return 1.0;
    }
    let mut covered = 0u32;
    let mut total = 0u32;
    for dy in -FEATHER_RADIUS..=FEATHER_RADIUS {
        for dx in -FEATHER_RADIUS..=FEATHER_RADIUS {
            let nx = x as i64 + dx;
            let ny = y as i64 + dy;
            if nx < 0 || ny < 0 || nx >= hole.width() as i64 || ny >= hole.height() as i64 {
                continue;
            }
            total += 1;
            covered += (hole.get_pixel(nx as u32, ny as u32)[0] > 0) as u32;
        }
    }
    covered as f32 / total.max(1) as f32
}

fn blend_pixel(original: &Rgb<u8>, generated: &Rgb<u8>, alpha: f32, gray: bool) -> Rgb<u8> {
    let source = if gray {
        let luma = 0.299 * generated[0] as f32 + 0.587 * generated[1] as f32 + 0.114 * generated[2] as f32;
        [luma; 3]
    } else {
        [generated[0] as f32, generated[1] as f32, generated[2] as f32]
    };
    let mut blended = [0u8; 3];
    for channel in 0..3 {
        let value = original[channel] as f32 * (1.0 - alpha) + source[channel] * alpha;
        blended[channel] = value.round().clamp(0.0, 255.0) as u8;
    }
    Rgb(blended)
}

impl NeuralInpainter {
    pub fn load(model: NeuralModel, model_dir: &Path) -> Result<Self, String> {
        let path = model.spec().installed_path(model_dir).ok_or_else(|| {
            format!(
                "Inpaint model {} is not installed in {}",
                model.label(),
                model_dir.display()
            )
        })?;
        let session = load_session(&path)?;
        Ok(Self {
            model,
            session: Mutex::new(session),
        })
    }

    pub fn label(&self) -> &'static str {
        self.model.label()
    }

    pub fn fill(
        &self,
        img: &mut RgbImage,
        origin: (u32, u32),
        width: usize,
        mask: &[bool],
    ) -> Result<(), String> {
        let Some(bounds) = mask_bounds(mask, width, origin) else {
            return Ok(());
        };
        let (left, top, win_w, win_h) = context_window(bounds, img.width(), img.height());
        let source = imageops::crop_imm(img, left, top, win_w, win_h).to_image();
        let mut hole = GrayImage::new(win_w, win_h);
        for (index, _) in mask.iter().enumerate().filter(|(_, &is_hole)| is_hole) {
            let x = origin.0 + (index % width) as u32 - left;
            let y = origin.1 + (index / width) as u32 - top;
            hole.put_pixel(x, y, Luma([255]));
        }

        let (generated, hole) = match flat_background(&source, &hole) {
            Some((color, ink)) => (RgbImage::from_pixel(win_w, win_h, color), ink),
            None => {
                let model_image = resized_to(&source, MODEL_SIDE, FilterType::Triangle);
                let model_hole = resized_to(&hole, MODEL_SIDE, FilterType::Triangle);
                let generated = self.run_model(&model_image, &model_hole)?;
                let generated = if generated.dimensions() == (win_w, win_h) {
                    generated
                } else {
                    imageops::resize(&generated, win_w, win_h, FilterType::Triangle)
                };
                (generated, hole)
            }
        };

        let gray = is_grayscale(&source);
        for y in 0..win_h {
            for x in 0..win_w {
                let alpha = hole_coverage(&hole, x, y);
                if alpha == 0.0 {
                    continue;
                }
                let blended =
                    blend_pixel(source.get_pixel(x, y), generated.get_pixel(x, y), alpha, gray);
                img.put_pixel(left + x, top + y, blended);
            }
        }
        Ok(())
    }

    fn run_model(&self, image: &RgbImage, hole: &GrayImage) -> Result<RgbImage, String> {
        let side = MODEL_SIDE as usize;
        let plane = side * side;
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Inpaint session lock was poisoned".to_string())?;

        let outputs = match self.model {
            NeuralModel::Lama => {
                let mut pixels = Vec::with_capacity(plane * 3);
                for channel in 0..3 {
                    pixels.extend(image.pixels().map(|p| p[channel] as f32 / 255.0));
                }
                let hole_flags: Vec<f32> =
                    hole.pixels().map(|p| (p[0] > 0) as u8 as f32).collect();
                let image_tensor =
                    Tensor::from_array(([1usize, 3, side, side], pixels)).map_err(inference_error)?;
                let mask_tensor = Tensor::from_array(([1usize, 1, side, side], hole_flags))
                    .map_err(inference_error)?;
                session.run(ort::inputs!["image" => image_tensor, "mask" => mask_tensor])
            }
            NeuralModel::MiGan => {
                let known: Vec<f32> = hole.pixels().map(|p| (p[0] == 0) as u8 as f32).collect();
                let mut planes: Vec<f32> = known.iter().map(|k| k - 0.5).collect();
                for channel in 0..3 {
                    planes.extend(
                        image
                            .pixels()
                            .zip(&known)
                            .map(|(p, k)| (p[channel] as f32 / 127.5 - 1.0) * k),
                    );
                }
                let input =
                    Tensor::from_array(([1usize, 4, side, side], planes)).map_err(inference_error)?;
                session.run(ort::inputs!["gen_input" => input])
            }
        }
        .map_err(inference_error)?;

        let (_, data) = outputs[0].try_extract_tensor::<f32>().map_err(inference_error)?;
        let (scale, offset) = match self.model {
            NeuralModel::Lama => (255.0, 0.0),
            NeuralModel::MiGan => (127.5, 127.5),
        };
        let to_byte = |value: f32| (value * scale + offset).round().clamp(0.0, 255.0) as u8;
        let mut generated = RgbImage::new(MODEL_SIDE, MODEL_SIDE);
        for (index, pixel) in generated.pixels_mut().enumerate() {
            *pixel = Rgb([
                to_byte(data[index]),
                to_byte(data[plane + index]),
                to_byte(data[2 * plane + index]),
            ]);
        }
        Ok(generated)
    }
}

#[cfg(test)]
mod tests;
