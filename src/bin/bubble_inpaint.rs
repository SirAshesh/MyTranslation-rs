use image::RgbImage;
use serde::Serialize;
use server_rs::model::Bubble;
use server_rs::pipe::bubble_recovery::recover_missed_bubble_text;
use server_rs::pipe::clustering::{bubble_from_region, detect_dominant_source_lang};
use server_rs::pipe::model_store::ModelSpec;
use server_rs::pipe::residual_ink::residual_ink_regions;
use server_rs::pipe::{
    clean_image_text, clean_image_text_neural, cluster_lines_with_scope, decode_bounded_rgb_image,
    BubbleDetector, NeuralInpainter, NeuralModel, OcrManager, BUBBLE_DETECTOR_SPEC,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tracing::Level;
use tracing_subscriber::FmtSubscriber;

const SUPPORTED_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp"];
const DEFAULT_MAX_PASSES: usize = 3;
const RESIDUAL_REGION_MARGIN: f32 = 12.0;
const DETECTED_ZONE_MAX_PAGE_SHARE: f32 = 0.015;

#[derive(Debug, Clone, Copy)]
enum ModelChoice {
    Auto,
    Neural(NeuralModel),
    Diffusion,
}

impl ModelChoice {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "mi-gan" | "migan" => Ok(Self::Neural(NeuralModel::MiGan)),
            "lama" => Ok(Self::Neural(NeuralModel::Lama)),
            "diffusion" => Ok(Self::Diffusion),
            other => Err(format!(
                "Unknown --model value '{}': expected auto, mi-gan, lama or diffusion",
                other
            )),
        }
    }
}

struct Engines {
    ocr: OcrManager,
    inpainter: Option<NeuralInpainter>,
    detector: Option<BubbleDetector>,
}

struct TextDetection {
    kept: Vec<Bubble>,
    detected: Vec<Bubble>,
    skipped: Vec<Bubble>,
}

#[derive(Debug)]
struct CliOptions {
    input: Option<PathBuf>,
    files: Vec<PathBuf>,
    file_list: Option<PathBuf>,
    output: Option<PathBuf>,
    in_place: bool,
    source_lang: String,
    output_ext: Option<String>,
    model_dir: Option<PathBuf>,
    json_output: bool,
    all_text: bool,
    max_passes: usize,
    model: ModelChoice,
}

#[derive(Debug, Serialize)]
struct CleanedRegion {
    pass: usize,
    text: String,
    box_rect: [f32; 4],
}

#[derive(Debug, Serialize)]
struct SkippedRegion {
    text: String,
    box_rect: [f32; 4],
}

