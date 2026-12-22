use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};

use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CoTaskMemPWSTR, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, WebMessageReceivedEventHandler,
};
use windows::core::{w, Interface, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, EnumWindows, GetClientRect,
    GetForegroundWindow, GetGUIThreadInfo, GetWindow, GetWindowThreadProcessId, IsChild, IsIconic,
    IsWindow, IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW, SetWindowPos,
    TranslateMessage, GUITHREADINFO, GW_OWNER, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
    SWP_NOACTIVATE, SWP_NOREDRAW, SWP_NOZORDER, WINDOW_EX_STYLE, WM_QUIT, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
};

/// 논리 좌표(1920×1080 캔버스) 기준 패널 위치.
#[derive(Clone, Copy, PartialEq)]
pub struct Placement {
    pub pane: (f32, f32, f32, f32),
    pub canvas: (f32, f32, f32, f32),
}

#[derive(Clone, Copy)]
struct Request {
    placement: Placement,
    open: bool,
}

const PAGE: &str = concat!(
    include_str!("../../web/header.html"),
    "<style>",
    include_str!("../../web/editor.css"),
    "</style>",
    include_str!("../../web/body.html"),
    "<script>",
    include_str!("../../web/editor.js"),
    "</script></body></html>"
);

pub struct Panel {
    desired: Arc<Mutex<Option<Request>>>,
    outbox: Arc<Mutex<Vec<String>>>,
    ready: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<Result<(), String>>>,
}

impl Panel {
    pub fn start(
        window: usize,
        placement: Placement,
        inbox: mpsc::SyncSender<Value>,
    ) -> std::io::Result<Self> {
        let desired = Arc::new(Mutex::new(Some(Request {
            placement,
            open: false,
        })));
        let outbox = Arc::new(Mutex::new(Vec::new()));
        let ready = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (desired_thread, outbox_thread, ready_thread, stop_thread) =
            (desired.clone(), outbox.clone(), ready.clone(), stop.clone());
        let worker = std::thread::Builder::new()
            .name("tfm2-playoff-web".into())
            .spawn(move || {
                run(
                    window,
                    desired_thread,
                    outbox_thread,
                    ready_thread,
                    stop_thread,
                    inbox,
                )
                .map_err(|error| error.to_string())
            })?;
        Ok(Self {
            desired,
            outbox,
            ready,
            stop,
            worker: Some(worker),
        })
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Relaxed) && !self.is_finished()
    }

    pub fn is_finished(&self) -> bool {
        self.worker
            .as_ref()
            .is_none_or(std::thread::JoinHandle::is_finished)
    }

    pub fn failure(&mut self) -> Option<String> {
        if !self.is_finished() {
            return None;
        }
        match self.worker.take()?.join() {
            Ok(result) => result.err(),
            Err(_) => Some("WebView2 worker panicked".into()),
        }
    }

    pub fn place(&self, placement: Option<Placement>, open: bool) {
        *self.desired.lock().unwrap_or_else(|e| e.into_inner()) =
            placement.map(|placement| Request { placement, open });
    }

    pub fn send(&self, message: Value) {
        let mut outbox = self.outbox.lock().unwrap_or_else(|e| e.into_inner());
        // A complete snapshot supersedes the previous one while the window renders.
        outbox.clear();
        outbox.push(message.to_string());
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

struct ComApartment;
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct WebController(ICoreWebView2Controller);
impl Drop for WebController {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Close() };
    }
}

