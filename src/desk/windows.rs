use super::{Drag, Event, Id};
use crate::Result;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, SelectObject,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext},
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        WindowsAndMessaging::*,
    },
};

#[derive(Default)]
struct Shared {
    ids: HashMap<isize, Id>,
    events: VecDeque<Event>,
    drag: Option<Drag>,
}

thread_local! {
    static SHARED: RefCell<Shared> = RefCell::default();
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn pointer() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` is a valid place to write one POINT.
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

fn corner(w: HWND) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `r` is a valid place to write one RECT.
    unsafe { GetWindowRect(w, &mut r) };
    (r.left, r.top)
}

fn say(e: Event) {
    SHARED.with_borrow_mut(|s| s.events.push_back(e));
}

unsafe extern "system" fn message(w: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    let id = SHARED.with_borrow(|s| s.ids.get(&(w as isize)).copied());
    let (x, y) = ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32);
    // No borrow of SHARED may be alive while a window function runs: it can call back here.
    match (m, id) {
        (WM_LBUTTONDOWN, Some(id)) => {
            let drag = Drag {
                id,
                from: pointer(),
                corner: corner(w),
                moving: false,
            };
            SHARED.with_borrow_mut(|s| s.drag = Some(drag));
            // SAFETY: `w` is the window that got this message.
            unsafe { SetCapture(w) };
        }
        (WM_MOUSEMOVE, Some(_)) => {
            let (px, py) = pointer();
            if let Some((x, y)) = SHARED.with_borrow_mut(|s| s.drag.as_mut().and_then(|d| d.to(px, py))) {
                // SAFETY: as above.
                unsafe { SetWindowPos(w, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
            }
        }
        (WM_LBUTTONUP, Some(_)) => {
            if let Some(d) = SHARED.with_borrow_mut(|s| s.drag.take()) {
                let (cx, cy) = corner(w);
                say(if d.moving { Event::Moved(d.id, cx, cy) } else { Event::Click(d.id, x, y) });
            }
            // SAFETY: takes nothing.
            unsafe { ReleaseCapture() };
        }
        (WM_CAPTURECHANGED, _) => SHARED.with_borrow_mut(|s| s.drag = None),
        (WM_RBUTTONUP, Some(id)) => say(Event::Menu(id, x, y)),
        // Stay under the other windows, whatever happens.
        (WM_WINDOWPOSCHANGING, _) => {
            // SAFETY: for this message Windows passes a valid WINDOWPOS.
            let p = unsafe { &mut *(l as *mut WINDOWPOS) };
            p.hwndInsertAfter = HWND_BOTTOM;
            p.flags &= !SWP_NOZORDER;
        }
        (WM_MOUSEACTIVATE, _) => return MA_NOACTIVATE as LRESULT,
        (WM_ENDSESSION, _) if a != 0 => say(Event::Quit),
        (WM_CLOSE, _) => say(Event::Quit),
        // SAFETY: passes the same message on.
        _ => return unsafe { DefWindowProcW(w, m, a, l) },
    }
    0
}

pub struct Desk {
    windows: HashMap<Id, HWND>,
    next: Id,
}

impl Desk {
    pub fn open() -> Result<Desk> {
        // SAFETY: `class` and the name it points to live through the call.
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let name = wide("cubbyhole");
            let mut class: WNDCLASSW = std::mem::zeroed();
            class.lpfnWndProc = Some(message);
            class.hInstance = GetModuleHandleW(null());
            class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            class.lpszClassName = name.as_ptr();
            if RegisterClassW(&class) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        Ok(Desk {
            windows: HashMap::new(),
            next: 1,
        })
    }

    /// How many real points one point of a widget takes.
    pub fn scale(&self) -> f32 {
        // SAFETY: takes nothing.
        unsafe { GetDpiForSystem() as f32 / 96.0 }
    }

    /// The part of the main screen that no taskbar covers: x, y, width, height.
    pub fn room(&self) -> [i32; 4] {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: SPI_GETWORKAREA writes one RECT.
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
        [r.left, r.top, r.right - r.left, r.bottom - r.top]
    }

    pub fn add(&mut self, title: &str, x: i32, y: i32) -> Result<Id> {
        let (class, title) = (wide("cubbyhole"), wide(title));
        // SAFETY: both strings end in zero and live through the call.
        let w = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                x,
                y,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if w.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let id = self.next;
        self.next += 1;
        self.windows.insert(id, w);
        SHARED.with_borrow_mut(|s| s.ids.insert(w as isize, id));
        Ok(id)
    }

    /// Shows a picture, which also gives the window its size.
    pub fn show(&mut self, id: Id, p: &Pixmap) -> Result<()> {
        let Some(&w) = self.windows.get(&id) else { return Ok(()) };
        let (wide, high) = (p.width() as i32, p.height() as i32);
        // SAFETY: the section is as large as the picture (4 bytes a point), and every
        // object made here is put back or deleted before the end.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide,
                biHeight: -high,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = null_mut();
            let map = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if map.is_null() || bits.is_null() {
                DeleteDC(dc);
                return Err("Windows gave no memory for the picture".into());
            }
            let to = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (wide * high) as usize);
            for (to, c) in to.iter_mut().zip(p.pixels()) {
                *to = [c.blue(), c.green(), c.red(), c.alpha()];
            }
            let old = SelectObject(dc, map);
            let size = SIZE { cx: wide, cy: high };
            let zero = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let done = UpdateLayeredWindow(w, null_mut(), null(), &size, dc, &zero, 0, &blend, ULW_ALPHA);
            let error = std::io::Error::last_os_error();
            SelectObject(dc, old);
            DeleteObject(map);
            DeleteDC(dc);
            if done == 0 {
                return Err(error.into());
            }
            ShowWindow(w, SW_SHOWNOACTIVATE);
        }
        Ok(())
    }

    pub fn remove(&mut self, id: Id) {
        if let Some(w) = self.windows.remove(&id) {
            SHARED.with_borrow_mut(|s| s.ids.remove(&(w as isize)));
            // SAFETY: this thread made the window.
            unsafe { DestroyWindow(w) };
        }
    }

    /// Sleeps until something happens or the time is up.
    pub fn wait(&mut self, most: Duration) -> Result<Option<Event>> {
        let end = Instant::now() + most;
        loop {
            // SAFETY: `m` is a valid place to write one MSG.
            unsafe {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if m.message == WM_QUIT {
                        return Ok(Some(Event::Quit));
                    }
                    DispatchMessageW(&m);
                }
            }
            if let Some(e) = SHARED.with_borrow_mut(|s| s.events.pop_front()) {
                return Ok(Some(e));
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            // SAFETY: waits for messages only, with no handles.
            unsafe { MsgWaitForMultipleObjectsEx(0, null(), left.as_millis().max(1) as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        }
    }
}