#[derive(Debug, Serialize)]
struct FileInpaintReport {
    input: String,
    output: String,
    bubbles_cleaned: usize,
    passes_run: usize,
    regions: Vec<CleanedRegion>,
    skipped_outside_bubble: Vec<SkippedRegion>,
    ocr_ms: u64,
    inpaint_ms: u64,
    total_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct BatchInpaintReport {
    total: usize,
    succeeded: usize,
    failed: usize,
    total_bubbles_cleaned: usize,
    inpaint_model: String,
    scope: &'static str,
    elapsed_ms: u64,
    results: Vec<FileInpaintReport>,
}

fn print_usage() {
    eprintln!(
        "Usage: bubble_inpaint [OPTIONS]\n\
         \n\
         Auto-inpaint manga speech bubble text without translation.\n\
         \n\
         Options:\n\
           -i, --input <PATH>       Input image file or directory\n\
               --file <PATH>        Additional input image file (repeatable)\n\
               --file-list <PATH>   Text file with one image path per line\n\
           -o, --output <PATH>      Output file (single input) or directory\n\
               --in-place           Modify input images in place\n\
               --lang <LANG>        Source language hint: auto, en, ja, zh (default: auto)\n\
               --ext <EXT>          Output extension override for directory output (e.g. .png)\n\
               --model-dir <PATH>   Directory for RapidOCR ONNX models\n\
               --json               Print JSON report to stdout\n\
               --all-text           Also remove SFX, captions and other text outside speech bubbles.\n\
                                    Without it, text outside bubbles is kept (needs the bubble detector model)\n\
               --passes <N>         Maximum clean passes, each re-detecting leftover text (default: 3)\n\
               --model <NAME>       Inpaint model: auto, mi-gan, lama or diffusion (default: auto).\n\
                                    Missing mi-gan/lama models are downloaded into the model directory\n\
           -h, --help               Show this help message"
    );
}

fn parse_args() -> Result<Option<CliOptions>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return Ok(None);
    }

    let mut opts = CliOptions {
        input: None,
        files: Vec::new(),
        file_list: None,
        output: None,
        in_place: false,
        source_lang: "auto".to_string(),
        output_ext: None,
        model_dir: None,
        json_output: false,
        all_text: false,
        max_passes: DEFAULT_MAX_PASSES,
        model: ModelChoice::Auto,
    };

    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "-i" | "--input" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --input".to_string())?;
                opts.input = Some(PathBuf::from(val));
            }
            "--file" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --file".to_string())?;
                opts.files.push(PathBuf::from(val));
            }
            "--file-list" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --file-list".to_string())?;
                opts.file_list = Some(PathBuf::from(val));
            }
            "-o" | "--output" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --output".to_string())?;
                opts.output = Some(PathBuf::from(val));
            }
            "--in-place" => {
                opts.in_place = true;
            }
            "--lang" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --lang".to_string())?;
                opts.source_lang = val.trim().to_string();
            }
            "--ext" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --ext".to_string())?;
                let normalized = val.trim().trim_start_matches('.').to_ascii_lowercase();
                if normalized.is_empty() {
                    return Err("Output extension cannot be empty".to_string());
                }
                opts.output_ext = Some(normalized);
            }
            "--model-dir" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --model-dir".to_string())?;
                opts.model_dir = Some(PathBuf::from(val));
            }
            "--json" => {
                opts.json_output = true;
            }
            "--all-text" => {
                opts.all_text = true;
            }
            "--model" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --model".to_string())?;
                opts.model = ModelChoice::parse(val)?;
            }
            "--passes" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "Missing value for --passes".to_string())?;
                opts.max_passes = val
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|passes| *passes > 0)
                    .ok_or_else(|| "--passes must be a positive integer".to_string())?;
            }
            other => {
                return Err(format!("Unknown argument: {}", other));
            }
        }
        idx += 1;
    }

    if opts.input.is_none() && opts.files.is_empty() && opts.file_list.is_none() {
        return Err("At least one of --input, --file, or --file-list is required".to_string());
    }

    Ok(Some(opts))
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn collect_input_paths(opts: &CliOptions) -> Result<(Vec<PathBuf>, bool), String> {
    let mut collected = Vec::new();
    let mut single_file_mode = false;

    if let Some(ref input) = opts.input {
        if input.is_dir() {
            let entries = fs::read_dir(input)
                .map_err(|e| format!("Failed to read directory {}: {}", input.display(), e))?;
            let mut dir_files: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok().map(|item| item.path()))
                .filter(|path| path.is_file() && is_supported_image(path))
                .collect();
            dir_files.sort();
            collected.extend(dir_files);
        } else if input.is_file() {
            collected.push(input.clone());
            single_file_mode = opts.files.is_empty() && opts.file_list.is_none();
        } else {
            return Err(format!("Input path does not exist: {}", input.display()));
        }
    }

    for path in &opts.files {
        if !path.is_file() {
            return Err(format!("Input file does not exist: {}", path.display()));
        }
        collected.push(path.clone());
    }

    if let Some(ref list_path) = opts.file_list {
        let raw = fs::read_to_string(list_path)
            .map_err(|e| format!("Failed to read file list {}: {}", list_path.display(), e))?;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let path = PathBuf::from(trimmed);
            if !path.is_file() {
                return Err(format!("Listed input file does not exist: {}", path.display()));
            }
            collected.push(path);
        }
    }

    Ok((collected, single_file_mode))
}

