#![windows_subsystem = "windows"]

mod sprites;

use sprites::{Frame, Pose, Sprites, GRID};
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TICK_MS: u32 = 33;
const WM_TRAY: u32 = WM_APP + 1;
const CMD_NAP: usize = 1;
const CMD_AUTOSTART: usize = 2;
const CMD_QUIT: usize = 3;
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_NAME: &str = "DeskCat";

static TRAY_ICON: AtomicUsize = AtomicUsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run `f` on the app state. Returns None if the state is already in use,
/// which happens when Windows re-enters the window procedure mid-call.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(f)))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Walk,
    Sit,
    Groom,
    Sleep,
    Fall,
}

struct App {
    hwnd: HWND,
    memdc: HDC,
    bits: *mut u32,
    sprites: Sprites,
    scale: i32,
    size: i32,
    x: i32,
    y: i32,
    vy: f32,
    dir: i32,
    state: State,
    timer: i32,
    ticks: u32,
    heart: i32,
    nap: bool,
    pressed: bool,
    dragging: bool,
    down: POINT,
    grab: (i32, i32),
    rng: u64,
    drawn: Option<(Pose, bool, bool, i32, i32)>,
}

impl App {
    fn rand(&mut self, lo: i32, hi: i32) -> i32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        lo + (self.rng % (hi - lo + 1) as u64) as i32
    }

    fn enter(&mut self, state: State) {
        self.state = state;
        self.timer = match state {
            State::Walk => self.rand(90, 360),
            State::Sit => self.rand(60, 240),
            State::Groom => self.rand(60, 150),
            State::Sleep => self.rand(450, 1200),
            State::Fall => 0,
        };
        if state == State::Fall {
            self.vy = 0.0;
        }
        if state == State::Walk && self.rand(0, 2) == 0 {
            self.dir = -self.dir;
        }
    }

    fn next_state(&mut self) {
        let roll = self.rand(0, 99);
        let next = match self.state {
            State::Walk => {
                if roll < 70 {
                    State::Sit
                } else {
                    State::Groom
                }
            }
            State::Sit => {
                if roll < 50 {
                    State::Walk
                } else if roll < 75 {
                    State::Groom
                } else {
                    State::Sleep
                }
            }
            State::Groom => {
                if roll < 50 {
                    State::Sit
                } else {
                    State::Walk
                }
            }
            State::Sleep | State::Fall => State::Sit,
        };
        self.enter(next);
    }

    /// Usable area (screen minus taskbar) of the monitor the cat is on.
    unsafe fn work_area(&self) -> RECT {
        let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }

    unsafe fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.heart > 0 {
            self.heart -= 1;
        }
        if self.ticks % 60 == 0 {
            // Stay above windows that were made topmost after us.
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }

        if !self.pressed {
            let work = self.work_area();
            let floor = work.bottom - self.size;
            // The sprite has a few transparent columns either side.
            let margin = 3 * self.scale;
            let min_x = work.left - margin;
            let max_x = (work.right - self.size + margin).max(min_x);

            if self.state == State::Fall {
                self.vy = (self.vy + 0.6 * self.scale as f32).min(12.0 * self.scale as f32);
                self.y += self.vy as i32;
                if self.y >= floor {
                    self.y = floor;
                    self.x = self.x.clamp(min_x, max_x);
                    self.enter(State::Sit);
                }
            } else if self.y < floor {
                self.enter(State::Fall);
            } else {
                self.y = floor;
                self.x = self.x.clamp(min_x, max_x);
                if self.nap {
                    self.state = State::Sleep;
                } else {
                    self.timer -= 1;
                    if self.timer <= 0 {
                        self.next_state();
                    }
                }
                if self.state == State::Walk && self.ticks % 2 == 0 {
                    self.x += self.dir * self.scale;
                    if self.x <= min_x {
                        self.x = min_x;
                        self.dir = 1;
                    } else if self.x >= max_x {
                        self.x = max_x;
                        self.dir = -1;
                    }
                }
            }
        }
        self.render();
    }

    fn pose(&self) -> Pose {
        if self.dragging {
            return Pose::Air;
        }
        match self.state {
            State::Walk => Pose::Walk(((self.ticks / 5) % 4) as u8),
            State::Sit => Pose::Sit { blink: self.ticks % 100 < 5 },
            State::Groom => Pose::Groom(((self.ticks / 8) % 2) as u8),
            State::Sleep => Pose::Sleep(((self.ticks / 30) % 2) as u8),
            State::Fall => Pose::Air,
        }
    }

    unsafe fn render(&mut self) {
        let pose = self.pose();
        let flip = self.dir < 0;
        let heart = self.heart > 0;
        let key = (pose, flip, heart, self.x, self.y);
        if self.drawn == Some(key) {
            return;
        }
        let image_changed = match self.drawn {
            Some((p, f, h, _, _)) => (p, f, h) != (pose, flip, heart),
            None => true,
        };
        if image_changed {
            let frame = self.sprites.compose(pose, flip, heart);
            let (scale, size) = (self.scale as usize, self.size as usize);
            let out = std::slice::from_raw_parts_mut(self.bits, size * size);
            for (y, row) in out.chunks_mut(size).enumerate() {
                let src = &frame[(y / scale) * GRID..][..GRID];
                for (x, px) in row.iter_mut().enumerate() {
                    *px = src[x / scale];
                }
            }
        }
        let pos = POINT { x: self.x, y: self.y };
        let size = SIZE { cx: self.size, cy: self.size };
        let origin = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            self.hwnd,
            null_mut(),
            &pos,
            &size,
            self.memdc,
            &origin,
            0,
            &blend,
            ULW_ALPHA,
        );
        self.drawn = Some(key);
    }

    unsafe fn mouse_down(&mut self) {
        let mut cursor: POINT = zeroed();
        GetCursorPos(&mut cursor);
        self.pressed = true;
        self.dragging = false;
        self.down = cursor;
        self.grab = (cursor.x - self.x, cursor.y - self.y);
        SetCapture(self.hwnd);
    }

    unsafe fn mouse_move(&mut self) {
        if !self.pressed {
            return;
        }
        let mut cursor: POINT = zeroed();
        GetCursorPos(&mut cursor);
        let moved = (cursor.x - self.down.x).abs().max((cursor.y - self.down.y).abs());
        if !self.dragging && moved > self.scale {
            self.dragging = true;
            self.nap = false;
        }
        if self.dragging {
            self.x = cursor.x - self.grab.0;
            self.y = cursor.y - self.grab.1;
            self.render();
        }
    }

    /// `released` is true for a real button release, false if capture was lost.
    unsafe fn mouse_up(&mut self, released: bool) {
        if !self.pressed {
            return;
        }
        self.pressed = false;
        if released {
            ReleaseCapture();
        }
        if self.dragging {
            self.dragging = false;
            self.enter(State::Fall);
        } else if released {
            self.pet();
        }
        self.render();
    }

    fn pet(&mut self) {
        self.heart = 45;
        self.nap = false;
        if self.state != State::Fall {
            self.enter(State::Sit);
        }
    }

    fn toggle_nap(&mut self) {
        self.nap = !self.nap;
        if !self.nap && self.state == State::Sleep {
            self.enter(State::Sit);
        }
    }
}

