use std::sync::mpsc::{Sender, channel};

use tauri::Window;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DwmFlush, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_CONTROL, VK_ESCAPE, VK_TAB,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, GetWindowRect, HTCLIENT, IDC_ARROW, IDC_IBEAM, IDC_SIZENESW,
    IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, LoadCursorW, PostMessageW, SWP_NOACTIVATE, SWP_NOZORDER,
    SetCursor, SetPropW, SetWindowPos, WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_NCHITTEST, WM_RBUTTONUP, WM_SETCURSOR,
};

use std::rc::Rc;

use sniptranslate_core::geometry::{Edges, Rect};

use crate::pin::{Hit, Input, Key, PinHandler};

// Posted to a pin window when its next animation frame is due.
const WM_FRAME: u32 = WM_APP + 1;

/// A pin window's native handle, taken once so later calls go straight to the system.
#[derive(Clone, Copy)]
pub struct Handle(isize);

impl Handle {
    pub fn of(window: &Window) -> tauri::Result<Handle> {
        Ok(Handle(window.hwnd()?.0 as isize))
    }

    fn hwnd(&self) -> HWND {
        self.0 as HWND
    }
}

/// Prepares a pin window before it is shown. Square corners and a border in the color, which the system draws with
/// the shadow in step with the window. The pin appears and disappears at once, without the system's window
/// animations. A pin that covers a monitor is no full-screen app, so the shell keeps the taskbar and notifications as
/// they are.
pub fn prepare_pin(handle: &Handle, border: [u8; 3]) {
    let color = border[0] as u32 | (border[1] as u32) << 8 | (border[2] as u32) << 16;
    let attributes = [
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32),
        (DWMWA_BORDER_COLOR, color),
        (DWMWA_TRANSITIONS_FORCEDISABLED, 1),
    ];
    unsafe { SetPropW(handle.hwnd(), windows_sys::w!("NonRudeHWND"), 1 as _) };
    for (attribute, value) in attributes {
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd(),
                attribute as u32,
                &value as *const u32 as _,
                size_of_val(&value) as u32,
            )
        };
    }
}

/// Moves and sizes the window in one step so that its client area covers the bounds. A borderless window with the
/// system shadow keeps invisible resize borders around its client area, which the window rectangle includes.
pub fn set_bounds(handle: &Handle, bounds: Rect) {
    let hwnd = handle.hwnd();
    let mut outer = RECT::default();
    let mut client = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        GetWindowRect(hwnd, &mut outer);
        GetClientRect(hwnd, &mut client);
        ClientToScreen(hwnd, &mut origin);
        let left = origin.x - outer.left;
        let top = origin.y - outer.top;
        let right = outer.right - origin.x - client.right;
        let bottom = outer.bottom - origin.y - client.bottom;
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.x - left,
            bounds.y - top,
            bounds.width + left + right,
            bounds.height + top + bottom,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Paces a pin's animation by desktop composition: each request waits for the next composition on its own thread
/// and then has the window's thread run the frame, in order with the window's input.
pub struct Clock(Sender<()>);

impl Clock {
    pub fn new(handle: &Handle) -> Clock {
        let (sender, requests) = channel::<()>();
        let hwnd = handle.0;
        std::thread::spawn(move || {
            for () in requests {
                unsafe {
                    DwmFlush();
                    PostMessageW(hwnd as HWND, WM_FRAME, 0, 0);
                }
            }
        });
        Clock(sender)
    }

    pub fn request(&self) {
        let _ = self.0.send(());
    }
}

/// Sends the pin's pointer and keyboard input and its animation frames to the handler. The whole window is client
/// area, its invisible resize borders included, so the handler moves the pin itself and the pin can leave the screen.
pub fn listen(handle: &Handle, handler: Rc<dyn PinHandler>) {
    let data = Box::into_raw(Box::new(handler)) as usize;
    unsafe { SetWindowSubclass(handle.hwnd(), Some(subclass), 1, data) };
}

fn cursor() -> (f64, f64) {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) };
    (point.x as f64, point.y as f64)
}

fn scaling(hwnd: HWND) -> f64 {
    unsafe { GetDpiForWindow(hwnd) as f64 / 96.0 }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let handler = unsafe { &*(data as *const Rc<dyn PinHandler>) };
    match message {
        WM_FRAME => {
            handler.frame();
            return 0;
        }
        WM_NCHITTEST => return HTCLIENT as LRESULT,
        WM_SETCURSOR => {
            let (x, y) = cursor();
            let name = match handler.hit(x, y, scaling(hwnd)) {
                Hit::Text => IDC_IBEAM,
                Hit::Image => IDC_ARROW,
                Hit::Edges(e)
                    if e == Edges::LEFT | Edges::TOP || e == Edges::RIGHT | Edges::BOTTOM =>
                {
                    IDC_SIZENWSE
                }
                Hit::Edges(e)
                    if e == Edges::RIGHT | Edges::TOP || e == Edges::LEFT | Edges::BOTTOM =>
                {
                    IDC_SIZENESW
                }
                Hit::Edges(e) if e == Edges::LEFT || e == Edges::RIGHT => IDC_SIZEWE,
                Hit::Edges(_) => IDC_SIZENS,
            };
            unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), name)) };
            return 1;
        }
        WM_MOUSEWHEEL => {
            let delta = (wparam >> 16) as u16 as i16;
            let (x, y) = cursor();
            handler.input(Input::Wheel(delta as f64 / 120.0), x, y);
            return 0;
        }
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            let (x, y) = cursor();
            handler.input(Input::Press(handler.hit(x, y, scaling(hwnd))), x, y);
            return 0;
        }
        WM_MOUSEMOVE => {
            let (x, y) = cursor();
            if unsafe { GetCapture() } == hwnd {
                handler.input(Input::Drag, x, y);
            } else {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { TrackMouseEvent(&mut track) };
                handler.input(Input::Hover, x, y);
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            handler.input(Input::Leave, 0.0, 0.0);
            return 0;
        }
        WM_RBUTTONUP => {
            let (x, y) = cursor();
            handler.input(Input::Menu, x, y);
            return 0;
        }
        WM_LBUTTONUP => {
            unsafe { ReleaseCapture() };
            let (x, y) = cursor();
            handler.input(Input::Release, x, y);
            return 0;
        }
        WM_KEYDOWN => {
            let control = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
            let key = match (wparam as u16, control) {
                (VK_ESCAPE, _) => Some(Key::Close),
                (VK_TAB, _) => Some(Key::ToggleOriginal),
                (0x41, true) => Some(Key::SelectAll),
                (0x43, true) => Some(Key::Copy),
                _ => None,
            };
            if let Some(key) = key {
                handler.input(Input::Key(key), 0.0, 0.0);
                return 0;
            }
        }
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(hwnd, Some(subclass), 1);
            drop(Box::from_raw(data as *mut Rc<dyn PinHandler>));
        },
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}