fn resolve_model_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir.to_path_buf();
    }

    let local_models = PathBuf::from("models");
    if local_models.is_dir() {
        return local_models;
    }

    let repo_models = PathBuf::from("MyTranslation-rs/models");
    if repo_models.is_dir() {
        return repo_models;
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let beside_exe = exe_dir.join("models");
            if beside_exe.is_dir() {
                return beside_exe;
            }
            if let Some(repo_root) = exe_dir.parent().and_then(|p| p.parent()) {
                let root_models = repo_root.join("models");
                if root_models.is_dir() || repo_root.join("Cargo.toml").is_file() {
                    return root_models;
                }
            }
            return beside_exe;
        }
    }

    local_models
}

fn resolve_output_path(
    input_path: &Path,
    opts: &CliOptions,
    single_file_mode: bool,
) -> PathBuf {
    if opts.in_place {
        return input_path.to_path_buf();
    }

    let ext = opts
        .output_ext
        .clone()
        .or_else(|| {
            input_path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_else(|| "png".to_string());
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");

    if let Some(ref output) = opts.output {
        if single_file_mode && !output.is_dir() {
            return output.clone();
        }
        return output.join(format!("{}.{}", stem, ext));
    }

    if single_file_mode {
        let parent = input_path.parent().unwrap_or_else(|| Path::new("."));
        return parent.join(format!("{}_inpainted.{}", stem, ext));
    }

    if let Some(ref input_dir) = opts.input {
        if input_dir.is_dir() {
            let parent = input_dir.parent().unwrap_or_else(|| Path::new("."));
            let dir_name = input_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("output");
            return parent
                .join(format!("{}_inpainted", dir_name))
                .join(format!("{}.{}", stem, ext));
        }
    }

    let parent = input_path.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{}_inpainted.{}", stem, ext))
}

fn ensure_model(spec: &ModelSpec, model_dir: &Path) -> Result<(), String> {
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|e| format!("Failed to start download runtime: {}", e))?;
    runtime.block_on(spec.ensure_installed(model_dir)).map(|_| ())
}

fn load_neural(model: NeuralModel, model_dir: &Path) -> Result<NeuralInpainter, String> {
    ensure_model(model.spec(), model_dir)?;
    NeuralInpainter::load(model, model_dir)
}

fn load_detector(all_text: bool, model_dir: &Path) -> Result<Option<BubbleDetector>, String> {
    if all_text {
        return Ok(None);
    }
    ensure_model(&BUBBLE_DETECTOR_SPEC, model_dir)
        .and_then(|()| BubbleDetector::load(model_dir))
        .map(Some)
        .map_err(|e| format!("{}; use --all-text to skip the bubble filter", e))
}

fn resolve_inpainter(
    choice: ModelChoice,
    model_dir: &Path,
) -> Result<Option<NeuralInpainter>, String> {
    match choice {
        ModelChoice::Diffusion => Ok(None),
        ModelChoice::Neural(model) => load_neural(model, model_dir).map(Some),
        ModelChoice::Auto => {
            let preferred = [NeuralModel::Lama, NeuralModel::MiGan]
                .into_iter()
                .find(|model| model.spec().installed_path(model_dir).is_some())
                .unwrap_or(NeuralModel::MiGan);
            match load_neural(preferred, model_dir) {
                Ok(inpainter) => Ok(Some(inpainter)),
                Err(err) => {
                    eprintln!("Warning: {}; falling back to diffusion inpainting", err);
                    Ok(None)
                }
            }
        }
    }
}

fn detect_text_bubbles(
    engines: &Engines,
    img: &RgbImage,
    opts: &CliOptions,
    is_first_pass: bool,
) -> Result<TextDetection, String> {
    let ocr_lines = engines.ocr.run_ocr(img)?;
    let lang = detect_dominant_source_lang(&ocr_lines, &opts.source_lang).to_string();
    let bubbles = cluster_lines_with_scope(
        ocr_lines.clone(),
        img.width(),
        img.height(),
        &lang,
        opts.all_text,
    );
    let zones = engines
        .detector
        .as_ref()
        .map(|detector| detector.detect(img))
        .transpose()?;
    let (mut kept, skipped): (Vec<Bubble>, Vec<Bubble>) = match &zones {
        Some(zones) => bubbles.into_iter().partition(|bubble| zones.holds(bubble)),
        None => (bubbles, Vec::new()),
    };
    recover_missed_bubble_text(img, &engines.ocr, &ocr_lines, &mut kept, &lang);
    let detected = match &zones {
        Some(zones) if !is_first_pass || kept.is_empty() => {
            let next_id = kept.iter().map(|bubble| bubble.id).max().unwrap_or(0) + 1;
            zones
                .uncovered_text(
                    &kept,
                    DETECTED_ZONE_MAX_PAGE_SHARE * img.width() as f32 * img.height() as f32,
                )
                .into_iter()
                .enumerate()
                .filter_map(|(offset, region)| {
                    bubble_from_region(next_id + offset, region, img.width(), img.height(), &lang)
                })
                .collect()
        }
        _ => Vec::new(),
    };
    Ok(TextDetection {
        kept,
        detected,
        skipped,
    })
}

fn touches_cleaned_region(bubble: &Bubble, regions: &[CleanedRegion]) -> bool {
    regions.iter().any(|region| {
        let [x1, y1, x2, y2] = region.box_rect;
        bubble.x1 < x2 + RESIDUAL_REGION_MARGIN
            && bubble.x2 > x1 - RESIDUAL_REGION_MARGIN
            && bubble.y1 < y2 + RESIDUAL_REGION_MARGIN
            && bubble.y2 > y1 - RESIDUAL_REGION_MARGIN
    })
}

fn clean_in_passes(
    engines: &Engines,
    img: &mut RgbImage,
    opts: &CliOptions,
    report: &mut FileInpaintReport,
) -> Result<(), String> {
    for _ in 0..opts.max_passes {
        let t_detect = Instant::now();
        let detection = detect_text_bubbles(engines, img, opts, report.passes_run == 0);
        report.ocr_ms += t_detect.elapsed().as_millis() as u64;
        let TextDetection {
            kept: mut bubbles,
            detected,
            skipped,
        } = detection?;
        if report.passes_run == 0 {
            report
                .skipped_outside_bubble
                .extend(skipped.iter().map(|bubble| SkippedRegion {
                    text: bubble.source_text.clone(),
                    box_rect: [bubble.x1, bubble.y1, bubble.x2, bubble.y2],
                }));
        }
        if report.passes_run > 0 {
            bubbles.retain(|bubble| touches_cleaned_region(bubble, &report.regions));
        }
        bubbles.extend(detected);
        if report.passes_run > 0 {
            let cleaned: Vec<[f32; 4]> = report.regions.iter().map(|r| r.box_rect).collect();
            let first_id = bubbles.iter().map(|bubble| bubble.id).max().unwrap_or(0) + 1;
            bubbles.extend(
                residual_ink_regions(img, &cleaned)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(offset, region)| {
                        bubble_from_region(
                            first_id + offset,
                            region,
                            img.width(),
                            img.height(),
                            &opts.source_lang,
                        )
                    }),
            );
        }
        if bubbles.is_empty() {
            break;
        }

        let t_inpaint = Instant::now();
        match &engines.inpainter {
            Some(inpainter) => clean_image_text_neural(img, &bubbles, inpainter)?,
            None => clean_image_text(img, &bubbles),
        }
        report.inpaint_ms += t_inpaint.elapsed().as_millis() as u64;
        report.bubbles_cleaned += bubbles.len();
        report.passes_run += 1;
        report.regions.extend(bubbles.iter().map(|bubble| CleanedRegion {
            pass: report.passes_run,
            text: bubble.source_text.clone(),
            box_rect: [bubble.x1, bubble.y1, bubble.x2, bubble.y2],
        }));
    }
    Ok(())
}

