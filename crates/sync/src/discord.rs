//! Discord Rich Presence over the local IPC named pipe.
//!
//! Discord must be running; connection failures are not fatal. Frames are
//! `[opcode u32 LE][length u32 LE][JSON]` and only leave the machine through the
//! local `\\.\pipe\discord-ipc-*` socket owned by the Discord desktop client.

use serde_json::Value;

use crate::error::SyncError;

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub details: String,
    pub state: String,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    /// Unix seconds. Discord renders "xx:xx elapsed".
    pub start_timestamp: Option<i64>,
    pub end_timestamp: Option<i64>,
}

impl Activity {
    pub fn watching(title: &str, episode: Option<u32>) -> Self {
        Self {
            details: title.to_string(),
            state: episode
                .map(|ep| format!("Episode {ep}"))
                .unwrap_or_else(|| "Watching".into()),
            large_image: Some("kurose".into()),
            large_text: Some("Kurose".into()),
            small_image: None,
            small_text: None,
            start_timestamp: Some(now_unix()),
            end_timestamp: None,
        }
    }

    pub fn reading(title: &str, chapter: Option<u32>) -> Self {
        Self {
            details: title.to_string(),
            state: chapter
                .map(|c| format!("Chapter {c}"))
                .unwrap_or_else(|| "Reading".into()),
            large_image: Some("kurose".into()),
            large_text: Some("Kurose".into()),
            small_image: None,
            small_text: None,
            start_timestamp: Some(now_unix()),
            end_timestamp: None,
        }
    }

    fn to_json(&self, pid: u32) -> Value {
        let mut timestamps = serde_json::Map::new();
        if let Some(start) = self.start_timestamp {
            timestamps.insert("start".into(), start.into());
        }
        if let Some(end) = self.end_timestamp {
            timestamps.insert("end".into(), end.into());
        }
        let mut assets = serde_json::Map::new();
        if let Some(image) = &self.large_image {
            assets.insert("large_image".into(), image.clone().into());
        }
        if let Some(text) = &self.large_text {
            assets.insert("large_text".into(), text.clone().into());
        }
        if let Some(image) = &self.small_image {
            assets.insert("small_image".into(), image.clone().into());
        }
        if let Some(text) = &self.small_text {
            assets.insert("small_text".into(), text.clone().into());
        }
        serde_json::json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid,
                "activity": {
                    "details": self.details,
                    "state": self.state,
                    "timestamps": timestamps,
                    "assets": assets,
                }
            },
            "nonce": format!("{}-{}", pid, now_unix())
        })
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A connected Discord IPC client. Dropping it closes the pipe.
pub struct DiscordRpc {
    pipe: Pipe,
    pid: u32,
    connected: bool,
}

impl DiscordRpc {
    /// Try `discord-ipc-0..9`. Returns `Ok(None)` when Discord is not running.
    pub fn connect() -> Result<Option<Self>, SyncError> {
        for index in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{index}");
            if let Some(mut pipe) = Pipe::open(&path) {
                let pid = std::process::id();
                let handshake = serde_json::json!({ "v": 1, "client_id": "0", "pid": pid });
                if pipe.write_frame(OP_HANDSHAKE, &handshake).is_err() {
                    continue;
                }
                // Read the READY frame; tolerate a client that stays silent.
                let _ = pipe.read_frame(500);
                return Ok(Some(Self {
                    pipe,
                    pid,
                    connected: true,
                }));
            }
        }
        Ok(None)
    }

    pub fn set_activity(&mut self, activity: &Activity) -> Result<(), SyncError> {
        if !self.connected {
            return Err(SyncError::Network("Discord IPC is not connected".into()));
        }
        self.pipe
            .write_frame(OP_FRAME, &activity.to_json(self.pid))
            .map_err(|e| {
                self.connected = false;
                SyncError::Network(format!("Discord IPC: {e}"))
            })?;
        let _ = self.pipe.read_frame(250);
        Ok(())
    }

    pub fn clear(&mut self) -> Result<(), SyncError> {
        if !self.connected {
            return Ok(());
        }
        let payload = serde_json::json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": self.pid },
            "nonce": format!("{}-{}", self.pid, now_unix())
        });
        self.pipe.write_frame(OP_FRAME, &payload).map_err(|e| {
            self.connected = false;
            SyncError::Network(format!("Discord IPC: {e}"))
        })?;
        let _ = self.pipe.read_frame(250);
        Ok(())
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }
}

