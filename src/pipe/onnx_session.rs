use ort::session::Session;
use std::fmt::Display;
use std::path::Path;

fn load_error(error: impl Display) -> String {
    format!("Failed to load ONNX model: {}", error)
}

pub(crate) fn load_session(path: &Path) -> Result<Session, String> {
    let threads = std::thread::available_parallelism().map_or(2, |count| count.get());
    Session::builder()
        .map_err(load_error)?
        .with_intra_threads(threads)
        .map_err(load_error)?
        .commit_from_file(path)
        .map_err(load_error)
}
