#![windows_subsystem = "windows"]

mod sprites;

use sprites::{Coat, Frame, Pose, Sprites, GRID};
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

/// Distance between the two cats' windows, in sprite pixels, while one licks
/// the other and while they play-fight. Chosen so their heads just touch.
const GAP_LICK: i32 = 18;
const GAP_FIGHT: i32 = 24;
/// Height of a pounce at each tick of the jump.
const POUNCE: [i32; 8] = [1, 3, 4, 5, 5, 4, 3, 1];
/// Chasing, in sprite pixels: how far the fleeing cat runs each tick, how
/// close the chaser must get before the other cat bolts, and how close
/// counts as a catch.
const CHASE_SPEED: i32 = 3;
const CHASE_FLEE: i32 = 56;
const CHASE_CATCH: i32 = 20;

/// The first cat's window owns the timer, the tray icon and the menu.
static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);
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
    /// Busy with the other cat; `App::update_social` drives the cat.
    Social,
}

struct Cat {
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
    heart: i32,
    pressed: bool,
    dragging: bool,
    down: POINT,
    grab: (i32, i32),
    rng: u64,
    // Only used in State::Social: the pose to show, and how far the sprite
    // is drawn above the floor and ahead of its position, in sprite pixels.
    pose: Pose,
    lift: i32,
    lunge: i32,
    drawn: Option<(Pose, bool, bool, i32, i32)>,
}

