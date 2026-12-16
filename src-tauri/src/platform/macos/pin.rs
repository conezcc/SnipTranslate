use tauri::{PhysicalPosition, PhysicalSize, Window};

use crate::pin::PinHandler;
use sniptranslate_core::geometry::Rect;

#[derive(Clone)]
pub struct Handle(Window);

impl Handle {
    pub fn of(window: &Window) -> tauri::Result<Handle> {
        Ok(Handle(window.clone()))
    }
}

pub fn prepare_pin(_handle: &Handle, _border: [u8; 3]) {}

pub fn set_bounds(handle: &Handle, bounds: Rect) {
    let _ = handle
        .0
        .set_position(PhysicalPosition::new(bounds.x, bounds.y));
    let _ = handle
        .0
        .set_size(PhysicalSize::new(bounds.width as u32, bounds.height as u32));
}

pub struct Clock;

impl Clock {
    pub fn new(_handle: &Handle) -> Clock {
        Clock
    }

    pub fn request(&self) {}
}

pub fn listen(_handle: &Handle, _handler: std::rc::Rc<dyn PinHandler>) {}
