//! Offscreen WebView2 network interceptor.
//!
//! Many player pages decrypt their source URL in JavaScript. `sniffer.capture_stream`
//! loads the page in a hidden WebView2 and records the first `.m3u8`/`.mp4`/`.webm`
//! request together with the `Referer` and `User-Agent` the player itself used. The
//! host then feeds those headers to libmpv.
//!
//! The extension never receives browser privileges: it supplies a URL, the host owns
//! the WebView2 instance, its data folder and the timeout.

use std::time::Duration;

use crate::error::ExtError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedStream {
    pub url: String,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
    pub kind: StreamKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Hls,
    Mp4,
    Webm,
    Unknown,
}

impl CapturedStream {
    pub fn classify(url: &str) -> StreamKind {
        let lower = url.to_ascii_lowercase();
        if lower.contains(".m3u8") {
            StreamKind::Hls
        } else if lower.contains(".mp4") {
            StreamKind::Mp4
        } else if lower.contains(".webm") {
            StreamKind::Webm
        } else {
            StreamKind::Unknown
        }
    }

    pub fn is_media_url(url: &str) -> bool {
        let kind = Self::classify(url);
        kind != StreamKind::Unknown
    }
}

#[derive(Debug, Clone)]
pub struct SnifferConfig {
    pub timeout: Duration,
    pub user_data_dir: Option<std::path::PathBuf>,
    pub window_size: (i32, i32),
}

impl Default for SnifferConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(25),
            user_data_dir: None,
            window_size: (1280, 720),
        }
    }
}

/// Capture a media request from an embed/player page.
pub fn capture_stream(
    page_url: &str,
    referer: Option<&str>,
    config: &SnifferConfig,
) -> Result<CapturedStream, ExtError> {
    if !page_url.starts_with("https://") {
        return Err(ExtError::Sniffer("only https player URLs are allowed".into()));
    }
    platform::capture(page_url, referer, config)
}

