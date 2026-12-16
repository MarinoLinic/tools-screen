#[cfg(windows)]
mod imp {
    use crate::platform;
    use anyhow::{Result, bail};
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        ptr,
        sync::atomic::{AtomicBool, AtomicU32, Ordering},
        thread,
        time::Duration,
    };
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT,
            POINT, WPARAM,
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Input::KeyboardAndMouse::{MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_SNAPSHOT},
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, IDI_APPLICATION,
                IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadIconW, LoadImageW, MF_SEPARATOR,
                MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
                RegisterWindowMessageW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
                TrackPopupMenu, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HOTKEY,
                WM_LBUTTONUP, WM_RBUTTONUP, WM_USER, WNDCLASSW,
            },
        },
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TRAY_MUTEX_NAME: &str = "Local\\ShutterpaneTraySingleton";
    const CLASS_NAME: &str = "ShutterpaneTrayWindowClass";
    const WINDOW_TITLE: &str = "Shutterpane Tray";

    const ID_HOTKEY_CAPTURE: i32 = 1;
    const ID_HOTKEY_FULL: i32 = 2;
    const WM_APP_TRAY: u32 = WM_USER + 1;
    const TRAY_ICON_ID: u32 = 1;

    const CMD_CAPTURE: usize = 1001;
    const CMD_FULL: usize = 1002;
    const CMD_RECORD: usize = 1003;
    const CMD_HUB: usize = 1004;
    const CMD_EXIT: usize = 1005;

    static HOTKEY_ACTIVE: AtomicBool = AtomicBool::new(false);
    static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    struct MutexGuard(HANDLE);
    impl Drop for MutexGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn spawn_self(args: &[&str]) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
    }

    fn launch_capture(preselect_primary: bool, record_area: bool) {
        if platform::is_window_visible_by_title("Shutterpane Capture") {
            let _ = platform::show_window_by_title("Shutterpane Capture");
            return;
        }
        let mut args = vec!["--capture"];
        if preselect_primary {
            args.push("--full");
        }
        if record_area {
            args.push("--record-area");
        }
        spawn_self(&args);
    }

    fn open_hub() {
        if !platform::show_window_by_title("Shutterpane") {
            spawn_self(&[]);
        }
    }

    unsafe fn load_tray_icon(hinst: *mut core::ffi::c_void) -> HICON {
        unsafe {
            let handle = LoadImageW(
                hinst,
                1usize as *const u16,
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            );
            if !handle.is_null() {
                return handle as HICON;
            }
            LoadIconW(ptr::null_mut(), IDI_APPLICATION)
        }
    }

    fn build_notify_icon_data(hwnd: HWND, hicon: HICON, with_tip: bool) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: core::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | if with_tip { NIF_TIP } else { 0 },
            uCallbackMessage: WM_APP_TRAY,
            hIcon: hicon,
            ..Default::default()
        };
        if with_tip {
            let tip = if HOTKEY_ACTIVE.load(Ordering::Relaxed) {
                "Shutterpane — Press Print Screen to capture"
            } else {
                "Shutterpane (Print Screen already in use)"
            };
            let encoded: Vec<u16> = tip.encode_utf16().collect();
            let max_len = nid.szTip.len().saturating_sub(1);
            let n = encoded.len().min(max_len);
            nid.szTip[..n].copy_from_slice(&encoded[..n]);
            nid.szTip[n] = 0;
        }
        nid
    }

    unsafe fn add_tray_icon(hwnd: HWND) {
        unsafe {
            let hinst = GetModuleHandleW(ptr::null());
            let hicon = load_tray_icon(hinst);
            let nid = build_notify_icon_data(hwnd, hicon, true);
            Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    unsafe fn remove_tray_icon(hwnd: HWND) {
        unsafe {
            let nid = build_notify_icon_data(hwnd, ptr::null_mut(), false);
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    unsafe fn show_tray_menu(hwnd: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let capture = wide("Capture Area\tPrint Screen");
            let full = wide("Full Screen\tShift+Print Screen");
            let record = wide("Select Area && Record");
            let hub = wide("Open Shutterpane Hub");
            let exit = wide("Exit Shutterpane");

            AppendMenuW(menu, MF_STRING, CMD_CAPTURE, capture.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_FULL, full.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_RECORD, record.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(menu, MF_STRING, CMD_HUB, hub.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(menu, MF_STRING, CMD_EXIT, exit.as_ptr());

            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                hwnd,
                ptr::null(),
            );
            PostMessageW(hwnd, 0, 0, 0);
            DestroyMenu(menu);
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            let taskbar_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if taskbar_msg != 0 && msg == taskbar_msg {
                add_tray_icon(hwnd);
                return 0;
            }
            match msg {
                WM_HOTKEY => {
                    match wparam as i32 {
                        ID_HOTKEY_CAPTURE => launch_capture(false, false),
                        ID_HOTKEY_FULL => launch_capture(true, false),
                        _ => {}
                    }
                    0
                }
                WM_APP_TRAY => {
                    let event = lparam as u32;
                    if event == WM_LBUTTONUP {
                        launch_capture(false, false);
                    } else if event == WM_RBUTTONUP {
                        show_tray_menu(hwnd);
                    }
                    0
                }
                WM_COMMAND => {
                    match wparam & 0xFFFF {
                        CMD_CAPTURE => launch_capture(false, false),
                        CMD_FULL => launch_capture(true, false),
                        CMD_RECORD => launch_capture(false, true),
                        CMD_HUB => open_hub(),
                        CMD_EXIT => {
                            DestroyWindow(hwnd);
                        }
                        _ => {}
                    }
                    0
                }
                WM_CLOSE => {
                    DestroyWindow(hwnd);
                    0
                }
                WM_DESTROY => {
                    UnregisterHotKey(hwnd, ID_HOTKEY_CAPTURE);
                    UnregisterHotKey(hwnd, ID_HOTKEY_FULL);
                    remove_tray_icon(hwnd);
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }

    pub fn run_tray() -> Result<()> {
        let mutex_name = wide(TRAY_MUTEX_NAME);
        let mutex = unsafe { CreateMutexW(ptr::null(), 0, mutex_name.as_ptr()) };
        if mutex.is_null() {
            bail!("Could not create Shutterpane tray instance lock.");
        }
        let _mutex_guard = MutexGuard(mutex);
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Ok(());
        }

        let hinst = unsafe { GetModuleHandleW(ptr::null()) };
        let class_w = wide(CLASS_NAME);
        let title_w = wide(WINDOW_TITLE);
        let taskbar_w = wide("TaskbarCreated");
        TASKBAR_CREATED_MSG.store(
            unsafe { RegisterWindowMessageW(taskbar_w.as_ptr()) },
            Ordering::Relaxed,
        );

        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinst,
            lpszClassName: class_w.as_ptr(),
            ..unsafe { core::mem::zeroed() }
        };
        if unsafe { RegisterClassW(&wc) } == 0 {
            bail!("Failed to register Shutterpane tray window class.");
        }

        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_w.as_ptr(),
                title_w.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                hinst,
                ptr::null(),
            )
        };
        anyhow::ensure!(!hwnd.is_null(), "Failed to create Shutterpane tray window.");

        let mut registered =
            unsafe { RegisterHotKey(hwnd, ID_HOTKEY_CAPTURE, MOD_NOREPEAT, VK_SNAPSHOT as u32) }
                != 0;
        if !registered {
            thread::sleep(Duration::from_millis(500));
            registered = unsafe {
                RegisterHotKey(hwnd, ID_HOTKEY_CAPTURE, MOD_NOREPEAT, VK_SNAPSHOT as u32)
            } != 0;
        }
        unsafe {
            RegisterHotKey(
                hwnd,
                ID_HOTKEY_FULL,
                MOD_NOREPEAT | MOD_SHIFT,
                VK_SNAPSHOT as u32,
            );
        }
        HOTKEY_ACTIVE.store(registered, Ordering::Relaxed);

        unsafe { add_tray_icon(hwnd) };

        let mut msg: MSG = unsafe { core::mem::zeroed() };
        loop {
            let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
            if status <= 0 {
                break;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use anyhow::{Result, bail};

    pub fn run_tray() -> Result<()> {
        bail!("System tray mode is currently supported on Windows.")
    }
}

pub use imp::run_tray;