// ---- start with Windows ----

unsafe fn open_run_key(access: u32) -> Option<HKEY> {
    let mut key: HKEY = null_mut();
    let path = wide(RUN_KEY);
    (RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key) == 0).then_some(key)
}

unsafe fn autostart_enabled() -> bool {
    let Some(key) = open_run_key(KEY_QUERY_VALUE) else {
        return false;
    };
    let name = wide(APP_NAME);
    let found =
        RegQueryValueExW(key, name.as_ptr(), null(), null_mut(), null_mut(), null_mut()) == 0;
    RegCloseKey(key);
    found
}

unsafe fn set_autostart(on: bool) {
    let Some(key) = open_run_key(KEY_SET_VALUE) else {
        return;
    };
    let name = wide(APP_NAME);
    if on {
        let mut path = [0u16; 1024];
        let len = GetModuleFileNameW(null_mut(), path.as_mut_ptr(), path.len() as u32) as usize;
        let mut value: Vec<u16> = Vec::with_capacity(len + 3);
        value.push(b'"' as u16);
        value.extend_from_slice(&path[..len]);
        value.push(b'"' as u16);
        value.push(0);
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr() as *const u8,
            (value.len() * 2) as u32,
        );
    } else {
        RegDeleteValueW(key, name.as_ptr());
    }
    RegCloseKey(key);
}

// ---- tray icon and menu ----

unsafe fn make_icon() -> HICON {
    let pixels = Sprites::icon();
    let mask = [0u8; 32 * 4];
    let color = CreateBitmap(32, 32, 1, 32, pixels.as_ptr() as *const c_void);
    let mono = CreateBitmap(32, 32, 1, 1, mask.as_ptr() as *const c_void);
    let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mono, hbmColor: color };
    let icon = CreateIconIndirect(&info);
    DeleteObject(color);
    DeleteObject(mono);
    icon
}

unsafe fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data
}

unsafe fn add_tray(hwnd: HWND) {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = TRAY_ICON.load(Ordering::Relaxed) as HICON;
    for (dst, src) in data.szTip.iter_mut().zip("Desk Cat".encode_utf16()) {
        *dst = src;
    }
    Shell_NotifyIconW(NIM_ADD, &data);
}

