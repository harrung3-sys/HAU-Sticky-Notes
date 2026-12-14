#![windows_subsystem = "windows"]

mod server;

use serde::Deserialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::WindowBuilder,
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, TrayIconBuilder,
};
use windows::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::{
        GetClassNameW, GetCursorPos, GetWindow, IsIconic, IsWindowVisible, SetForegroundWindow,
        SetWindowPos, ShowWindow, GW_HWNDNEXT, GW_HWNDPREV, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    },
};
use wry::WebViewBuilder;

#[derive(Debug)]
enum UserEvent {
    IgnoreMouse(usize, bool),
    DragCursor(usize, i32, i32),
    ToastIgnoreMouse(bool),
    ToastVisible(bool),
    JumpToTask {
        note_id: String,
        block_id: String,
        todo_id: String,
    },
    RaiseMonitor(usize),
    AlwaysOnTop(bool),
    PinToDesktop(Option<usize>, bool),
    TrayNewNote,
    TrayQuit,
}

unsafe fn is_desktop_shell_window(hwnd: HWND) -> bool {
    extern "system" {
        fn FindWindowExW(
            hWndParent: isize,
            hWndChildAfter: isize,
            lpszClass: *const u16,
            lpszWindow: *const u16,
        ) -> isize;
    }
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let mut cls_buf = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut cls_buf) as usize;
    let cls = String::from_utf16_lossy(&cls_buf[..len]);
    if cls != "Progman" && cls != "WorkerW" {
        return false;
    }
    const SHELL_VIEW: [u16; 17] = [
        b'S' as u16, b'H' as u16, b'E' as u16, b'L' as u16, b'L' as u16,
        b'D' as u16, b'L' as u16, b'L' as u16, b'_' as u16, b'D' as u16,
        b'e' as u16, b'f' as u16, b'V' as u16, b'i' as u16, b'e' as u16,
        b'w' as u16, 0,
    ];
    FindWindowExW(hwnd.0 as isize, 0, SHELL_VIEW.as_ptr(), std::ptr::null()) != 0
}