fn save_image(img: &RgbImage, output_path: &Path) -> Result<(), String> {
    if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create output directory: {}", e))?;
    }
    img.save(output_path)
        .map_err(|e| format!("Failed to save output image: {}", e))
}

fn inpaint_file(
    engines: &Engines,
    input_path: &Path,
    output_path: &Path,
    opts: &CliOptions,
    report: &mut FileInpaintReport,
) -> Result<(), String> {
    let image_bytes =
        fs::read(input_path).map_err(|e| format!("Failed to read image: {}", e))?;
    let mut img = decode_bounded_rgb_image(&image_bytes)?;
    clean_in_passes(engines, &mut img, opts, report)?;
    if opts.in_place && report.bubbles_cleaned == 0 {
        return Ok(());
    }
    save_image(&img, output_path)
}

fn process_single_file(
    engines: &Engines,
    input_path: &Path,
    output_path: &Path,
    opts: &CliOptions,
) -> FileInpaintReport {
    let t_total = Instant::now();
    let mut report = FileInpaintReport {
        input: input_path.to_string_lossy().into_owned(),
        output: output_path.to_string_lossy().into_owned(),
        bubbles_cleaned: 0,
        passes_run: 0,
        regions: Vec::new(),
        skipped_outside_bubble: Vec::new(),
        ocr_ms: 0,
        inpaint_ms: 0,
        total_ms: 0,
        error: None,
    };
    report.error = inpaint_file(engines, input_path, output_path, opts, &mut report).err();
    report.total_ms = t_total.elapsed().as_millis() as u64;
    report
}