impl Cat {
    fn rand(&mut self, lo: i32, hi: i32) -> i32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        lo + (self.rng % (hi - lo + 1) as u64) as i32
    }

    fn enter(&mut self, state: State) {
        self.state = state;
        self.lift = 0;
        self.lunge = 0;
        self.timer = match state {
            State::Walk => self.rand(90, 360),
            State::Sit => self.rand(60, 240),
            State::Groom => self.rand(60, 150),
            State::Sleep => self.rand(450, 1200),
            State::Fall | State::Social => 0,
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
            State::Sleep | State::Fall | State::Social => State::Sit,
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

    /// (floor y, leftmost x, rightmost x) for the cat's window.
    unsafe fn bounds(&self) -> (i32, i32, i32) {
        let work = self.work_area();
        // The sprite has a few transparent columns either side.
        let margin = 3 * self.scale;
        let min_x = work.left - margin;
        let max_x = (work.right - self.size + margin).max(min_x);
        (work.bottom - self.size, min_x, max_x)
    }

    unsafe fn update(&mut self, ticks: u32, nap: bool) {
        if self.heart > 0 {
            self.heart -= 1;
        }
        if self.pressed {
            return;
        }
        let (floor, min_x, max_x) = self.bounds();

        if self.state == State::Fall {
            self.vy = (self.vy + 0.6 * self.scale as f32).min(12.0 * self.scale as f32);
            self.y += self.vy as i32;
            if self.y >= floor {
                self.y = floor;
                self.x = self.x.clamp(min_x, max_x);
                self.enter(State::Sit);
            }
            return;
        }
        if self.y < floor {
            self.enter(State::Fall);
            return;
        }
        self.y = floor;
        self.x = self.x.clamp(min_x, max_x);
        if self.state == State::Social {
            return;
        }

        if nap {
            self.state = State::Sleep;
        } else {
            self.timer -= 1;
            if self.timer <= 0 {
                self.next_state();
            }
        }
        if self.state == State::Walk && ticks % 2 == 0 {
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

    fn pose(&self, ticks: u32) -> Pose {
        if self.dragging {
            return Pose::Air;
        }
        match self.state {
            State::Walk => Pose::Walk(((ticks / 5) % 4) as u8),
            State::Sit => Pose::Sit { blink: ticks % 100 < 5 },
            State::Groom => Pose::Groom(((ticks / 8) % 2) as u8),
            State::Sleep => Pose::Sleep(((ticks / 30) % 2) as u8),
            State::Fall => Pose::Air,
            State::Social => self.pose,
        }
    }

    unsafe fn render(&mut self, ticks: u32) {
        let pose = self.pose(ticks);
        let flip = self.dir < 0;
        let heart = self.heart > 0;
        let x = self.x + self.dir * self.lunge * self.scale;
        let y = self.y - self.lift * self.scale;
        let key = (pose, flip, heart, x, y);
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
            for (row_y, row) in out.chunks_mut(size).enumerate() {
                let src = &frame[(row_y / scale) * GRID..][..GRID];
                for (col_x, px) in row.iter_mut().enumerate() {
                    *px = src[col_x / scale];
                }
            }
        }
        let pos = POINT { x, y };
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

    unsafe fn raise(&self) {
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
        }
        if self.dragging {
            self.x = cursor.x - self.grab.0;
            self.y = cursor.y - self.grab.1;
        }
    }

    /// `released` is true for a real button release, false if capture was
    /// lost. Returns true if this was a click (a pet) and not a drag.
    unsafe fn mouse_up(&mut self, released: bool) -> bool {
        if !self.pressed {
            return false;
        }
        self.pressed = false;
        if released {
            ReleaseCapture();
        }
        if self.dragging {
            self.dragging = false;
            self.enter(State::Fall);
            return false;
        }
        released
    }

    fn pet(&mut self) {
        self.heart = 45;
        if self.state != State::Fall {
            self.enter(State::Sit);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Lick,
    Fight,
    Chase,
}

/// What the two cats are doing together.
#[derive(Clone, Copy)]
enum Social {
    None,
    /// Trotting to their places, `targets[i]` being cat i's destination.
    Meet { kind: Kind, targets: [i32; 2], timeout: i32 },
    /// `groomer` licks the other cat's head; they may swap roles afterwards.
    Lick { groomer: usize, timer: i32, swaps: i32 },
    /// Taking turns to pounce and swat. `t` counts ticks since the start.
    Fight { timer: i32, t: u32 },
    /// `chaser` runs after the other cat. They swap roles whenever one is
    /// caught or cornered, and the new chaser hops for `pause` ticks first.
    /// Once `timer` runs out, the next catch ends the game.
    Chase { chaser: usize, timer: i32, pause: usize },
}

struct App {
    cats: [Cat; 2],
    ticks: u32,
    nap: bool,
    /// Set by `--demo`: always do this, with barely a break in between.
    demo: Option<Kind>,
    social: Social,
    /// Ticks until the cats next seek each other out.
    cooldown: i32,
    /// Which cat's window is drawn over the other.
    top: usize,
}

impl App {
    fn index(&self, hwnd: HWND) -> Option<usize> {
        self.cats.iter().position(|cat| cat.hwnd == hwnd)
    }

    unsafe fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks % 60 == 0 {
            // Stay above windows that were made topmost after us.
            self.cats[1 - self.top].raise();
            self.cats[self.top].raise();
        }
        for cat in &mut self.cats {
            cat.update(self.ticks, self.nap);
        }
        self.update_social();
        self.render();
    }

    unsafe fn render(&mut self) {
        for cat in &mut self.cats {
            cat.render(self.ticks);
        }
    }

    /// Stop whatever the cats are doing together. With `scatter` they walk
    /// off in opposite directions; otherwise they sit down where they are.
    fn end_social(&mut self, scatter: bool) {
        let left = if self.cats[0].x <= self.cats[1].x { 0 } else { 1 };
        for (i, cat) in self.cats.iter_mut().enumerate() {
            if cat.state != State::Social {
                continue;
            }
            if scatter {
                cat.enter(State::Walk);
                cat.dir = if i == left { -1 } else { 1 };
            } else {
                cat.enter(State::Sit);
            }
        }
        self.social = Social::None;
        self.cooldown = if self.demo.is_some() { 60 } else { self.cats[0].rand(600, 1500) };
    }

    unsafe fn update_social(&mut self) {
        let active = !matches!(self.social, Social::None);
        if active && self.cats.iter().any(|cat| cat.state != State::Social || cat.pressed) {
            // One of them was picked up, petted or fell.
            self.end_social(false);
            return;
        }
        let scale = self.cats[0].scale;

        match self.social {
            Social::None => {
                self.cooldown -= 1;
                if self.cooldown > 0 {
                    return;
                }
                let free = |cat: &Cat| {
                    !cat.pressed && matches!(cat.state, State::Walk | State::Sit | State::Groom)
                };
                let (a, b) = (self.cats[0].work_area(), self.cats[1].work_area());
                let same_floor = a.left == b.left && a.right == b.right && a.bottom == b.bottom;
                if self.nap || !same_floor || !self.cats.iter().all(free) {
                    self.cooldown = 90;
                    return;
                }
                let kind = self.demo.unwrap_or(match self.cats[0].rand(0, 2) {
                    0 => Kind::Lick,
                    1 => Kind::Fight,
                    _ => Kind::Chase,
                });
                for cat in &mut self.cats {
                    cat.enter(State::Social);
                    cat.pose = Pose::Walk(1);
                }
                if kind == Kind::Chase {
                    // No need to meet first: the chaser just comes running.
                    let chaser = self.cats[0].rand(0, 1) as usize;
                    let timer = self.cats[0].rand(300, 540);
                    self.social = Social::Chase { chaser, timer, pause: 0 };
                    return;
                }
                let gap = scale * if kind == Kind::Lick { GAP_LICK } else { GAP_FIGHT };
                let left = if self.cats[0].x <= self.cats[1].x { 0 } else { 1 };
                let (_, min_x, max_x) = self.cats[0].bounds();
                let middle = (self.cats[0].x + self.cats[1].x) / 2;
                let left_target = (middle - gap / 2).clamp(min_x, (max_x - gap).max(min_x));
                let mut targets = [0; 2];
                targets[left] = left_target;
                targets[1 - left] = left_target + gap;
                self.social = Social::Meet { kind, targets, timeout: 900 };
            }

            Social::Chase { chaser, timer, pause } => {
                let runner = 1 - chaser;
                let (_, min_x, max_x) = self.cats[0].bounds();
                let offset = self.cats[runner].x - self.cats[chaser].x;
                let gap = offset.abs();
                // Direction from the chaser to the runner.
                let toward = if offset != 0 { offset.signum() } else { self.cats[chaser].dir };
                // Gallop: legs stretched out and off the ground, then gathered.
                let (run_pose, run_lift) =
                    if (self.ticks / 3) % 2 == 0 { (Pose::Walk(0), 1) } else { (Pose::Walk(2), 0) };

                let cat = &mut self.cats[chaser];
                cat.dir = toward;
                if pause > 0 {
                    // Startled hop, which gives the other cat a head start.
                    cat.pose = Pose::Air;
                    cat.lift = POUNCE[POUNCE.len() - pause];
                } else {
                    // A touch faster than the runner, so it catches up.
                    let step = CHASE_SPEED + (self.ticks % 4 == 0) as i32;
                    cat.x = (cat.x + toward * step * scale).clamp(min_x, max_x);
                    cat.pose = run_pose;
                    cat.lift = run_lift;
                }

                let cat = &mut self.cats[runner];
                let mut swap = pause == 0 && gap <= CHASE_CATCH * scale; // caught
                if gap < CHASE_FLEE * scale {
                    cat.dir = toward;
                    cat.x += toward * CHASE_SPEED * scale;
                    cat.pose = run_pose;
                    cat.lift = run_lift;
                    if cat.x <= min_x || cat.x >= max_x {
                        cat.x = cat.x.clamp(min_x, max_x);
                        swap = true; // cornered at the edge of the screen
                    }
                } else {
                    // Not worried yet: watch the chaser come.
                    cat.dir = -toward;
                    cat.lift = 0;
                    cat.pose = if gap > 2 * CHASE_FLEE * scale {
                        Pose::Sit { blink: self.ticks % 100 < 5 }
                    } else {
                        Pose::Walk(1)
                    };
                }

                if swap && timer <= 0 || timer < -900 {
                    self.end_social(false);
                } else if swap {
                    let pause = POUNCE.len();
                    self.social = Social::Chase { chaser: runner, timer: timer - 1, pause };
                } else {
                    let pause = pause.saturating_sub(1);
                    self.social = Social::Chase { chaser, timer: timer - 1, pause };
                }
            }

            Social::Meet { kind, targets, timeout } => {
                let mut arrived = true;
                for i in 0..2 {
                    let (target, other) = (targets[i], targets[1 - i]);
                    let cat = &mut self.cats[i];
                    let distance = target - cat.x;
                    if distance.abs() <= scale {
                        cat.x = target;
                        cat.dir = if other > target { 1 } else { -1 };
                        cat.pose = Pose::Walk(1);
                    } else {
                        cat.dir = distance.signum();
                        cat.x += cat.dir * scale;
                        cat.pose = Pose::Walk(((self.ticks / 3) % 4) as u8);
                        arrived = false;
                    }
                }
                if !arrived {
                    if timeout <= 0 {
                        self.end_social(false);
                    } else {
                        self.social = Social::Meet { kind, targets, timeout: timeout - 1 };
                    }
                } else if kind == Kind::Lick {
                    let groomer = self.cats[0].rand(0, 1) as usize;
                    self.start_lick(groomer, 1);
                } else {
                    let timer = self.cats[0].rand(180, 360);
                    self.social = Social::Fight { timer, t: 0 };
                }
            }

            Social::Lick { groomer, timer, swaps } => {
                let other = 1 - groomer;
                let facing = if self.cats[groomer].x < self.cats[other].x { 1 } else { -1 };
                let frame = ((self.ticks / 6) % 2) as u8;

                let cat = &mut self.cats[groomer];
                cat.dir = facing;
                cat.pose = Pose::Lick(frame);
                cat.lunge = (frame == 0) as i32;

                // The sitting sprite's tail is on its right, so facing the
                // same way as the groomer keeps the tail out from between them.
                let cat = &mut self.cats[other];
                cat.dir = facing;
                cat.pose = Pose::Sit { blink: true };
                if timer % 90 == 45 {
                    cat.heart = 30;
                }

                if timer > 0 {
                    self.social = Social::Lick { groomer, timer: timer - 1, swaps };
                } else if swaps > 0 && self.cats[0].rand(0, 99) < 60 {
                    self.start_lick(other, swaps - 1);
                } else {
                    self.end_social(false);
                }
            }

            Social::Fight { timer, t } => {
                let left = if self.cats[0].x <= self.cats[1].x { 0 } else { 1 };
                for i in 0..2 {
                    let cat = &mut self.cats[i];
                    cat.dir = if i == left { 1 } else { -1 };
                    // The second cat is half a cycle behind, so they take turns.
                    let phase = ((t + i as u32 * 12) % 24) as usize;
                    (cat.pose, cat.lift, cat.lunge) = match phase {
                        0..=7 => (Pose::Air, POUNCE[phase], 2),
                        8..=15 => (Pose::Swat((phase as u8 / 2) % 2), 0, 1),
                        _ => (Pose::Walk(1), 0, -1),
                    };
                }
                if timer > 0 {
                    self.social = Social::Fight { timer: timer - 1, t: t + 1 };
                } else {
                    self.end_social(true);
                }
            }
        }
    }

    unsafe fn start_lick(&mut self, groomer: usize, swaps: i32) {
        // The groomer is drawn on top so its tongue shows on the other's head.
        self.top = groomer;
        self.cats[groomer].raise();
        self.cats[1 - groomer].lunge = 0;
        let timer = self.cats[0].rand(150, 300);
        self.social = Social::Lick { groomer, timer, swaps };
    }

    fn pet(&mut self, i: usize) {
        self.nap = false;
        self.cats[i].pet();
    }

    fn toggle_nap(&mut self) {
        self.nap = !self.nap;
        if self.nap {
            self.end_social(false);
        } else {
            for cat in &mut self.cats {
                if cat.state == State::Sleep {
                    cat.enter(State::Sit);
                }
            }
        }
    }

    unsafe fn mouse_down(&mut self, i: usize) {
        self.cats[i].mouse_down();
    }

    unsafe fn mouse_move(&mut self, i: usize) {
        self.cats[i].mouse_move();
        if self.cats[i].dragging {
            self.nap = false;
            self.cats[i].render(self.ticks);
        }
    }

    unsafe fn mouse_up(&mut self, i: usize, released: bool) {
        if self.cats[i].mouse_up(released) {
            self.pet(i);
        }
        self.cats[i].render(self.ticks);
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

fn main_hwnd() -> HWND {
    MAIN_HWND.load(Ordering::Relaxed) as HWND
}

unsafe fn tray_data() -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = main_hwnd();
    data.uID = 1;
    data
}

unsafe fn add_tray() {
    let mut data = tray_data();
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = TRAY_ICON.load(Ordering::Relaxed) as HICON;
    for (dst, src) in data.szTip.iter_mut().zip("Desk Cat".encode_utf16()) {
        *dst = src;
    }
    Shell_NotifyIconW(NIM_ADD, &data);
}

unsafe fn show_menu() {
    let hwnd = main_hwnd();
    let napping = with_app(|app| app.nap).unwrap_or(false);
    let autostart = autostart_enabled();
    let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };

    let menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING | check(napping), CMD_NAP, wide("Nap time").as_ptr());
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
    // Run a mouse handler on whichever cat this window belongs to.
    let on_cat = |f: unsafe fn(&mut App, usize)| {
        with_app(|app| {
            if let Some(i) = app.index(hwnd) {
                f(app, i);
            }
        });
    };
    match msg {
        WM_TIMER => {
            with_app(|app| app.tick());
        }
        WM_LBUTTONDOWN => on_cat(|app, i| app.mouse_down(i)),
        WM_MOUSEMOVE => on_cat(|app, i| app.mouse_move(i)),
        WM_LBUTTONUP => on_cat(|app, i| app.mouse_up(i, true)),
        WM_CAPTURECHANGED => on_cat(|app, i| app.mouse_up(i, false)),
        WM_RBUTTONUP => show_menu(),
        WM_TRAY => match lp as u32 & 0xFFFF {
            WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(),
            WM_LBUTTONUP => {
                with_app(|app| {
                    app.pet(0);
                    app.pet(1);
                });
            }
            _ => {}
        },
        WM_DESTROY => {
            // Either window closing ends the app; the other goes with it.
            KillTimer(main_hwnd(), 1);
            Shell_NotifyIconW(NIM_DELETE, &tray_data());
            PostQuitMessage(0);
        }
        _ => {
            // Explorer restarted: the tray icon has to be added again.
            if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
                add_tray();
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
    }
    0
}

/// Create one cat: its window and the bitmap it is drawn into.
unsafe fn make_cat(
    class: &[u16],
    coat: Coat,
    scale: i32,
    work: &RECT,
    drop_height: i32,
    seed: u64,
) -> Option<Cat> {
    let size = GRID as i32 * scale;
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
        GetModuleHandleW(null()),
        null(),
    );
    if hwnd.is_null() {
        return None;
    }

    // 32-bit top-down bitmap.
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
        return None;
    }
    SelectObject(memdc, dib);

    let mut cat = Cat {
        hwnd,
        memdc,
        bits: bits as *mut u32,
        sprites: Sprites::new(coat),
        scale,
        size,
        x: 0,
        y: work.top - drop_height * size, // drop in from above the screen
        vy: 0.0,
        dir: 1,
        state: State::Fall,
        timer: 0,
        heart: 0,
        pressed: false,
        dragging: false,
        down: POINT { x: 0, y: 0 },
        grab: (0, 0),
        rng: seed | 1,
        pose: Pose::Air,
        lift: 0,
        lunge: 0,
        drawn: None,
    };
    cat.x = cat.rand(work.left, (work.right - size).max(work.left));
    Some(cat)
}

unsafe fn run(demo: Option<Kind>) {
    CreateMutexW(null(), 0, wide("DeskCatSingleInstance").as_ptr());
    if GetLastError() == ERROR_ALREADY_EXISTS {
        return;
    }

    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let scale = ((GetDpiForSystem() as i32 * 4 + 48) / 96).max(2);

    let class = wide(APP_NAME);
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: GetModuleHandleW(null()),
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), IDC_HAND),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
    };
    RegisterClassW(&wc);

    let mut work: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut RECT as *mut c_void, 0);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);

    let Some(ginger) = make_cat(&class, Coat::Ginger, scale, &work, 1, seed) else {
        return;
    };
    let Some(black) = make_cat(&class, Coat::Black, scale, &work, 4, seed.rotate_left(29)) else {
        return;
    };
    MAIN_HWND.store(ginger.hwnd as usize, Ordering::Relaxed);

    let mut app = App {
        cats: [ginger, black],
        ticks: 0,
        nap: false,
        demo,
        social: Social::None,
        cooldown: 0,
        top: 0,
    };
    // The first get-together comes sooner than later ones.
    app.cooldown = if demo.is_some() { 90 } else { app.cats[0].rand(300, 600) };
    app.render();
    for cat in &app.cats {
        ShowWindow(cat.hwnd, SW_SHOWNOACTIVATE);
    }
    APP.with(|cell| *cell.borrow_mut() = Some(app));

    TRAY_ICON.store(make_icon() as usize, Ordering::Relaxed);
    TASKBAR_CREATED.store(
        RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        Ordering::Relaxed,
    );
    add_tray();
    SetTimer(main_hwnd(), 1, TICK_MS, None);

    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// Write every pose of both cats to a BMP, for checking the pixel art.