unsafe fn show_menu(hwnd: HWND) {
    let napping = with_app(|app| app.nap).unwrap_or(false);
    let autostart = autostart_enabled();
    let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };

    let menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING | check(napping), CMD_NAP, wide("Take a nap").as_ptr());
    AppendMenuW(
        menu,
        MF_STRING | check(autostart),
        CMD_AUTOSTART,
        wide("Start with Windows").as_ptr(),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, CMD_QUIT, wide("Quit").as_ptr());

    let mut cursor: POINT = zeroed();
    GetCursorPos(&mut cursor);
    // Needed so the menu closes when the user clicks elsewhere.
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        cursor.x,
        cursor.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);
    PostMessageW(hwnd, WM_NULL, 0, 0);

    match cmd as usize {
        CMD_NAP => {
            with_app(|app| app.toggle_nap());
        }
        CMD_AUTOSTART => set_autostart(!autostart),
        CMD_QUIT => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with_app(|app| app.tick());
        }
        WM_LBUTTONDOWN => {
            with_app(|app| app.mouse_down());
        }
        WM_MOUSEMOVE => {
            with_app(|app| app.mouse_move());
        }
        WM_LBUTTONUP => {
            with_app(|app| app.mouse_up(true));
        }
        WM_CAPTURECHANGED => {
            with_app(|app| app.mouse_up(false));
        }
        WM_RBUTTONUP => show_menu(hwnd),
        WM_TRAY => match lp as u32 & 0xFFFF {
            WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
            WM_LBUTTONUP => {
                with_app(|app| app.pet());
            }
            _ => {}
        },
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd));
            PostQuitMessage(0);
        }
        _ => {
            // Explorer restarted: the tray icon has to be added again.
            if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
                add_tray(hwnd);
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
    }
    0
}

unsafe fn run(sprites: Sprites) {
    CreateMutexW(null(), 0, wide("DeskCatSingleInstance").as_ptr());
    if GetLastError() == ERROR_ALREADY_EXISTS {
        return;
    }

    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let scale = ((GetDpiForSystem() as i32 * 4 + 48) / 96).max(2);
    let size = GRID as i32 * scale;

    let instance = GetModuleHandleW(null());
    let class = wide(APP_NAME);
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), IDC_HAND),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
    };
    RegisterClassW(&wc);

    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class.as_ptr(),
        wide("Desk Cat").as_ptr(),
        WS_POPUP,
        0,
        0,
        size,
        size,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return;
    }

    // 32-bit top-down bitmap the cat is drawn into.
    let screen = GetDC(null_mut());
    let memdc = CreateCompatibleDC(screen);
    ReleaseDC(null_mut(), screen);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = size;
    info.bmiHeader.biHeight = -size;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits: *mut c_void = null_mut();
    let dib = CreateDIBSection(memdc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if dib.is_null() {
        return;
    }
    SelectObject(memdc, dib);

    let mut work: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut RECT as *mut c_void, 0);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
        | 1;

    let mut app = App {
        hwnd,
        memdc,
        bits: bits as *mut u32,
        sprites,
        scale,
        size,
        x: 0,
        y: work.top - size, // drop in from the top of the screen
        vy: 0.0,
        dir: 1,
        state: State::Fall,
        timer: 0,
        ticks: 0,
        heart: 0,
        nap: false,
        pressed: false,
        dragging: false,
        down: POINT { x: 0, y: 0 },
        grab: (0, 0),
        rng: seed,
        drawn: None,
    };
    app.x = app.rand(work.left, (work.right - size).max(work.left));
    app.render();
    APP.with(|cell| *cell.borrow_mut() = Some(app));

    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    TRAY_ICON.store(make_icon() as usize, Ordering::Relaxed);
    TASKBAR_CREATED.store(
        RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        Ordering::Relaxed,
    );
    add_tray(hwnd);
    SetTimer(hwnd, 1, TICK_MS, None);

    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// Write every pose side by side to a BMP, for checking the pixel art.
fn dump(sprites: &Sprites, path: &str) -> std::io::Result<()> {
    const SCALE: usize = 4;
    let mut frames: Vec<Frame> = Vec::new();
    for i in 0..4 {
        frames.push(sprites.compose(Pose::Walk(i), false, false));
    }
    frames.push(sprites.compose(Pose::Sit { blink: false }, false, false));
    frames.push(sprites.compose(Pose::Sit { blink: true }, false, true));
    frames.push(sprites.compose(Pose::Groom(0), false, false));
    frames.push(sprites.compose(Pose::Groom(1), false, false));
    frames.push(sprites.compose(Pose::Sleep(0), false, false));
    frames.push(sprites.compose(Pose::Sleep(1), false, false));
    frames.push(sprites.compose(Pose::Walk(0), true, true));
    frames.push(sprites.compose(Pose::Sleep(0), true, false));

    let cell = GRID * SCALE;
    let (w, h) = (cell * frames.len(), cell);
    let mut out = Vec::with_capacity(54 + w * h * 3);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + w * h * 3) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for y in 0..h {
        for x in 0..w {
            let index = x / cell;
            let px = frames[index][(y / SCALE) * GRID + (x % cell) / SCALE];
            let px = if px == 0 {
                if index % 2 == 0 { 0xD8D8D8 } else { 0x2A2A2A }
            } else {
                px
            };
            out.extend_from_slice(&px.to_le_bytes()[..3]);
        }
    }
    std::fs::write(path, out)
}

fn main() {
    let sprites = Sprites::new();
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--dump" {
        let _ = dump(&sprites, &args[2]);
        return;
    }
    unsafe { run(sprites) }
}