fn run() -> Result<i32, String> {
    let Some(opts) = parse_args()? else {
        return Ok(0);
    };

    let (input_paths, single_file_mode) = collect_input_paths(&opts)?;
    if input_paths.is_empty() {
        if opts.json_output {
            let empty = BatchInpaintReport {
                total: 0,
                succeeded: 0,
                failed: 0,
                total_bubbles_cleaned: 0,
                inpaint_model: "none".to_string(),
                scope: "none",
                elapsed_ms: 0,
                results: Vec::new(),
            };
            let json = serde_json::to_string_pretty(&empty)
                .map_err(|e| format!("Failed to serialize JSON report: {}", e))?;
            println!("{}", json);
        } else {
            println!("No supported images found.");
        }
        return Ok(0);
    }

    let model_dir = resolve_model_dir(opts.model_dir.as_deref());
    let engines = Engines {
        ocr: OcrManager::from_model_dir(&model_dir)?,
        inpainter: resolve_inpainter(opts.model, &model_dir)?,
        detector: load_detector(opts.all_text, &model_dir)?,
    };
    let inpaint_model = engines
        .inpainter
        .as_ref()
        .map_or("diffusion", NeuralInpainter::label)
        .to_string();

    let t_batch = Instant::now();
    let mut results = Vec::with_capacity(input_paths.len());
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut total_bubbles_cleaned = 0usize;

    for (idx, input_path) in input_paths.iter().enumerate() {
        let output_path = resolve_output_path(input_path, &opts, single_file_mode);
        let report = process_single_file(&engines, input_path, &output_path, &opts);

        if let Some(ref err) = report.error {
            failed += 1;
            if !opts.json_output {
                eprintln!(
                    "[{}/{}] Failed {}: {}",
                    idx + 1,
                    input_paths.len(),
                    input_path.display(),
                    err
                );
            }
        } else {
            succeeded += 1;
            total_bubbles_cleaned += report.bubbles_cleaned;
            if !opts.json_output {
                println!(
                    "[{}/{}] {} -> {} ({} bubbles, {} passes, {} ms)",
                    idx + 1,
                    input_paths.len(),
                    input_path.display(),
                    output_path.display(),
                    report.bubbles_cleaned,
                    report.passes_run,
                    report.total_ms
                );
            }
        }
        results.push(report);
    }

    if opts.json_output {
        let batch = BatchInpaintReport {
            total: input_paths.len(),
            succeeded,
            failed,
            total_bubbles_cleaned,
            inpaint_model,
            scope: if opts.all_text { "all-text" } else { "bubbles-only" },
            elapsed_ms: t_batch.elapsed().as_millis() as u64,
            results,
        };
        let json = serde_json::to_string_pretty(&batch)
            .map_err(|e| format!("Failed to serialize JSON report: {}", e))?;
        println!("{}", json);
    } else {
        println!(
            "Completed: {}/{} succeeded, {} bubbles inpainted in {} ms",
            succeeded,
            input_paths.len(),
            total_bubbles_cleaned,
            t_batch.elapsed().as_millis()
        );
    }

    Ok(if failed > 0 { 1 } else { 0 })
}

fn main() {
    let subscriber = FmtSubscriber::builder()
        .with_max_level(Level::WARN)
        .with_writer(std::io::stderr)
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);

    match run() {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("Error: {}", err);
            std::process::exit(1);
        }
    }
}