unsafe fn find_desktop_shell_window() -> Option<(HWND, bool)> {
    extern "system" {
        fn FindWindowW(lpClassName: *const u16, lpWindowName: *const u16) -> isize;
        fn GetTopWindow(hWnd: isize) -> isize;
        fn GetWindowLongW(hWnd: isize, nIndex: i32) -> i32;
    }
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOPMOST: i32 = 0x0000_0008;
    const PROGMAN: [u16; 8] = [
        b'P' as u16, b'r' as u16, b'o' as u16, b'g' as u16,
        b'm' as u16, b'a' as u16, b'n' as u16, 0,
    ];
    let pm = HWND(FindWindowW(PROGMAN.as_ptr(), std::ptr::null()) as _);
    if is_desktop_shell_window(pm) {
        let topmost = (GetWindowLongW(pm.0 as isize, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0;
        return Some((pm, topmost));
    }
    let mut cur = HWND(GetTopWindow(0) as _);
    let mut steps = 0;
    while !cur.0.is_null() && steps < 2000 {
        if is_desktop_shell_window(cur) {
            let topmost = (GetWindowLongW(cur.0 as isize, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0;
            return Some((cur, topmost));
        }
        cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or(HWND(std::ptr::null_mut()));
        steps += 1;
    }
    None
}

unsafe fn is_real_visible_app_window(hwnd: HWND, own_hwnds: &[isize]) -> bool {
    extern "system" {
        fn GetWindowLongW(hWnd: isize, nIndex: i32) -> i32;
        fn DwmGetWindowAttribute(
            hwnd: isize,
            dwAttribute: u32,
            pvAttribute: *mut std::ffi::c_void,
            cbAttribute: u32,
        ) -> i32;
        fn GetWindowRect(hWnd: isize, lpRect: *mut windows::Win32::Foundation::RECT) -> i32;
    }
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOPMOST: i32 = 0x0000_0008;
    const WS_EX_NOACTIVATE: i32 = 0x0800_0000;
    const DWMWA_CLOAKED: u32 = 14;

    if hwnd.0.is_null() || own_hwnds.contains(&(hwnd.0 as isize)) {
        return false;
    }
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return false;
    }
    let ex = GetWindowLongW(hwnd.0 as isize, GWL_EXSTYLE);
    if (ex & WS_EX_TOPMOST) != 0 || (ex & WS_EX_NOACTIVATE) != 0 {
        return false;
    }
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd.0 as isize,
        DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        std::mem::size_of::<u32>() as u32,
    ) == 0
        && cloaked != 0
    {
        return false;
    }
    let mut cls_buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls_buf) as usize;
    let cls = String::from_utf16_lossy(&cls_buf[..len]);
    if matches!(
        cls.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "IME"
            | "MSCTFIME UI"
            | "Windows.UI.Core.CoreWindow"
            | "EdgeUiInputTopWndClass"
    ) {
        return false;
    }
    let mut rc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if GetWindowRect(hwnd.0 as isize, &mut rc) == 0 {
        return false;
    }
    (rc.right - rc.left) >= 80 && (rc.bottom - rc.top) >= 80
}

unsafe fn place_right_above_desktop(h: HWND, own_hwnds: &[isize]) {
    extern "system" {
        fn GetWindowLongW(hWnd: isize, nIndex: i32) -> i32;
        fn SetWindowLongPtrW(hWnd: isize, nIndex: i32, dwNewLong: isize) -> isize;
        fn GetWindowLongPtrW(hWnd: isize, nIndex: i32) -> isize;
    }
    const GWL_EXSTYLE: i32 = -20;
    const GWLP_HWNDPARENT: i32 = -8;
    const WS_EX_TOPMOST: i32 = 0x0000_0008;

    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    let Some((desk, desk_is_topmost)) = find_desktop_shell_window() else {
        return;
    };

    // Set the real Desktop shell window (containing SHELLDLL_DefView) as OWNER (not parent!).
    // Windows guarantees owned windows survive Win+D above Desktop while staying BELOW normal apps.
    let cur_owner = GetWindowLongPtrW(h.0 as isize, GWLP_HWNDPARENT);
    if cur_owner != desk.0 as isize {
        SetWindowLongPtrW(h.0 as isize, GWLP_HWNDPARENT, desk.0 as isize);
    }

    if desk_is_topmost {
        let _ = SetWindowPos(
            h,
            HWND_TOPMOST,
            0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        return;
    }

    // Strip topmost if we previously entered Win+D mode
    if (GetWindowLongW(h.0 as isize, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0 {
        let _ = SetWindowPos(
            h,
            HWND_NOTOPMOST,
            0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }

    // Walk upward from desk to find the first real visible non-topmost app window above desk
    let mut cur = GetWindow(desk, GW_HWNDPREV).unwrap_or(HWND(std::ptr::null_mut()));
    let mut target_above = HWND(std::ptr::null_mut());
    let mut steps = 0;
    while !cur.0.is_null() && steps < 2000 {
        if cur != h && is_real_visible_app_window(cur, own_hwnds) {
            target_above = cur;
            break;
        }
        cur = GetWindow(cur, GW_HWNDPREV).unwrap_or(HWND(std::ptr::null_mut()));
        steps += 1;
    }

    if !target_above.0.is_null() {
        let _ = SetWindowPos(
            h,
            target_above,
            0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    } else {
        let _ = SetWindowPos(
            h,
            HWND_TOP,
            0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

#[derive(Debug, Clone, Deserialize)]
struct HitRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Deserialize)]
#[serde(tag = "cmd")]
enum IpcMessage {
    #[serde(rename = "update-hit-rects")]
    UpdateHitRects { rects: Vec<HitRect>, modal_open: bool },
    #[serde(rename = "toggle-always-on-top")]
    ToggleAlwaysOnTop { value: bool },
    #[serde(rename = "set-dragging")]
    SetDragging { value: bool },
    #[serde(rename = "toast-state")]
    ToastState { visible: bool, rects: Vec<HitRect> },
    #[serde(rename = "focus-task", rename_all = "camelCase")]
    FocusTask {
        note_id: String,
        block_id: String,
        todo_id: String,
    },
    #[serde(rename = "raise-this-monitor")]
    RaiseThisMonitor,
}

fn resolve_data_file() -> PathBuf {
    let appdata_dir = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HAU Sticky Notes");
    let target = appdata_dir.join("notes.json");

    // Migrate existing notes.json from legacy dev folder on first run
    if !target.exists() {
        let legacy = PathBuf::from(r"c:\Users\hau\Desktop\Apps\sticky-notes-rust\data\notes.json");
        if legacy.exists() {
            let _ = std::fs::create_dir_all(&appdata_dir);
            let _ = std::fs::copy(&legacy, &target);
        }
    }
    target
}

fn ensure_desktop_shortcut_once() {
    let appdata_dir = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HAU Sticky Notes");
    let marker = appdata_dir.join(".shortcut_created");
    if marker.exists() {
        return;
    }
    let Ok(exe_path) = std::env::current_exe() else { return; };
    let Some(exe_dir) = exe_path.parent() else { return; };
    let exe_str = exe_path.to_string_lossy().replace('\'', "''");
    let dir_str = exe_dir.to_string_lossy().replace('\'', "''");
    let ico_candidate = exe_dir.join("hau_sticky_icon_v2.ico");
    let icon_loc = if ico_candidate.exists() {
        format!("{},0", ico_candidate.to_string_lossy().replace('\'', "''"))
    } else {
        format!("{},0", exe_str)
    };

    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let ps_script = format!(
            "$dt = [Environment]::GetFolderPath('Desktop'); \
             $lnk = Join-Path $dt 'HAU Sticky Notes.lnk'; \
             if (-not (Test-Path -LiteralPath $lnk)) {{ \
               $ws = New-Object -ComObject WScript.Shell; \
               $sc = $ws.CreateShortcut($lnk); \
               $sc.TargetPath = '{exe_str}'; \
               $sc.WorkingDirectory = '{dir_str}'; \
               $sc.IconLocation = '{icon_loc}'; \
               $sc.Description = 'HAU Sticky Notes'; \
               $sc.Save() \
             }}"
        );
        let res = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_script])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if let Ok(status) = res {
            if status.success() {
                let _ = std::fs::create_dir_all(&appdata_dir);
                let _ = std::fs::write(&marker, b"1");
            }
        }
    });
}

fn trim_all_app_ram() {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct PROCESSENTRY32W {
        dwSize: u32,
        cntUsage: u32,
        th32ProcessID: u32,
        th32DefaultHeapID: usize,
        th32ModuleID: u32,
        cntThreads: u32,
        th32ParentProcessID: u32,
        pcPriClassBase: i32,
        dwFlags: u32,
        szExeFile: [u16; 260],
    }

    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetCurrentProcessId() -> u32;
        fn SetProcessWorkingSetSize(hProcess: isize, dwMinimumWorkingSetSize: usize, dwMaximumWorkingSetSize: usize) -> i32;
        fn CreateToolhelp32Snapshot(dwFlags: u32, th32ProcessID: u32) -> isize;
        fn Process32FirstW(hSnapshot: isize, lppe: *mut PROCESSENTRY32W) -> i32;
        fn Process32NextW(hSnapshot: isize, lppe: *mut PROCESSENTRY32W) -> i32;
        fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: i32, dwProcessId: u32) -> isize;
        fn CloseHandle(hObject: isize) -> i32;
    }

    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        let my_pid = GetCurrentProcessId();
        let snap = CreateToolhelp32Snapshot(0x0000_0002, 0);
        if snap == -1 || snap == 0 {
            return;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut all_procs: Vec<(u32, u32)> = Vec::new();
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("msedgewebview2.exe") {
                    all_procs.push((entry.th32ProcessID, entry.th32ParentProcessID));
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);

        let mut target_pids: Vec<u32> = Vec::new();
        for &(pid, ppid) in &all_procs {
            if ppid == my_pid {
                target_pids.push(pid);
            }
        }
        for &(pid, ppid) in &all_procs {
            if target_pids.contains(&ppid) && !target_pids.contains(&pid) {
                target_pids.push(pid);
            }
        }
        for pid in target_pids {
            let h = OpenProcess(0x0500, 0, pid);
            if h != 0 {
                SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
                CloseHandle(h);
            }
        }
    }
}

fn kill_stale_instances() {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct PROCESSENTRY32W {
        dwSize: u32,
        cntUsage: u32,
        th32ProcessID: u32,
        th32DefaultHeapID: usize,
        th32ModuleID: u32,
        cntThreads: u32,
        th32ParentProcessID: u32,
        pcPriClassBase: i32,
        dwFlags: u32,
        szExeFile: [u16; 260],
    }

    extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn CreateToolhelp32Snapshot(dwFlags: u32, th32ProcessID: u32) -> isize;
        fn Process32FirstW(hSnapshot: isize, lppe: *mut PROCESSENTRY32W) -> i32;
        fn Process32NextW(hSnapshot: isize, lppe: *mut PROCESSENTRY32W) -> i32;
        fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: i32, dwProcessId: u32) -> isize;
        fn TerminateProcess(hProcess: isize, uExitCode: u32) -> i32;
        fn CloseHandle(hObject: isize) -> i32;
    }

    unsafe {
        let my_pid = GetCurrentProcessId();
        let snap = CreateToolhelp32Snapshot(0x0000_0002, 0);
        if snap == -1 || snap == 0 {
            return;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                if entry.th32ProcessID != my_pid {
                    let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                    if name.eq_ignore_ascii_case("HAU Sticky Notes.exe")
                        || name.eq_ignore_ascii_case("hau_sticky_notes.exe")
                    {
                        let h = OpenProcess(0x0001, 0, entry.th32ProcessID);
                        if h != 0 {
                            TerminateProcess(h, 1);
                            CloseHandle(h);
                        }
                    }
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
}

fn main() {
    std::env::set_var(
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "--js-flags=--max-old-space-size=48 --renderer-process-limit=1 --disable-background-networking --disable-component-update --disable-domain-reliability --disable-sync --metrics-recording-only --no-first-run --disable-extensions",
    );
    // Instant (<0.1ms) single-instance bind check: avoids Windows 2.1s closed-port TCP SYN timeout!
    let std_listener = match std::net::TcpListener::bind(("0.0.0.0", server::PORT)) {
        Ok(l) => l,
        Err(_) => {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], server::PORT));
            if let Ok(mut stream) =
                std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(200))
            {
                use std::io::Write;
                let _ = stream.write_all(
                    b"POST /api/ensure-visible HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                let _ = stream.flush();
                return;
            }
            kill_stale_instances();
            std::thread::sleep(std::time::Duration::from_millis(100));
            match std::net::TcpListener::bind(("0.0.0.0", server::PORT)) {
                Ok(l) => l,
                Err(_) => return,
            }
        }
    };

    let data_file = resolve_data_file();
    let initial_notes = server::load_notes(&data_file);
    let initial_notes_json =
        serde_json::to_string(&initial_notes).unwrap_or_else(|_| "[]".to_string());

    ensure_desktop_shortcut_once();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(8));
        trim_all_app_ram();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(120));
            trim_all_app_ram();
        }
    });
    let (activate_tx, mut activate_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("Tokio runtime failed");
        rt.block_on(server::run_server(std_listener, initial_notes, data_file, activate_tx));
    });

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let proxy_for_activate = event_loop.create_proxy();
    std::thread::spawn(move || {
        while activate_rx.blocking_recv().is_some() {
            let _ = proxy_for_activate.send_event(UserEvent::PinToDesktop(None, true));
        }
    });

    extern "system" {
        fn ScreenToClient(hWnd: isize, lpPoint: *mut POINT) -> i32;
        fn GetWindowLongW(hWnd: isize, nIndex: i32) -> i32;
    }

    let primary_pos = event_loop.primary_monitor().map(|m| m.position());
    let mut monitors: Vec<_> = event_loop.available_monitors().collect();
    if monitors.is_empty() {
        panic!("No monitors found");
    }
    monitors.sort_by_key(|m| {
        let is_primary = primary_pos.map(|p| p == m.position()).unwrap_or(false);
        if is_primary { 0 } else { 1 }
    });
    let mon_count = monitors.len();

    // Create Windows System Tray icon so user can create notes or exit cleanly anytime
    let tray_menu = Menu::new();
    let item_new = MenuItem::new("📝 Tạo Note Mới", true, None);
    let item_show = MenuItem::new("👁️ Hiện Sticky Notes", true, None);
    let item_quit = MenuItem::new("❌ Thoát HAU Sticky Notes", true, None);
    let id_new = item_new.id().clone();
    let id_show = item_show.id().clone();
    let id_quit = item_quit.id().clone();
    let _ = tray_menu.append_items(&[
        &item_new,
        &item_show,
        &PredefinedMenuItem::separator(),
        &item_quit,
    ]);

    let tray_icon = Icon::from_rgba(
        include_bytes!("../public/assets/tray_32x32.rgba").to_vec(),
        32,
        32,
    )
    .expect("Failed to build tray icon");

    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("HAU Sticky Notes")
        .with_icon(tray_icon)
        .build();

    let proxy_for_menu = event_loop.create_proxy();
    std::thread::spawn(move || {
        while let Ok(ev) = MenuEvent::receiver().recv() {
            if ev.id == id_new {
                let _ = proxy_for_menu.send_event(UserEvent::TrayNewNote);
            } else if ev.id == id_show {
                let _ = proxy_for_menu.send_event(UserEvent::PinToDesktop(None, true));
            } else if ev.id == id_quit {
                let _ = proxy_for_menu.send_event(UserEvent::TrayQuit);
            }
        }
    });

    let cache_bust = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1);

    struct MonitorOverlay {
        window: tao::window::Window,
        webview: wry::WebView,
        hwnd_raw: isize,
    }
    struct PollTarget {
        hwnd_raw: isize,
        scale_factor: f64,
        hit_rects: Arc<Mutex<Vec<HitRect>>>,
        modal_open: Arc<AtomicBool>,
        dragging: Arc<AtomicBool>,
    }

    let monitors_json: Vec<String> = monitors
        .iter()
        .enumerate()
        .map(|(idx, m)| {
            let p = m.position();
            let s = m.size();
            let sf = m.scale_factor();
            let ph = (s.height as i32 - 48).max(400);
            format!(
                "{{\"idx\":{},\"px\":{},\"py\":{},\"pw\":{},\"ph\":{},\"sf\":{}}}",
                idx, p.x, p.y, s.width, ph, sf
            )
        })
        .collect();
    let monitors_init_js = format!(
        "window.__MONITORS__ = [{}]; window.__INITIAL_NOTES__ = {};",
        monitors_json.join(","),
        initial_notes_json
    );

    let primary_mon_info = monitors.first().map(|m| {
        (m.position(), m.size(), m.scale_factor())
    });

    let mut overlays: Vec<MonitorOverlay> = Vec::with_capacity(mon_count);
    let mut poll_targets: Vec<PollTarget> = Vec::with_capacity(mon_count);

    for (mon_idx, mon) in monitors.into_iter().enumerate() {
        let sf = mon.scale_factor();
        let pos = mon.position();
        let phys_size = mon.size();
        let phys_w = phys_size.width as i32;
        let phys_h = (phys_size.height as i32 - 48).max(400);
        let size = mon.size().to_logical::<f64>(sf);
        let win = WindowBuilder::new()
            .with_title("3D Sticky Notes")
            .with_transparent(true)
            .with_decorations(false)
            .with_undecorated_shadow(false)
            .with_no_redirection_bitmap(true)
            .with_skip_taskbar(true)
            .with_minimizable(false)
            .with_position(PhysicalPosition::new(pos.x, pos.y))
            .with_inner_size(LogicalSize::new(size.width, (size.height - 48.0).max(400.0)))
            .build(&event_loop)
            .expect("Failed to create window");

        let hwnd_raw = win.hwnd() as isize;
        unsafe {
            let h = HWND(hwnd_raw as _);
            let _ = SetWindowPos(
                h,
                HWND(std::ptr::null_mut()),
                pos.x,
                pos.y,
                phys_w,
                phys_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            place_right_above_desktop(h, &[]);
        }
        let hit_rects: Arc<Mutex<Vec<HitRect>>> = Arc::new(Mutex::new(Vec::new()));
        let modal_open_flag = Arc::new(AtomicBool::new(false));
        let dragging_flag = Arc::new(AtomicBool::new(false));

        let rects_for_ipc = hit_rects.clone();
        let modal_for_ipc = modal_open_flag.clone();
        let drag_for_ipc = dragging_flag.clone();
        let proxy_for_ipc = proxy.clone();

        let wv = WebViewBuilder::new()
            .with_transparent(true)
            .with_background_color((0, 0, 0, 0))
            .with_initialization_script(&monitors_init_js)
            .with_url(&format!(
                "http://127.0.0.1:{}/desktop.html?v={}&mon={}&mcount={}",
                server::PORT, cache_bust, mon_idx, mon_count
            ))
            .with_ipc_handler(move |req| {
                if let Ok(msg) = serde_json::from_str::<IpcMessage>(req.body()) {
                    match msg {
                        IpcMessage::UpdateHitRects { rects, modal_open } => {
                            if let Ok(mut guard) = rects_for_ipc.lock() {
                                *guard = rects;
                            }
                            modal_for_ipc.store(modal_open, Ordering::Relaxed);
                        }
                        IpcMessage::ToggleAlwaysOnTop { value } => {
                            let _ = proxy_for_ipc.send_event(UserEvent::AlwaysOnTop(value));
                        }
                        IpcMessage::SetDragging { value } => {
                            drag_for_ipc.store(value, Ordering::Relaxed);
                            if value {
                                let _ = proxy_for_ipc.send_event(UserEvent::IgnoreMouse(mon_idx, false));
                            }
                        }
                        IpcMessage::RaiseThisMonitor => {
                            let _ = proxy_for_ipc.send_event(UserEvent::RaiseMonitor(mon_idx));
                        }
                        _ => {}
                    }
                }
            })
            .build(&win)
            .expect("Failed to create WebView");

        overlays.push(MonitorOverlay { window: win, webview: wv, hwnd_raw });
        poll_targets.push(PollTarget {
            hwnd_raw,
            scale_factor: sf,
            hit_rects,
            modal_open: modal_open_flag,
            dragging: dragging_flag,
        });
    }

    // Gentle bottom-right notification toast popup window (hidden & 0-hit when idle)
    let (p_pos, p_size, p_sf) = primary_mon_info.unwrap_or((
        PhysicalPosition::new(0, 0),
        tao::dpi::PhysicalSize::new(1920, 1080),
        1.0,
    ));
    let toast_w_phys = (352.0 * p_sf).round() as i32;
    let toast_h_phys = (310.0 * p_sf).round() as i32;
    let taskbar_phys = (50.0 * p_sf).round() as i32;
    let toast_x = p_pos.x + (p_size.width as i32) - toast_w_phys - (6.0 * p_sf).round() as i32;
    let toast_y = p_pos.y + (p_size.height as i32) - taskbar_phys - toast_h_phys;

    let toast_window = WindowBuilder::new()
        .with_title("HAU Sticky Notes Toast")
        .with_visible(false)
        .with_transparent(true)
        .with_decorations(false)
        .with_undecorated_shadow(false)
        .with_no_redirection_bitmap(true)
        .with_skip_taskbar(true)
        .with_minimizable(false)
        .with_always_on_top(true)
        .with_position(PhysicalPosition::new(toast_x, toast_y))
        .with_inner_size(LogicalSize::new(352.0, 310.0))
        .build(&event_loop)
        .expect("Failed to create toast window");

    let toast_hwnd_raw = toast_window.hwnd() as isize;
    unsafe {
        let th = HWND(toast_hwnd_raw as _);
        let _ = SetWindowPos(
            th,
            HWND_TOPMOST,
            toast_x,
            toast_y,
            toast_w_phys,
            toast_h_phys,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(th, SW_HIDE);
    }

    let toast_rects: Arc<Mutex<Vec<HitRect>>> = Arc::new(Mutex::new(Vec::new()));
    let toast_vis_flag = Arc::new(AtomicBool::new(false));
    let toast_rects_ipc = toast_rects.clone();
    let toast_vis_ipc = toast_vis_flag.clone();
    let proxy_for_toast = proxy.clone();

    let _toast_webview = WebViewBuilder::new()
        .with_transparent(true)
        .with_background_color((0, 0, 0, 0))
        .with_initialization_script(&monitors_init_js)
        .with_url(&format!(
            "http://127.0.0.1:{}/toast.html?v={}",
            server::PORT, cache_bust
        ))
        .with_ipc_handler(move |req| {
            if let Ok(msg) = serde_json::from_str::<IpcMessage>(req.body()) {
                match msg {
                    IpcMessage::ToastState { visible, rects } => {
                        if let Ok(mut guard) = toast_rects_ipc.lock() {
                            *guard = rects;
                        }
                        toast_vis_ipc.store(visible, Ordering::Relaxed);
                        let _ = proxy_for_toast.send_event(UserEvent::ToastVisible(visible));
                    }
                    IpcMessage::FocusTask {
                        note_id,
                        block_id,
                        todo_id,
                    } => {
                        let _ = proxy_for_toast.send_event(UserEvent::JumpToTask {
                            note_id,
                            block_id,
                            todo_id,
                        });
                    }
                    _ => {}
                }
            }
        })
        .build(&toast_window)
        .expect("Failed to create toast WebView");

    let all_overlay_hwnds: Vec<isize> = poll_targets.iter().map(|t| t.hwnd_raw).collect();

    let proxy_for_poll = event_loop.create_proxy();
    std::thread::spawn(move || {
        extern "system" {
            fn GetForegroundWindow() -> isize;
        }
        let mut last_ignore = vec![false; poll_targets.len()];
        let mut in_win_d = vec![false; poll_targets.len()];
        let mut last_drag_pt: Option<(i32, i32)> = None;
        let mut tick: u32 = 0;
        loop {
            let any_dragging = poll_targets.iter().any(|t| t.dragging.load(Ordering::Relaxed));
            std::thread::sleep(std::time::Duration::from_millis(if any_dragging { 10 } else { 16 }));
            tick = tick.wrapping_add(1);
            let mut pt = POINT { x: 0, y: 0 };
            let has_pt = unsafe { GetCursorPos(&mut pt).is_ok() };
            if !any_dragging {
                last_drag_pt = None;
            } else if has_pt && last_drag_pt != Some((pt.x, pt.y)) {
                last_drag_pt = Some((pt.x, pt.y));
                for (idx, target) in poll_targets.iter().enumerate() {
                    if target.dragging.load(Ordering::Relaxed) {
                        let _ = proxy_for_poll.send_event(UserEvent::DragCursor(idx, pt.x, pt.y));
                    }
                }
            }

            let fg_hwnd = unsafe { GetForegroundWindow() };

            for (idx, target) in poll_targets.iter().enumerate() {
                unsafe {
                    let h = HWND(target.hwnd_raw as _);
                    if IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() {
                        let _ = proxy_for_poll.send_event(UserEvent::PinToDesktop(Some(idx), false));
                    } else if tick % 4 == 0 {
                        const GWL_EXSTYLE: i32 = -20;
                        const WS_EX_TOPMOST: i32 = 0x0000_0008;

                        let mut real_desktop_above = false;
                        let mut real_desktop_topmost = false;
                        let mut prev = GetWindow(h, GW_HWNDPREV).unwrap_or(HWND(std::ptr::null_mut()));
                        let mut steps = 0;
                        while !prev.0.is_null() && steps < 1500 {
                            if is_desktop_shell_window(prev) {
                                real_desktop_above = true;
                                let ex = GetWindowLongW(prev.0 as isize, GWL_EXSTYLE);
                                real_desktop_topmost = (ex & WS_EX_TOPMOST) != 0;
                                break;
                            }
                            prev = GetWindow(prev, GW_HWNDPREV).unwrap_or(HWND(std::ptr::null_mut()));
                            steps += 1;
                        }

                        if real_desktop_above {
                            in_win_d[idx] = real_desktop_topmost;
                            let _ = proxy_for_poll.send_event(UserEvent::PinToDesktop(Some(idx), false));
                        } else if in_win_d[idx] {
                            let still_topmost = find_desktop_shell_window()
                                .map(|(_, tm)| tm)
                                .unwrap_or(false);
                            if !still_topmost {
                                in_win_d[idx] = false;
                                let _ = proxy_for_poll.send_event(UserEvent::PinToDesktop(Some(idx), false));
                            }
                        } else if fg_hwnd != target.hwnd_raw
                            && !target.dragging.load(Ordering::Relaxed)
                            && !target.modal_open.load(Ordering::Relaxed)
                        {
                            // Check if any visible normal app window is sitting BELOW our note overlay
                            let mut next = GetWindow(h, GW_HWNDNEXT).unwrap_or(HWND(std::ptr::null_mut()));
                            let mut app_below = false;
                            let mut nsteps = 0;
                            while !next.0.is_null() && nsteps < 120 {
                                if is_desktop_shell_window(next) {
                                    break;
                                }
                                if is_real_visible_app_window(next, &all_overlay_hwnds) {
                                    app_below = true;
                                    break;
                                }
                                next = GetWindow(next, GW_HWNDNEXT).unwrap_or(HWND(std::ptr::null_mut()));
                                nsteps += 1;
                            }
                            if app_below {
                                let _ = proxy_for_poll.send_event(UserEvent::PinToDesktop(Some(idx), false));
                            }
                        }
                    }
                }

                if target.modal_open.load(Ordering::Relaxed) || target.dragging.load(Ordering::Relaxed) {
                    if last_ignore[idx] {
                        last_ignore[idx] = false;
                        let _ = proxy_for_poll.send_event(UserEvent::IgnoreMouse(idx, false));
                    }
                    continue;
                }
                if !has_pt {
                    continue;
                }
                let mut local_pt = pt;
                let ok = unsafe { ScreenToClient(target.hwnd_raw, &mut local_pt) != 0 };
                if !ok {
                    continue;
                }
                let lx = (local_pt.x as f64) / target.scale_factor;
                let ly = (local_pt.y as f64) / target.scale_factor;
                let over_interactive = target
                    .hit_rects
                    .lock()
                    .map(|rects| {
                        rects
                            .iter()
                            .any(|r| lx >= r.x && lx <= r.x + r.w && ly >= r.y && ly <= r.y + r.h)
                    })
                    .unwrap_or(true);

                let should_ignore = !over_interactive;
                if should_ignore != last_ignore[idx] {
                    last_ignore[idx] = should_ignore;
                    let _ = proxy_for_poll.send_event(UserEvent::IgnoreMouse(idx, should_ignore));
                }
            }
        }
    });

    let mut user_always_on_top = false;
    let mut suppress_sink_until = std::time::Instant::now();

    let all_overlay_hwnds_ev: Vec<isize> = overlays.iter().map(|o| o.hwnd_raw).collect();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::IgnoreMouse(idx, ignore)) => {
                if let Some(ov) = overlays.get(idx) {
                    let _ = ov.window.set_ignore_cursor_events(ignore);
                }
            }
            Event::UserEvent(UserEvent::DragCursor(idx, px, py)) => {
                if let Some(ov) = overlays.get(idx) {
                    let _ = ov.webview.evaluate_script(&format!(
                        "window.__onNativeDragMove&&window.__onNativeDragMove({},{})",
                        px, py
                    ));
                }
            }
            Event::UserEvent(UserEvent::ToastIgnoreMouse(ignore)) => {
                let _ = toast_window.set_ignore_cursor_events(ignore);
            }
            Event::UserEvent(UserEvent::ToastVisible(vis)) => {
                unsafe {
                    extern "system" {
                        fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> isize;
                        fn CombineRgn(dst: isize, src1: isize, src2: isize, mode: i32) -> i32;
                        fn DeleteObject(obj: isize) -> i32;
                        fn SetWindowRgn(hwnd: isize, rgn: isize, redraw: i32) -> i32;
                    }
                    let th = HWND(toast_hwnd_raw as _);
                    if vis {
                        if let Ok(rs) = toast_rects.lock() {
                            if !rs.is_empty() {
                                const RGN_OR: i32 = 2;
                                let total = CreateRectRgn(0, 0, 0, 0);
                                for r in rs.iter() {
                                    let x1 = ((r.x - 10.0).max(0.0) * p_sf).round() as i32;
                                    let y1 = ((r.y - 10.0).max(0.0) * p_sf).round() as i32;
                                    let x2 = ((r.x + r.w + 10.0) * p_sf).round() as i32;
                                    let y2 = ((r.y + r.h + 10.0) * p_sf).round() as i32;
                                    let part = CreateRectRgn(x1, y1, x2, y2);
                                    CombineRgn(total, total, part, RGN_OR);
                                    DeleteObject(part);
                                }
                                SetWindowRgn(toast_hwnd_raw, total, 1);
                            }
                        }
                        let _ = ShowWindow(th, SW_SHOWNOACTIVATE);
                        let _ = SetWindowPos(
                            th,
                            HWND_TOPMOST,
                            0, 0, 0, 0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    } else {
                        let _ = ShowWindow(th, SW_HIDE);
                    }
                }
            }
            Event::UserEvent(UserEvent::JumpToTask {
                note_id,
                block_id,
                todo_id,
            }) => {
                suppress_sink_until =
                    std::time::Instant::now() + std::time::Duration::from_millis(900);
                let js = format!(
                    "window.__prepareJumpToTask && window.__prepareJumpToTask({},{},{});",
                    serde_json::to_string(&note_id).unwrap_or_else(|_| "\"\"".into()),
                    serde_json::to_string(&block_id).unwrap_or_else(|_| "\"\"".into()),
                    serde_json::to_string(&todo_id).unwrap_or_else(|_| "\"\"".into()),
                );
                for ov in &overlays {
                    let _ = ov.webview.evaluate_script(&js);
                }
            }
            Event::UserEvent(UserEvent::RaiseMonitor(idx)) => {
                suppress_sink_until =
                    std::time::Instant::now() + std::time::Duration::from_millis(900);
                if let Some(ov) = overlays.get(idx) {
                    let _ = ov.window.set_ignore_cursor_events(false);
                    unsafe {
                        let h = HWND(ov.hwnd_raw as _);
                        let _ = ShowWindow(h, SW_SHOW);
                        let _ = SetWindowPos(
                            h,
                            HWND_TOP,
                            0, 0, 0, 0,
                            SWP_NOMOVE | SWP_NOSIZE,
                        );
                        let _ = SetForegroundWindow(h);
                    }
                }
            }
            Event::UserEvent(UserEvent::AlwaysOnTop(flag)) => {
                user_always_on_top = flag;
                for ov in &overlays {
                    ov.window.set_always_on_top(flag);
                    if !flag {
                        unsafe {
                            place_right_above_desktop(HWND(ov.hwnd_raw as _), &all_overlay_hwnds_ev);
                        }
                    }
                }
            }
            Event::UserEvent(UserEvent::PinToDesktop(target_idx, check_health)) => {
                let range: Vec<usize> = match target_idx {
                    Some(i) => vec![i],
                    None => (0..overlays.len()).collect(),
                };
                for i in range {
                    if let Some(ov) = overlays.get(i) {
                        if check_health {
                            let _ = ov.webview.evaluate_script(
                                "if (!window.HAU_NOTES_SHARED) { window.location.reload(); } else if (window.syncDesktopHitRects) { window.syncDesktopHitRects(); }",
                            );
                        }
                        if !user_always_on_top {
                            unsafe {
                                place_right_above_desktop(HWND(ov.hwnd_raw as _), &all_overlay_hwnds_ev);
                            }
                        }
                    }
                }
            }
            Event::UserEvent(UserEvent::TrayNewNote) => {
                if let Some(ov) = overlays.first() {
                    let _ = ov.webview.evaluate_script("window.createNote && window.createNote();");
                }
                let _ = proxy.send_event(UserEvent::PinToDesktop(Some(0), false));
            }
            Event::UserEvent(UserEvent::TrayQuit) => {
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Focused(false),
                ..
            } => {
                for ov in &overlays {
                    if ov.window.id() == window_id {
                        if std::time::Instant::now() >= suppress_sink_until {
                            let _ = ov.webview.evaluate_script("window.clearSelection && window.clearSelection();");
                            if !user_always_on_top {
                                unsafe {
                                    place_right_above_desktop(HWND(ov.hwnd_raw as _), &all_overlay_hwnds_ev);
                                }
                            }
                        }
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