/// The last cells show the two cats overlapped as they are when licking
/// and play-fighting.
fn dump(path: &str) -> std::io::Result<()> {
    const SCALE: usize = 4;
    let cats = [Sprites::new(Coat::Ginger), Sprites::new(Coat::Black)];
    let mut rows: Vec<Vec<Frame>> = Vec::new();
    for (i, sprites) in cats.iter().enumerate() {
        let mut frames = Vec::new();
        for f in 0..4 {
            frames.push(sprites.compose(Pose::Walk(f), false, false));
        }
        frames.push(sprites.compose(Pose::Sit { blink: false }, false, false));
        frames.push(sprites.compose(Pose::Sit { blink: true }, false, true));
        frames.push(sprites.compose(Pose::Groom(0), false, false));
        frames.push(sprites.compose(Pose::Groom(1), false, false));
        frames.push(sprites.compose(Pose::Sleep(0), false, false));
        frames.push(sprites.compose(Pose::Sleep(1), true, false));
        frames.push(sprites.compose(Pose::Lick(0), false, false));
        frames.push(sprites.compose(Pose::Swat(0), false, false));

        // Staged scenes: this cat on the left, the other on the right.
        let other = &cats[1 - i];
        let scene = |a: Frame, b: Frame, gap: usize| {
            let mut out = [0u32; GRID * GRID];
            for y in 0..GRID {
                for x in 0..GRID {
                    // Shift both left so the pair is roughly centred.
                    let shift = gap / 2;
                    let from_b = (x + shift).checked_sub(gap).filter(|bx| *bx < GRID);
                    let pa = if x + shift < GRID { a[y * GRID + x + shift] } else { 0 };
                    let pb = from_b.map_or(0, |bx| b[y * GRID + bx]);
                    out[y * GRID + x] = if pa != 0 { pa } else { pb };
                }
            }
            out
        };
        frames.push(scene(
            sprites.compose(Pose::Lick(0), false, false),
            other.compose(Pose::Sit { blink: true }, false, true),
            GAP_LICK as usize,
        ));
        frames.push(scene(
            sprites.compose(Pose::Swat(0), false, false),
            other.compose(Pose::Walk(1), true, false),
            GAP_FIGHT as usize,
        ));
        rows.push(frames);
    }

    let cell = GRID * SCALE;
    let (w, h) = (cell * rows[0].len(), cell * rows.len());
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
            let (col, row) = (x / cell, y / cell);
            let px = rows[row][col][((y % cell) / SCALE) * GRID + (x % cell) / SCALE];
            let px = if px == 0 {
                if (col + row) % 2 == 0 { 0xD8D8D8 } else { 0x2A2A2A }
            } else {
                px
            };
            out.extend_from_slice(&px.to_le_bytes()[..3]);
        }
    }
    std::fs::write(path, out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let option = args.get(1).map(String::as_str);
    let value = args.get(2).map(String::as_str);
    if let (Some("--dump"), Some(path)) = (option, value) {
        let _ = dump(path);
        return;
    }
    // `--demo lick|fight|chase` makes the cats do that over and over.
    let demo = match (option, value) {
        (Some("--demo"), Some("lick")) => Some(Kind::Lick),
        (Some("--demo"), Some("fight")) => Some(Kind::Fight),
        (Some("--demo"), Some("chase")) => Some(Kind::Chase),
        _ => None,
    };
    unsafe { run(demo) }
}