#[cfg(windows)]
mod platform {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler,
        WebResourceRequestedEventHandler,
    };
    use windows::core::{Interface, HSTRING, PWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    use super::{CapturedStream, SnifferConfig};
    use crate::error::ExtError;

    pub fn capture(
        page_url: &str,
        referer: Option<&str>,
        config: &SnifferConfig,
    ) -> Result<CapturedStream, ExtError> {
        let page_url = page_url.to_string();
        let referer = referer.map(str::to_string);
        let config = config.clone();
        let (tx, rx) = mpsc::channel();
        let timeout = config.timeout;
        let worker = std::thread::spawn(move || {
            let result = run(&page_url, referer.as_deref(), &config, &tx);
            let _ = tx.send(Err(match result {
                Ok(()) => ExtError::Sniffer("capture finished without a stream".into()),
                Err(e) => e,
            }));
        });
        let first = rx
            .recv_timeout(timeout + Duration::from_secs(5))
            .map_err(|_| ExtError::Sniffer("WebView2 capture timed out".into()))?;
        // The worker also sends a terminal error; ignore it if we already returned.
        match first {
            Ok(stream) => {
                let _ = worker.join();
                Ok(stream)
            }
            Err(error) => {
                let _ = worker.join();
                Err(error)
            }
        }
    }

    fn run(
        page_url: &str,
        referer: Option<&str>,
        config: &SnifferConfig,
        tx: &mpsc::Sender<Result<CapturedStream, ExtError>>,
    ) -> Result<(), ExtError> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let window = HiddenWindow::create(config.window_size)?;
        let user_data = config
            .user_data_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join(format!("kurose-webview2-{}", std::process::id())));
        let user_data = HSTRING::from(user_data.to_string_lossy().to_string());
        let empty = HSTRING::new();

        let deadline = Instant::now() + config.timeout;
        let found: std::sync::Arc<std::sync::Mutex<Option<CapturedStream>>> =
            std::sync::Arc::new(std::sync::Mutex::new(None));
        let page = page_url.to_string();
        let referer = referer.map(str::to_string);
        let hwnd = window.hwnd;
        let found_for_env = found.clone();

        let environment_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |hr, environment| {
                hr?;
                let environment = environment
                    .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))?;
                let environment_for_controller = environment.clone();
                let page = page.clone();
                let referer = referer.clone();
                let found_for_controller = found_for_env.clone();
                let controller_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |hr, controller| {
                        hr?;
                        let controller = controller.ok_or_else(|| {
                            windows::core::Error::from(windows::Win32::Foundation::E_POINTER)
                        })?;
                        unsafe {
                        let webview = controller.CoreWebView2()?;
                        controller.SetBounds(RECT {
                            left: 0,
                            top: 0,
                            right: 1280,
                            bottom: 720,
                        })?;
                        controller.SetIsVisible(true)?;

                        // Capture HLS/DASH/MP4 requests.
                        for filter in ["*://*/*.m3u8*", "*://*/*.mp4*", "*://*/*.webm*"] {
                            webview.AddWebResourceRequestedFilter(
                                &HSTRING::from(filter),
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                            )?;
                        }
                        let found_cb = found_for_controller.clone();
                        let handler = WebResourceRequestedEventHandler::create(Box::new(
                            move |_sender, args| {
                                let Some(args) = args else {
                                    return Ok(());
                                };
                                unsafe {
                                let request = args.Request()?;
                                let mut uri_ptr = PWSTR::null();
                                request.Uri(&mut uri_ptr)?;
                                let uri = pwstr_to_string(&uri_ptr);
                                if !CapturedStream::is_media_url(&uri) {
                                    return Ok(());
                                }
                                let headers = request.Headers()?;
                                let referer = header_value(&headers, "Referer");
                                let user_agent = header_value(&headers, "User-Agent");
                                let mut slot = found_cb.lock().unwrap();
                                if slot.is_none() {
                                    *slot = Some(CapturedStream {
                                        kind: CapturedStream::classify(&uri),
                                        url: uri,
                                        referer,
                                        user_agent,
                                    });
                                }
                                }
                                Ok(())
                            },
                        ));
                        webview.add_WebResourceRequested(&handler, std::ptr::null_mut())?;

                        let nav = NavigationCompletedEventHandler::create(Box::new(|_sender, _args| Ok(())));
                        webview.add_NavigationCompleted(&nav, std::ptr::null_mut())?;

                        // Recreate the player's navigation, including Referer.
                        let environment2: ICoreWebView2Environment2 =
                            environment_for_controller.cast()?;
                        let request = environment2.CreateWebResourceRequest(
                            &HSTRING::from(page),
                            &HSTRING::from("GET"),
                            None,
                            None,
                        )?;
                        if let Some(referer) = referer {
                            request
                                .Headers()?
                                .SetHeader(&HSTRING::from("Referer"), &HSTRING::from(referer))?;
                        }
                        let webview2: ICoreWebView2_2 = webview.cast()?;
                        webview2.NavigateWithWebResourceRequest(&request)?;
                        }
                        Ok(())
                    },
                ));
                unsafe {
                    environment.CreateCoreWebView2Controller(hwnd, &controller_handler)?;
                }
                Ok(())
            },
        ));

        unsafe {
            webview2_com_sys::Microsoft::Web::WebView2::Win32::CreateCoreWebView2EnvironmentWithOptions(
                &empty,
                &user_data,
                None,
                &environment_handler,
            )
            .map_err(|e| ExtError::Sniffer(format!("create WebView2 environment: {e}")))?;
        }

        // Pump COM/UI messages until a stream is captured or time runs out.
        let mut msg = MSG::default();
        while Instant::now() < deadline {
            if let Ok(stream) = found.lock().unwrap().take().ok_or(()) {
                let _ = tx.send(Ok(stream));
                return Ok(());
            }
            let has_message = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool();
            if has_message {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            } else {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        Err(ExtError::Sniffer(format!(
            "no .m3u8/.mp4 request observed within {}s",
            config.timeout.as_secs()
        )))
    }

    fn pwstr_to_string(value: &PWSTR) -> String {
        if value.is_null() {
            return String::new();
        }
        unsafe { value.to_string().unwrap_or_default() }
    }

    fn header_value(headers: &ICoreWebView2HttpRequestHeaders, name: &str) -> Option<String> {
        let mut value = PWSTR::null();
        unsafe { headers.GetHeader(&HSTRING::from(name), &mut value) }.ok()?;
        let text = pwstr_to_string(&value);
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    struct HiddenWindow {
        hwnd: HWND,
        class: HSTRING,
    }

    impl HiddenWindow {
        fn create(size: (i32, i32)) -> Result<Self, ExtError> {
            let class = HSTRING::from("KuroseSnifferWindow");
            unsafe {
                let instance = GetModuleHandleW(None)
                    .map_err(|e| ExtError::Sniffer(format!("module handle: {e}")))?;
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance.into(),
                    lpszClassName: windows::core::PCWSTR(class.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    &class,
                    &HSTRING::from("Kurose media sniffer"),
                    WS_OVERLAPPED,
                    0,
                    0,
                    size.0,
                    size.1,
                    None,
                    None,
                    Some(instance.into()),
                    None,
                )
                .map_err(|e| ExtError::Sniffer(format!("hidden window: {e}")))?;
                let _ = ShowWindow(hwnd, SW_HIDE);
                Ok(Self { hwnd, class })
            }
        }
    }

    impl Drop for HiddenWindow {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
                let _ = UnregisterClassW(&self.class, None);
            }
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{CapturedStream, SnifferConfig};
    use crate::error::ExtError;

    pub fn capture(
        _page_url: &str,
        _referer: Option<&str>,
        _config: &SnifferConfig,
    ) -> Result<CapturedStream, ExtError> {
        Err(ExtError::Sniffer(
            "WebView2 capture is only available on Windows".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_classification() {
        assert_eq!(CapturedStream::classify("https://cdn/x/master.M3U8"), StreamKind::Hls);
        assert_eq!(CapturedStream::classify("https://cdn/x/a.mp4?sig=1"), StreamKind::Mp4);
        assert_eq!(CapturedStream::classify("https://cdn/x/a.webm"), StreamKind::Webm);
        assert_eq!(CapturedStream::classify("https://site/page"), StreamKind::Unknown);
        assert!(CapturedStream::is_media_url("https://cdn/x/master.m3u8"));
        assert!(!CapturedStream::is_media_url("https://site/page"));
    }

    #[test]
    fn insecure_urls_are_rejected_before_launching_webview() {
        let config = SnifferConfig::default();
        let error = capture_stream("http://example.com/e/1", None, &config).unwrap_err();
        assert!(error.to_string().contains("https"));
    }
}
