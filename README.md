# MyTranslation-rs

[![Release](https://img.shields.io/github/v/release/SirAshesh/MyTranslation-rs?display_name=tag)](https://github.com/SirAshesh/MyTranslation-rs/releases)
[![Last Commit](https://img.shields.io/github/last-commit/SirAshesh/MyTranslation-rs)](https://github.com/SirAshesh/MyTranslation-rs/commits/main)
![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange?logo=rust)
![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-blue)

[![MyTranslation-rs Preview](sample/preview.gif)](https://id.pinterest.com/pin/1005569423056533419/)

A fast, lightweight, and native Rust translation and typesetting server for manga, manhwa, and comics. It features built-in RapidOCR (DirectML on Windows, high-performance ONNX Runtime on Linux), stroke-level bubble cleaning that preserves screentones, automatic typesetting with `comic_bold.ttf`, and translation powered by cloud APIs (DeepSeek, OpenAI, Claude) or fully local on-device models (Tencent HY-MT1.5 1.8B and LiquidAI LFM3 1.7B via llama.cpp with CUDA, Vulkan, or CPU acceleration).

## Key Features
- **Cross-Platform**: Runs natively on both **Windows 10/11 (x64)** and **Linux / Ubuntu (x64)**.
- **Single Standalone Binary**: No Python environment, PyTorch, or heavy runtime dependencies required.
- **Multilingual Support**: Supports horizontal comics (LTR) and vertical Japanese manga (tategaki, RTL) with automatic line joining and junk/SFX filtering.
- **Flexible Translation Backends**:
  - **Local Model**: 1-click built-in download and execution of Tencent HY-MT1.5 1.8B or LiquidAI LFM3 1.7B with automatic hardware detection (NVIDIA CUDA, AMD/Intel Vulkan, or CPU).
  - **Cloud APIs**: OpenAI-compatible (DeepSeek, OpenAI, OpenRouter) and Claude-compatible endpoints.
- **Browser Extension Ready**: Compatible with the standalone **[MyTranslation Extension](https://github.com/SirAshesh/MyTranslation-Extension)** for Chrome and Firefox (maintained in its own repository).

## Sample

| RAW | Translated |
| :--- | :--- |
| ![RAW Sample](sample/raw.png) | ![Translated Sample](sample/translated.png) | 
Source: https://id.pinterest.com/pin/614600680437863284/

| Step By Step Translation | Step By Step Translation |
| :---: | :---: |
| <img src="sample/res2.png" width="400" alt="Step By Step Sample 1"> | <img src="sample/res3.png" width="400" alt="Step By Step Sample 2"> |

## Quick Start

1. **[Installation](docs/Installation.md)** - Install and start `MyTranslation-rs` on Windows (x64), Linux/Ubuntu (x64), or build from source.
2. **[Connect Local Client](docs/Connect-Local-Client.md)** - Configure the local model/API dashboard

## Usage & Parameters

### Inpaint Only

Remove text from manga/comic panels without running translation or typesetting.

```bash
# Clean speech bubbles in a single image (default: auto model, bubbles only)
cargo run --release --bin bubble_inpaint -- -i page.png -o page_clean.png

# Clean all pages in a folder (including SFX/outside-bubble text) with LaMa and JSON report
bubble_inpaint -i ./chapters/ch01 -o ./chapters/ch01_clean --model lama --all-text --json
```

| Parameter | Default | Description |
| :--- | :--- | :--- |
| `-i, --input <PATH>` | - | Input image file or directory (`jpg`, `jpeg`, `png`, `webp`, `bmp`). |
| `--file <PATH>` | - | Additional input image file (can be repeated). |
| `--file-list <PATH>` | - | Text file containing one image path per line. *(At least one of `--input`, `--file`, or `--file-list` is required.)* |
| `-o, --output <PATH>` | `<stem>_inpainted.<ext>` / `<dir>_inpainted/` | Output file path (single file) or directory. |
| `--in-place` | `false` | Modify input images in place (skips saving if 0 bubbles were cleaned). |
| `--lang <LANG>` | `auto` | Source language hint: `auto`, `en`, `ja`, `zh`. |
| `--ext <EXT>` | Input extension | Output extension override (e.g. `.png` or `png`) when writing to a directory or using default naming. |
| `--model-dir <PATH>` | Auto (`models/` or `MyTranslation-rs/models/`) | Directory for RapidOCR, bubble detector, and neural inpainting ONNX models. |
| `--all-text` | `false` | Also remove SFX, captions, and text outside speech bubbles. Without this flag, outside-bubble text is preserved (uses the bubble detector model). |
| `--passes <N>` | `3` | Maximum cleaning passes (`> 0`); each pass re-detects leftover text and residual ink. |
| `--model <NAME>` | `auto` | Inpainting backend: `auto`, `mi-gan` (`migan`), `lama`, or `diffusion`. Missing `mi-gan`/`lama` models are downloaded into `--model-dir`; `auto` prefers installed `lama`/`mi-gan` (or downloads `mi-gan`) and falls back to `diffusion`. |
| `--json` | `false` | Print a structured JSON batch report to `stdout` instead of progress lines. |
| `-h, --help` | - | Show CLI help message. |

---

### Inpaint + Translation

Run the full OCR, inpainting, translation, and typesetting server:

```bash
cargo run --release --bin server-rs
# Or run the compiled server-rs binary directly (default: http://127.0.0.1:5000)
```

#### Server CLI & Environment Variables

| Parameter | Default | Description |
| :--- | :--- | :--- |
| `--set-admin <USER> <PASS>` | - | CLI flag for `server-rs` to create/update Super Admin credentials in `storage.db`. |
| `PORT` | `5000` | Listening port when generating initial config (overridden by `port` in `config.json`). |
| `DATA_DIR` | Working directory | Directory where `config.json` and `storage.db` are stored. |
| `DEEPSEEK_API` | `""` | Initial DeepSeek API key when generating default config. |
| `MYTRANSLATION_ADMIN_USER` / `MYTRANSLATION_ADMIN_PASS` | - | Seed initial Super Admin credentials from environment variables on first startup. |

#### `POST /translate` (`application/x-www-form-urlencoded`)

| Parameter | Default | Description |
| :--- | :--- | :--- |
| `src` | Required | Base64 image payload, `data:` URL, or image URL. |
| `sourceLang` | `en` | Source language code (e.g. `en`, `ja`, `zh`, `ko`). |
| `targetLang` | `id` | Target language code (e.g. `id`, `en`). |
| `renderMode` | `full` | Output rendering mode: `full` (inpaint + translated text), `clean_only` / `clean` (inpainted image only via API), or `clean_with_text` / `clean_and_text` / `editor` (cleaned image + `imgMap` metadata). |
| `withoutImage` | `false` | Set `"true"` to omit the base64 output image (`img`) and return only `imgMap` translations & box geometry. |
| `type` | JSON | Set `"html"` to return an `<img src="data:image/webp;base64,...">` snippet instead of JSON. |
| `callback` | - | Valid JS identifier to wrap the response as JSONP. |

## Configuration

Settings are saved in `config.json` in the application directory:

```json
{
  "port": 5000,
  "translation_mode": "local",
  "openai_base_url": "https://api.deepseek.com",
  "openai_model": "deepseek-chat",
  "deepseek_api_key": "sk-your-key-here",
  "claude_base_url": "https://api.anthropic.com",
  "claude_model": "claude-3-5-sonnet-latest",
  "claude_api_key": "",
  "local_model": "HY-MT1.5-1.8B-Q4_K_M"
}
```

- **Web Dashboard**: Navigate to `http://127.0.0.1:5000` to adjust settings, check detected GPU/RAM hardware, and download local models directly from the UI.
- **Port**: Customize the listening port by modifying `"port"` in `config.json` or passing `PORT=5000 ./server-rs`.

## Credit

### Projects & Runtimes
- xulihang / [ImageTrans Chrome Extension](https://github.com/xulihang/ImageTrans_chrome_extension)
- koharu-rs / [Koharu](https://github.com/koharu-rs/koharu)
- ggml-org / [llama.cpp](https://github.com/ggml-org/llama.cpp): Local GGUF inference engine
- [rapidocr-core](https://crates.io/crates/rapidocr-core) & [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR): Native Rust OCR pipeline (`PP-OCRv4` / `PP-OCRv6` models)

### Models
- **Bubble & Text Detection:** ogkalu / [comic-text-and-bubble-detector](https://huggingface.co/ogkalu/comic-text-and-bubble-detector) (`detector-v4-s_int8.onnx`)
- **Neural Inpainting (MI-GAN):** [FreeHugsForRobots/ps-inpaint-migan](https://huggingface.co/FreeHugsForRobots/ps-inpaint-migan) (`migan-512-generator.onnx`)
- **Neural Inpainting (LaMa):** mayocream / [lama-manga-onnx](https://huggingface.co/mayocream/lama-manga-onnx) (`lama-manga.onnx`)

## License
MIT License.
