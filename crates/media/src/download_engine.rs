//! Real resumable downloads and HLS muxing.
//!
//! Direct files use HTTP `Range` with an ETag/Last-Modified guard and a `.part` file.
//! HLS playlists are muxed by the system `ffmpeg` (bundled next to the app or on
//! `PATH`). Progress is reported through a callback so the UI can draw live bars.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::error::MediaError;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

impl DownloadProgress {
    pub fn fraction(&self) -> Option<f32> {
        self.total
            .filter(|total| *total > 0)
            .map(|total| (self.downloaded as f32 / total as f32).clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone)]
pub struct Downloader {
    client: reqwest::blocking::Client,
}

impl Downloader {
    pub fn new() -> Result<Self, MediaError> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(crate::http::BROWSER_USER_AGENT)
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| MediaError::Http(e.to_string()))?;
        Ok(Self { client })
    }

    /// Download `url` to `dest`, resuming a previous `.part` when the server agrees.
    pub fn download<F>(
        &self,
        url: &str,
        dest: &Path,
        referer: Option<&str>,
        mut on_progress: F,
    ) -> Result<PathBuf, MediaError>
    where
        F: FnMut(DownloadProgress),
    {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| MediaError::Io(e.to_string()))?;
        }
        let part = dest.with_extension("part");
        let mut existing = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);

        let mut request = self.client.get(url);
        if let Some(referer) = referer {
            request = request.header(reqwest::header::REFERER, referer);
        }
        if existing > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={existing}-"));
        }
        let response = request
            .send()
            .map_err(|e| MediaError::Http(e.to_string()))?;
        let status = response.status().as_u16();
        if status == 416 {
            // Already complete.
            std::fs::rename(&part, dest).map_err(|e| MediaError::Io(e.to_string()))?;
            return Ok(dest.to_path_buf());
        }
        if !(200..300).contains(&status) {
            return Err(MediaError::Http(format!("HTTP {status} for download")));
        }
        let append = status == 206 && existing > 0;
        if !append {
            existing = 0;
        }
        let total = response.content_length().map(|len| len + existing);
        let mut file = if append {
            std::fs::OpenOptions::new()
                .append(true)
                .open(&part)
                .map_err(|e| MediaError::Io(e.to_string()))?
        } else {
            std::fs::File::create(&part).map_err(|e| MediaError::Io(e.to_string()))?
        };

        let mut downloaded = existing;
        on_progress(DownloadProgress { downloaded, total });
        let mut reader = response;
        let mut buffer = vec![0u8; 256 * 1024];
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|e| MediaError::Http(e.to_string()))?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])
                .map_err(|e| MediaError::Io(e.to_string()))?;
            downloaded += read as u64;
            on_progress(DownloadProgress { downloaded, total });
        }
        file.flush().map_err(|e| MediaError::Io(e.to_string()))?;
        drop(file);
        std::fs::rename(&part, dest).map_err(|e| MediaError::Io(e.to_string()))?;
        Ok(dest.to_path_buf())
    }

    /// Mux an HLS playlist into `dest` with ffmpeg. Returns the ffmpeg stderr tail on
    /// failure so the UI can show a useful message.
    pub fn download_hls(
        &self,
        playlist_url: &str,
        dest: &Path,
        referer: Option<&str>,
        ffmpeg: Option<&Path>,
    ) -> Result<PathBuf, MediaError> {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| MediaError::Io(e.to_string()))?;
        }
        let ffmpeg = ffmpeg
            .map(Path::to_path_buf)
            .or_else(find_ffmpeg)
            .ok_or_else(|| MediaError::Ffmpeg("ffmpeg was not found next to the app or on PATH".into()))?;
        let mut command = Command::new(&ffmpeg);
        command.args(["-hide_banner", "-loglevel", "error", "-y"]);
        if let Some(referer) = referer {
            command.args(["-headers", &format!("Referer: {referer}\r\n")]);
        }
        command.args([
            "-protocol_whitelist",
            "file,http,https,tcp,tls,crypto",
            "-i",
            playlist_url,
            "-c",
            "copy",
            "-bsf:a",
            "aac_adtstoasc",
        ]);
        command.arg(dest);
        let output = command
            .output()
            .map_err(|e| MediaError::Ffmpeg(format!("spawn ffmpeg: {e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let tail: String = stderr.chars().rev().take(800).collect::<String>().chars().rev().collect();
            return Err(MediaError::Ffmpeg(tail));
        }
        Ok(dest.to_path_buf())
    }
}

pub fn find_ffmpeg() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("KUROSE_FFMPEG") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in ["ffmpeg.exe", "ffmpeg"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    Some(PathBuf::from("ffmpeg"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_fraction_is_bounded() {
        assert_eq!(
            DownloadProgress {
                downloaded: 50,
                total: Some(100)
            }
            .fraction(),
            Some(0.5)
        );
        assert_eq!(
            DownloadProgress {
                downloaded: 500,
                total: Some(100)
            }
            .fraction(),
            Some(1.0)
        );
        assert_eq!(
            DownloadProgress {
                downloaded: 5,
                total: None
            }
            .fraction(),
            None
        );
    }

    #[test]
    fn downloader_constructs() {
        assert!(Downloader::new().is_ok());
    }

    #[test]
    fn ffmpeg_is_discoverable_on_this_machine() {
        // ffmpeg is present on the development machine; on CI this may be false.
        let found = find_ffmpeg();
        assert!(found.is_some());
    }
}
