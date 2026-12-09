//! Thin, dynamically loaded libmpv binding.
//!
//! The binary does not link libmpv at build time. At runtime it looks for
//! `mpv-2.dll` next to `kurose.exe`, in `%APPDATA%\Kurose`, on `PATH`, or at
//! `KUROSE_MPV_DLL`. When the library is missing, playback degrades to a clear error
//! and the rest of the app keeps working.
//!
//! The API surface here is deliberately small: create/initialize, properties,
//! commands, and a non-blocking event poll. Rendering into the app window uses mpv's
//! `wid` option; libmpv owns decoding and audio output.

use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};

use libloading::Library;

use crate::error::MediaError;

type MpvHandle = *mut c_void;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpvEventInfo {
    pub id: i32,
    pub error: i32,
}

pub mod event {
    pub const NONE: i32 = 0;
    pub const SHUTDOWN: i32 = 1;
    pub const START_FILE: i32 = 6;
    pub const END_FILE: i32 = 7;
    pub const FILE_LOADED: i32 = 8;
    pub const IDLE: i32 = 11;
    pub const PAUSE: i32 = 13;
    pub const UNPAUSE: i32 = 14;
    pub const SEEK: i32 = 20;
    pub const PLAYBACK_RESTART: i32 = 21;
    pub const PROPERTY_CHANGE: i32 = 22;
    pub const QUEUE_OVERFLOW: i32 = 24;
    pub const HOOK: i32 = 25;
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

struct Api {
    create: unsafe extern "C" fn() -> MpvHandle,
    initialize: unsafe extern "C" fn(MpvHandle) -> c_int,
    set_option_string: unsafe extern "C" fn(MpvHandle, *const c_char, *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(MpvHandle, *const c_char, *const c_char) -> c_int,
    get_property_string:
        unsafe extern "C" fn(MpvHandle, *const c_char) -> *mut c_char,
    set_property: unsafe extern "C" fn(MpvHandle, *const c_char, c_int, *mut c_void) -> c_int,
    command: unsafe extern "C" fn(MpvHandle, *const *const c_char) -> c_int,
    observe_property: unsafe extern "C" fn(
        MpvHandle,
        u64,
        *const c_char,
        c_int,
    ) -> c_int,
    wait_event: unsafe extern "C" fn(MpvHandle, f64) -> *mut MpvEvent,
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    terminate_destroy: unsafe extern "C" fn(MpvHandle),
    free: unsafe extern "C" fn(*mut c_void),
}

/// A live libmpv instance. `wid` embedding is configured by [`Mpv::embed_in`].
pub struct Mpv {
    lib: Library,
    api: Api,
    handle: MpvHandle,
    loaded_dll: PathBuf,
}

unsafe impl Send for Mpv {}

impl std::fmt::Debug for Mpv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mpv")
            .field("dll", &self.loaded_dll)
            .finish_non_exhaustive()
    }
}

