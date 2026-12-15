use crate::utilities::download_file;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const PROGRESS_STEP_PERCENT: u64 = 10;

pub struct ModelSpec {
    pub file_name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
}

impl ModelSpec {
    pub fn installed_path(&self, model_dir: &Path) -> Option<PathBuf> {
        let path = model_dir.join(self.file_name);
        let size = fs::metadata(&path).ok()?.len();
        (size == self.size_bytes).then_some(path)
    }

    pub async fn ensure_installed(&self, model_dir: &Path) -> Result<PathBuf, String> {
        if let Some(path) = self.installed_path(model_dir) {
            return Ok(path);
        }

        let destination = model_dir.join(self.file_name);
        eprintln!(
            "Downloading model {} ({} MB)...",
            self.file_name,
            self.size_bytes / 1_000_000
        );
        let last_reported_percent = AtomicU64::new(0);
        download_file(&reqwest::Client::new(), self.url, &destination, |done, total| {
            let percent = done * 100 / total.max(1);
            let previous = last_reported_percent.load(Ordering::Relaxed);
            if percent >= previous + PROGRESS_STEP_PERCENT {
                last_reported_percent.store(percent, Ordering::Relaxed);
                eprintln!("  {}%", percent);
            }
        })
        .await?;

        verify_sha256(&destination, self.sha256)?;
        Ok(destination)
    }
}

fn verify_sha256(path: &Path, expected: &str) -> Result<(), String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open {}: {}", path.display(), e))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)
        .map_err(|e| format!("Failed to hash {}: {}", path.display(), e))?;
    if format!("{:x}", hasher.finalize()) == expected {
        return Ok(());
    }
    drop(file);
    let _ = fs::remove_file(path);
    Err(format!(
        "Downloaded model {} failed its SHA-256 check and was deleted",
        path.display()
    ))
}

#[cfg(test)]
mod tests;