impl std::fmt::Debug for DiscordRpc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiscordRpc")
            .field("pid", &self.pid)
            .field("connected", &self.connected)
            .finish()
    }
}

#[cfg(target_os = "windows")]
mod pipe_impl {
    use std::io;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_GENERIC_READ, FILE_GENERIC_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;

    pub struct Pipe {
        handle: isize,
    }

    unsafe impl Send for Pipe {}

    impl Pipe {
        pub fn open(path: &str) -> Option<Self> {
            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if handle == INVALID_HANDLE_VALUE {
                None
            } else {
                Some(Self {
                    handle: handle as isize,
                })
            }
        }

        pub fn write_frame(&mut self, opcode: u32, value: &serde_json::Value) -> io::Result<()> {
            let json = serde_json::to_vec(value)?;
            let mut frame = Vec::with_capacity(8 + json.len());
            frame.extend_from_slice(&opcode.to_le_bytes());
            frame.extend_from_slice(&(json.len() as u32).to_le_bytes());
            frame.extend_from_slice(&json);
            let mut written = 0u32;
            let ok = unsafe {
                WriteFile(
                    self.handle as _,
                    frame.as_ptr(),
                    frame.len() as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub fn read_frame(&mut self, timeout_ms: u32) -> io::Result<serde_json::Value> {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms as u64);
            let mut header = [0u8; 8];
            self.read_exact_timeout(&mut header, deadline)?;
            let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
            if length > 1 << 20 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
            }
            let mut body = vec![0u8; length];
            self.read_exact_timeout(&mut body, deadline)?;
            serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }

        fn read_exact_timeout(&mut self, buf: &mut [u8], deadline: std::time::Instant) -> io::Result<()> {
            let mut filled = 0;
            while filled < buf.len() {
                if std::time::Instant::now() >= deadline {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "IPC read timed out"));
                }
                let mut available = 0u32;
                let ok = unsafe {
                    PeekNamedPipe(
                        self.handle as _,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        &mut available,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    return Err(io::Error::last_os_error());
                }
                if available == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
                let want = (buf.len() - filled).min(available as usize);
                let mut read = 0u32;
                let ok = unsafe {
                    ReadFile(
                        self.handle as _,
                        buf[filled..].as_mut_ptr(),
                        want as u32,
                        &mut read,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    return Err(io::Error::last_os_error());
                }
                filled += read as usize;
            }
            Ok(())
        }
    }

    impl Drop for Pipe {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.handle as _);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod pipe_impl {
    use std::io::{self, Read, Write};

    pub struct Pipe {
        file: std::fs::File,
    }

    impl Pipe {
        pub fn open(path: &str) -> Option<Self> {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
                .ok()
                .map(|file| Self { file })
        }

        pub fn write_frame(&mut self, opcode: u32, value: &serde_json::Value) -> io::Result<()> {
            let json = serde_json::to_vec(value)?;
            self.file.write_all(&opcode.to_le_bytes())?;
            self.file.write_all(&(json.len() as u32).to_le_bytes())?;
            self.file.write_all(&json)?;
            self.file.flush()
        }

        pub fn read_frame(&mut self, _timeout_ms: u32) -> io::Result<serde_json::Value> {
            let mut header = [0u8; 8];
            self.file.read_exact(&mut header)?;
            let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
            if length > 1 << 20 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
            }
            let mut body = vec![0u8; length];
            self.file.read_exact(&mut body)?;
            serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }
    }
}

use pipe_impl::Pipe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_payload_shape() {
        let activity = Activity::watching("Frieren", Some(3));
        let json = activity.to_json(42);
        assert_eq!(json["cmd"], "SET_ACTIVITY");
        assert_eq!(json["args"]["pid"], 42);
        assert_eq!(json["args"]["activity"]["details"], "Frieren");
        assert_eq!(json["args"]["activity"]["state"], "Episode 3");
        assert!(json["args"]["activity"]["timestamps"]["start"].is_i64());
    }

    #[test]
    fn reading_activity_uses_chapter() {
        let activity = Activity::reading("Berserk", Some(374));
        assert_eq!(activity.state, "Chapter 374");
    }

    #[test]
    fn connect_without_discord_is_not_an_error() {
        // Discord is usually not running in CI; either outcome is valid, but it must
        // not panic or block for long.
        let result = DiscordRpc::connect();
        assert!(result.is_ok());
    }
}