impl Mpv {
    /// Candidate DLL locations, in priority order.
    pub fn dll_candidates() -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(explicit) = std::env::var("KUROSE_MPV_DLL") {
            if !explicit.trim().is_empty() {
                out.push(PathBuf::from(explicit));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                out.push(dir.join("mpv-2.dll"));
                out.push(dir.join("libmpv-2.dll"));
            }
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            out.push(PathBuf::from(&appdata).join("Kurose").join("mpv-2.dll"));
        }
        out.push(PathBuf::from("mpv-2.dll"));
        out.push(PathBuf::from("libmpv-2.dll"));
        out
    }

    pub fn is_available() -> bool {
        Self::dll_candidates()
            .iter()
            .any(|path| path.is_file() || path.components().count() == 1)
    }

    pub fn load_default() -> Result<Self, MediaError> {
        let mut errors = Vec::new();
        for candidate in Self::dll_candidates() {
            match Self::open(&candidate) {
                Ok(player) => return Ok(player),
                Err(error) => errors.push(format!("{}: {error}", candidate.display())),
            }
        }
        Err(MediaError::MpvUnavailable(errors.join("; ")))
    }

    pub fn open(dll: &Path) -> Result<Self, MediaError> {
        let lib = unsafe { Library::new(dll) }
            .map_err(|e| MediaError::MpvUnavailable(format!("{}: {e}", dll.display())))?;
        unsafe {
            // Resolve each symbol with its exact signature.
            let create: unsafe extern "C" fn() -> MpvHandle = *lib
                .get(b"mpv_create\0")
                .map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let initialize: unsafe extern "C" fn(MpvHandle) -> c_int = *lib
                .get(b"mpv_initialize\0")
                .map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let set_option_string: unsafe extern "C" fn(MpvHandle, *const c_char, *const c_char) -> c_int =
                *lib.get(b"mpv_set_option_string\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let set_property_string: unsafe extern "C" fn(MpvHandle, *const c_char, *const c_char) -> c_int =
                *lib.get(b"mpv_set_property_string\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let get_property_string: unsafe extern "C" fn(MpvHandle, *const c_char) -> *mut c_char =
                *lib.get(b"mpv_get_property_string\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let set_property: unsafe extern "C" fn(MpvHandle, *const c_char, c_int, *mut c_void) -> c_int =
                *lib.get(b"mpv_set_property\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let command: unsafe extern "C" fn(MpvHandle, *const *const c_char) -> c_int =
                *lib.get(b"mpv_command\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let observe_property: unsafe extern "C" fn(MpvHandle, u64, *const c_char, c_int) -> c_int =
                *lib.get(b"mpv_observe_property\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let wait_event: unsafe extern "C" fn(MpvHandle, f64) -> *mut MpvEvent =
                *lib.get(b"mpv_wait_event\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let error_string: unsafe extern "C" fn(c_int) -> *const c_char =
                *lib.get(b"mpv_error_string\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let terminate_destroy: unsafe extern "C" fn(MpvHandle) =
                *lib.get(b"mpv_terminate_destroy\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let free: unsafe extern "C" fn(*mut c_void) =
                *lib.get(b"mpv_free\0").map_err(|e| MediaError::MpvUnavailable(e.to_string()))?;
            let handle = create();
            if handle.is_null() {
                return Err(MediaError::MpvUnavailable("mpv_create returned null".into()));
            }
            let api = Api {
                create,
                initialize,
                set_option_string,
                set_property_string,
                get_property_string,
                set_property,
                command,
                observe_property,
                wait_event,
                error_string,
                terminate_destroy,
                free,
            };
            let player = Self {
                lib,
                api,
                handle,
                loaded_dll: dll.to_path_buf(),
            };
            let code = (player.api.initialize)(handle);
            if code < 0 {
                return Err(player.error(code, "mpv_initialize"));
            }
            Ok(player)
        }
    }

    pub fn dll_path(&self) -> &Path {
        &self.loaded_dll
    }

    fn error(&self, code: c_int, operation: &'static str) -> MediaError {
        let message = unsafe {
            let ptr = (self.api.error_string)(code);
            if ptr.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        };
        MediaError::Mpv {
            operation,
            code,
            message,
        }
    }

    pub fn set_option(&self, name: &str, value: &str) -> Result<(), MediaError> {
        let name = cstring(name);
        let value = cstring(value);
        let code = unsafe { (self.api.set_option_string)(self.handle, name.as_ptr(), value.as_ptr()) };
        if code < 0 {
            Err(self.error(code, "set_option"))
        } else {
            Ok(())
        }
    }

    pub fn set_property(&self, name: &str, value: &str) -> Result<(), MediaError> {
        let name = cstring(name);
        let value = cstring(value);
        let code = unsafe { (self.api.set_property_string)(self.handle, name.as_ptr(), value.as_ptr()) };
        if code < 0 {
            Err(self.error(code, "set_property"))
        } else {
            Ok(())
        }
    }

    pub fn set_flag(&self, name: &str, value: bool) -> Result<(), MediaError> {
        let name = cstring(name);
        let mut flag: c_int = i32::from(value);
        let code = unsafe {
            (self.api.set_property)(
                self.handle,
                name.as_ptr(),
                3, // MPV_FORMAT_FLAG
                &mut flag as *mut c_int as *mut c_void,
            )
        };
        if code < 0 {
            Err(self.error(code, "set_flag"))
        } else {
            Ok(())
        }
    }

    pub fn get_property(&self, name: &str) -> Option<String> {
        let name = cstring(name);
        let ptr = unsafe { (self.api.get_property_string)(self.handle, name.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let value = unsafe { std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { (self.api.free)(ptr as *mut c_void) };
        Some(value)
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.get_property(name)?.parse().ok()
    }

    pub fn get_bool(&self, name: &str) -> Option<bool> {
        match self.get_property(name)?.as_str() {
            "yes" | "true" | "1" => Some(true),
            "no" | "false" | "0" => Some(false),
            _ => None,
        }
    }

    pub fn command(&self, args: &[&str]) -> Result<(), MediaError> {
        if args.is_empty() {
            return Err(MediaError::MpvUnavailable("empty mpv command".into()));
        }
        let strings: Vec<CString> = args.iter().map(|a| cstring(a)).collect();
        let mut pointers: Vec<*const c_char> = strings.iter().map(|s| s.as_ptr()).collect();
        pointers.push(std::ptr::null());
        let code = unsafe { (self.api.command)(self.handle, pointers.as_ptr()) };
        if code < 0 {
            Err(self.error(code, "command"))
        } else {
            Ok(())
        }
    }

    /// Embed video output into an existing Win32 window handle.
    pub fn embed_in(&self, hwnd: isize) -> Result<(), MediaError> {
        self.set_option("wid", &hwnd.to_string())
    }

    pub fn observe_properties(&self) -> Result<(), MediaError> {
        for (index, name) in ["pause", "time-pos", "duration", "eof-reached", "idle-active"]
            .iter()
            .enumerate()
        {
            let name = cstring(name);
            let code = unsafe {
                (self.api.observe_property)(self.handle, (index + 1) as u64, name.as_ptr(), 0)
            };
            if code < 0 {
                return Err(self.error(code, "observe_property"));
            }
        }
        Ok(())
    }

    /// Non-blocking event poll (`timeout_seconds = 0.0`).
    pub fn poll_event(&self) -> Option<MpvEventInfo> {
        let event = unsafe { (self.api.wait_event)(self.handle, 0.0) };
        if event.is_null() {
            return None;
        }
        let event = unsafe { &*event };
        if event.event_id == event::NONE {
            None
        } else {
            Some(MpvEventInfo {
                id: event.event_id,
                error: event.error,
            })
        }
    }

    /// Block for up to `seconds` waiting for an event.
    pub fn wait_event(&self, seconds: f64) -> Option<MpvEventInfo> {
        let event = unsafe { (self.api.wait_event)(self.handle, seconds) };
        if event.is_null() {
            return None;
        }
        let event = unsafe { &*event };
        if event.event_id == event::NONE {
            None
        } else {
            Some(MpvEventInfo {
                id: event.event_id,
                error: event.error,
            })
        }
    }

    pub fn load_file(&self, url: &str, referer: Option<&str>) -> Result<(), MediaError> {
        if let Some(referer) = referer {
            self.set_property("http-header-fields", &format!("Referer: {referer}"))?;
        }
        self.command(&["loadfile", url, "replace"])
    }

    pub fn play(&self) -> Result<(), MediaError> {
        self.set_flag("pause", false)
    }

    pub fn pause(&self) -> Result<(), MediaError> {
        self.set_flag("pause", true)
    }

    pub fn toggle_pause(&self) -> Result<(), MediaError> {
        self.command(&["cycle", "pause"])
    }

    pub fn seek_absolute(&self, seconds: f64) -> Result<(), MediaError> {
        self.command(&["seek", &format!("{seconds:.3}"), "absolute"])
    }

    pub fn set_speed(&self, speed: f32) -> Result<(), MediaError> {
        self.set_property("speed", &format!("{speed:.3}"))
    }

    pub fn set_volume(&self, volume: f32) -> Result<(), MediaError> {
        self.set_property("volume", &format!("{:.0}", volume.clamp(0.0, 1.0) * 100.0))
    }

    /// `aid` is mpv's track id ("auto", "no", "1"...). `audio_lang` is `jpn`/`eng`.
    pub fn select_audio(&self, track: &str, audio_lang: Option<&str>) -> Result<(), MediaError> {
        self.set_property("aid", track)?;
        if let Some(lang) = audio_lang {
            self.set_property("alang", lang)?;
        }
        Ok(())
    }

    pub fn select_subtitles(&self, track: &str, sub_lang: Option<&str>) -> Result<(), MediaError> {
        self.set_property("sid", track)?;
        if let Some(lang) = sub_lang {
            self.set_property("slang", lang)?;
        }
        Ok(())
    }

    pub fn set_subtitle_file(&self, path: &str) -> Result<(), MediaError> {
        self.command(&["sub-add", path, "select"])
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                (self.api.terminate_destroy)(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
        // Keep the Library alive until after terminate_destroy.
        let _ = &self.lib;
    }
}

fn cstring(value: &str) -> CString {
    CString::new(value.replace('\0', "")).unwrap_or_else(|_| CString::new("").expect("empty"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_constants_match_mpv_client_h() {
        assert_eq!(event::NONE, 0);
        assert_eq!(event::FILE_LOADED, 8);
        assert_eq!(event::END_FILE, 7);
    }

    #[test]
    fn dll_candidates_are_ordered_and_named() {
        let candidates = Mpv::dll_candidates();
        assert!(candidates.iter().any(|p| p.ends_with("mpv-2.dll")));
        assert!(candidates.len() >= 2);
    }

    #[test]
    fn missing_dll_reports_cleanly() {
        let error = Mpv::open(Path::new("definitely-not-a-real-mpv.dll")).unwrap_err();
        assert!(matches!(error, MediaError::MpvUnavailable(_)));
    }

    #[test]
    fn null_bytes_are_stripped_from_commands() {
        let value = cstring("a\0b");
        assert_eq!(value.to_str().unwrap(), "ab");
    }
}