struct PanelWindow(HWND);
impl Drop for PanelWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn run(
    window: usize,
    desired: Arc<Mutex<Option<Request>>>,
    outbox: Arc<Mutex<Vec<String>>>,
    ready: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    inbox: mpsc::SyncSender<Value>,
) -> Result<(), Box<dyn std::error::Error>> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = ComApartment;
    let hwnd = HWND(window as *mut _);
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?;
    let profile = HSTRING::from(
        PathBuf::from(local)
            .join("TFM2PlayoffEditor/WebView2")
            .as_os_str(),
    );
    let (env_tx, env_rx) = mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &profile, None, &handler)
                .map_err(Into::into)
        }),
        Box::new(move |status, env| {
            let _ = env_tx.send(status.map(|_| env));
            Ok(())
        }),
    )?;
    let env = env_rx.recv()??.ok_or("WebView2 환경 없음")?;
    // 페이지가 준비될 때까지 게임 클라이언트 영역 밖에 둔다(게임 화면을 지우지 않게).
    let host = PanelWindow(unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | WS_VISIBLE,
            -1,
            -1,
            1,
            1,
            Some(hwnd),
            None,
            None,
            None,
        )?
    });
    let host_hwnd = host.0;
    let (ctl_tx, ctl_rx) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env.CreateCoreWebView2Controller(host_hwnd, &handler)
                .map_err(Into::into)
        }),
        Box::new(move |status, controller| {
            let _ = ctl_tx.send(status.map(|_| controller));
            Ok(())
        }),
    )?;
    let controller = WebController(ctl_rx.recv()??.ok_or("WebView2 컨트롤러 없음")?);
    let controller_ref = &controller.0;
    let web = unsafe { controller_ref.CoreWebView2()? };
    configure(&web, inbox)?;
    let page_ready = Rc::new(Cell::new(None));
    let navigation_status = Rc::new(Cell::new(0));
    let status = navigation_status.clone();
    let navigation = page_ready.clone();
    unsafe {
        if let Ok(controller2) = controller_ref.cast::<ICoreWebView2Controller2>() {
            controller2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 22,
                G: 23,
                B: 33,
            })?;
        }
        web.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut success = false.into();
                    args.IsSuccess(&mut success)?;
                    navigation.set(Some(success.as_bool()));
                    let mut detail = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                    args.WebErrorStatus(&mut detail)?;
                    status.set(detail.0);
                }
                Ok(())
            })),
            &mut 0,
        )?;
        controller_ref.SetIsVisible(true)?;
        web.NavigateToString(&HSTRING::from(PAGE))?;
    }
    let mut viewport = (1, 1);
    let mut host_bounds = (-1, -1, 1, 1);
    let mut previous_position = None;
    let mut was_shown = false;
    let mut msg = MSG::default();
    while !stop.load(Relaxed) && unsafe { IsWindow(Some(hwnd)).as_bool() } {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        match page_ready.get() {
            Some(false) => {
                return Err(format!(
                    "WebView2 page failed to load (status {})",
                    navigation_status.get()
                )
                .into())
            }
            Some(true) => ready.store(true, Relaxed),
            _ => {}
        }
        if page_ready.get() == Some(true) {
            let pending: Vec<String> =
                std::mem::take(&mut *outbox.lock().unwrap_or_else(|e| e.into_inner()));
            for m in pending {
                let _ = unsafe { web.PostWebMessageAsJson(&HSTRING::from(m)) };
            }
        }
        let request = *desired.lock().unwrap_or_else(|e| e.into_inner());
        let bounds = request.and_then(|request| pixel_bounds(hwnd, request.placement));
        let (width, height) = bounds
            .map(|r| (r.right - r.left, r.bottom - r.top))
            .unwrap_or(viewport);
        if (width, height) != viewport {
            unsafe {
                controller_ref.SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                })?
            };
            viewport = (width, height);
        }
        let shown =
            bounds.filter(|_| request.is_some_and(|r| r.open) && page_ready.get() == Some(true));
        let (x, y) = shown.map_or((-width, -height), |r| (r.left, r.top));
        if (x, y, width, height) != host_bounds {
            if shown.is_none() && previous_position.is_some() {
                restore_game_focus(hwnd, host_hwnd);
            }
            unsafe {
                SetWindowPos(
                    host_hwnd,
                    None,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOZORDER,
                )?
            };
            host_bounds = (x, y, width, height);
        }
        if shown.is_some() && !was_shown {
            let _ =
                unsafe { controller_ref.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
        was_shown = shown.is_some();
        if shown.is_some() {
            let mut position = POINT::default();
            if unsafe { ClientToScreen(host_hwnd, &mut position).as_bool() }
                && previous_position != Some(position)
            {
                unsafe { controller_ref.NotifyParentWindowPositionChanged()? };
                previous_position = Some(position);
            }
        } else {
            previous_position = None;
        }
        unsafe {
            MsgWaitForMultipleObjectsEx(None, 25, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    Ok(())
}

fn restore_game_focus(game: HWND, host: HWND) {
    unsafe {
        if GetForegroundWindow() != game {
            return;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut info).is_ok()
            && (info.hwndFocus == host || IsChild(host, info.hwndFocus).as_bool())
        {
            let _ = SetFocus(Some(game));
        }
    }
}

fn pixel_bounds(window: HWND, placement: Placement) -> Option<RECT> {
    let mut client = RECT::default();
    if unsafe { IsIconic(window).as_bool() || GetClientRect(window, &mut client).is_err() }
        || client.right <= 0
        || client.bottom <= 0
    {
        return None;
    }
    let (cx, cy, cw, ch) = placement.canvas;
    let (x, y, w, h) = placement.pane;
    let px = |logical: f32| (((logical - cx) / cw) * client.right as f32).round() as i32;
    let py = |logical: f32| (((logical - cy) / ch) * client.bottom as f32).round() as i32;
    let rect = RECT {
        left: px(x).clamp(0, client.right),
        top: py(y).clamp(0, client.bottom),
        right: px(x + w).clamp(0, client.right),
        bottom: py(y + h).clamp(0, client.bottom),
    };
    (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}

fn configure(web: &ICoreWebView2, inbox: mpsc::SyncSender<Value>) -> windows::core::Result<()> {
    unsafe {
        let settings = web.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        let initial_page = Cell::new(false);
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = CoTaskMemPWSTR::from(uri).to_string();
                    // NavigateToString starts a data: navigation and its document
                    // reports about:blank to the message event. Block subsequent navigation.
                    let embedded = uri.starts_with("data:text/html") && !initial_page.replace(true);
                    if uri != "about:blank" && !embedded {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut 0,
        )?;
        web.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut source = PWSTR::null();
                args.Source(&mut source)?;
                if CoTaskMemPWSTR::from(source).to_string() != "about:blank" {
                    return Ok(());
                }
                let mut message = PWSTR::null();
                args.WebMessageAsJson(&mut message)?;
                let message = CoTaskMemPWSTR::from(message).to_string();
                if message.len() <= 16_384 {
                    if let Ok(value) = serde_json::from_str(&message) {
                        let _ = inbox.try_send(value);
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    Ok(())
}

pub fn game_window() -> Option<usize> {
    struct Best {
        pid: u32,
        hwnd: usize,
        area: i64,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let best = unsafe { &mut *(lp.0 as *mut Best) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != best.pid || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return BOOL(1);
        }
        if unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|o| !o.is_invalid()) {
            return BOOL(1);
        }
        let mut r = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut r) }.is_ok() {
            let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
            if area > best.area {
                best.area = area;
                best.hwnd = hwnd.0 as usize;
            }
        }
        BOOL(1)
    }
    let mut best = Best {
        pid: unsafe { GetCurrentProcessId() },
        hwnd: 0,
        area: 0,
    };
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut best as *mut Best as isize)) };
    (best.hwnd != 0 && best.area >= 640 * 360).then_some(best.hwnd)
}
