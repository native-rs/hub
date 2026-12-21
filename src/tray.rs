//! One optional notification-area icon for the whole of native., owned by Hub and off by default.
//! While it is on, closing the Hub window hides it and Hub keeps running behind the icon.
use crate::Command;
use native_bridge::tray::{TrayConfig, TrayIcon};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
        mpsc::SyncSender,
    },
};
use windows_sys::{
    Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
    w,
};

const CALLBACK: u32 = WM_APP + 1;
const STOP: u32 = WM_APP + 2;
const LEAVE: u32 = WM_APP + 3;
const CLASS: *const u16 = w!("native.hub.tray");
const OPEN: usize = 1;
const QUIT: usize = 2;
const FIRST_APP: usize = 100;

static ON: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);
/// The icon is really there: without it a hidden window could not be brought back.
static SHOWN: AtomicBool = AtomicBool::new(false);
static OWNER: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);
static RESTARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static APPS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static SEND: Mutex<Option<SyncSender<Command>>> = Mutex::new(None);
thread_local! {
    static ICON: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
}

/// Whether closing the window should hide it instead of ending Hub.
pub fn keeps_running() -> bool {
    SHOWN.load(Ordering::Relaxed) && !QUITTING.load(Ordering::Relaxed)
}

/// Ends Hub even while the icon is on (the menu's "Выход", and Hub updating itself).
pub fn quit(main: isize) {
    QUITTING.store(true, Ordering::Relaxed);
    unsafe { PostMessageW(main as HWND, WM_CLOSE, 0, 0) };
}

/// Installed applications offered in the icon's menu, as (id, name).
pub fn apps(list: Vec<(String, String)>) {
    *APPS.lock().unwrap() = list;
}

pub fn hide(main: isize) {
    unsafe { ShowWindow(main as HWND, SW_HIDE) };
}

fn show(main: isize) {
    let main = main as HWND;
    unsafe {
        ShowWindow(
            main,
            if IsIconic(main) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(main);
    }
}

/// Removes the icon now; called as Hub ends so that no dead icon is left behind.
pub fn remove() {
    let owner = OWNER.swap(0, Ordering::AcqRel);
    if owner != 0 {
        unsafe { SendMessageW(owner as HWND, STOP, 0, 0) };
    }
}

/// Run from the uninstaller's helper process: a Hub hidden behind its icon has no window to close,
/// so it is asked to end and given a moment to release its executable.
pub fn end_hidden_hub() {
    let own = own_path();
    for _ in 0..30 {
        let owner = unsafe { FindWindowW(CLASS, own.as_ptr()) };
        if owner.is_null() {
            return;
        }
        unsafe { PostMessageW(owner, LEAVE, 0, 0) };
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

pub fn set(on: bool, main: isize, send: &SyncSender<Command>) {
    if ON.swap(on, Ordering::AcqRel) == on {
        return;
    }
    if !on {
        // A window hidden behind the icon would be unreachable without it.
        show(main);
        remove();
        return;
    }
    MAIN.store(main, Ordering::Relaxed);
    *SEND.lock().unwrap() = Some(send.clone());
    std::thread::spawn(|| unsafe {
        let class = CLASS;
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class;
        RegisterClassW(&wc);
        // A hidden top-level window, not a message-only one: the menu needs a window that can take the
        // foreground, and `TaskbarCreated` is broadcast to top-level windows only.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            own_path().as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            ON.store(false, Ordering::Release);
            return;
        }
        RESTARTED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        add(hwnd);
        OWNER.store(hwnd as isize, Ordering::Release);
        if !ON.load(Ordering::Acquire) {
            // Turned off again before the window existed.
            remove();
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    });
}

fn add(hwnd: HWND) {
    let icon = unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            std::ptr::without_provenance::<u16>(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            // Shared: Windows owns the handle, so adding the icon again leaks nothing.
            LR_SHARED,
        )
    };
    let config = TrayConfig {
        id: 1,
        tooltip: "native.".into(),
        callback_message: CALLBACK,
        icon_handle: Some(icon as isize),
    };
    ICON.with(|i| {
        let mut slot = i.borrow_mut();
        *slot = None;
        *slot = TrayIcon::create(hwnd as isize, &config).ok();
        SHOWN.store(slot.is_some(), Ordering::Relaxed);
    });
}

/// The icon's window is titled with its executable, so that removing one copy of Hub (stable or
/// Preview) does not end the other one.
fn own_path() -> Vec<u16> {
    wide(
        &std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn menu(hwnd: HWND) {
    let apps = APPS.lock().unwrap().clone();
    let main = MAIN.load(Ordering::Relaxed);
    let choice = unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, OPEN, w!("Открыть Hub"));
        if !apps.is_empty() {
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        for (i, (_, name)) in apps.iter().enumerate() {
            AppendMenuW(menu, MF_STRING, FIRST_APP + i, wide(name).as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, QUIT, w!("Выход"));
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        // Without the foreground the menu would stay open after a click elsewhere.
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            at.x,
            at.y,
            0,
            hwnd,
            null(),
        ) as usize;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        choice
    };
    match choice {
        OPEN => show(main),
        QUIT => quit(main),
        n if n >= FIRST_APP => {
            if let (Some((id, _)), Some(send)) =
                (apps.get(n - FIRST_APP), SEND.lock().unwrap().as_ref())
            {
                let _ = send.try_send(Command::Open { id: id.clone() });
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, id: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match id {
        CALLBACK => match lparam as u32 {
            WM_LBUTTONUP => show(MAIN.load(Ordering::Relaxed)),
            WM_RBUTTONUP => menu(hwnd),
            _ => {}
        },
        LEAVE => quit(MAIN.load(Ordering::Relaxed)),
        STOP => {
            ICON.with(|i| *i.borrow_mut() = None);
            SHOWN.store(false, Ordering::Relaxed);
            unsafe {
                DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
        }
        // Explorer restarted and forgot every icon.
        n if n != 0 && n == RESTARTED.load(Ordering::Relaxed) => add(hwnd),
        _ => return unsafe { DefWindowProcW(hwnd, id, wparam, lparam) },
    }
    0
}
