use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use glyphon::{Buffer, Color, TextArea, TextBounds};
use sniptranslate_core::geometry::{Edges, PinGeometry, Rect, ZoomSpring};
use sniptranslate_core::pixels::Pixels;
use sniptranslate_core::target::{self, TargetChoice};
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::window::WindowBuilder;
use tauri::{AppHandle, Manager, Window};
use tauri_plugin_clipboard_manager::ClipboardExt;

use crate::host::{self, Host};
use crate::overlay::{ACCENT, Document, Selection};
use crate::platform::{self, Clock, Handle, SnipEvent};
use crate::render::{Layer, PinRenderer, PinSurface, Quad};
use crate::session::{Session, Update};
use crate::{text, ui_text};

// The 1 px border around a pin.
const BORDER: [u8; 3] = [34, 139, 230];
// Width of the band along the image edges that scales instead of moving, in logical pixels.
const EDGE: f64 = 6.0;
// Distance the pointer travels before a press on the image moves the pin, in logical pixels.
const DRAG_THRESHOLD: f64 = 3.0;
// The progress bar along the bottom: an opaque light track under a dark line, which stands out on light, grey and
// dark images alike, filled with the accent color.
const PROGRESS_HEIGHT: f64 = 4.0;
const PROGRESS_TRACK: [u8; 4] = [215, 215, 215, 255];
const PROGRESS_LINE: [u8; 4] = [40, 40, 40, 255];
const INDETERMINATE_PERIOD: f64 = 1.4;
const INDETERMINATE_LENGTH: f64 = 0.3;
const ERROR_BACKGROUND: [u8; 4] = [0xC4, 0x2B, 0x1C, 0xE6];
const ERROR_SIZE: f64 = 12.0;

/// The rectangle a pin covers on the screen and the encoded image shown there; without an image the pin shows what
/// is on the screen there.
pub struct PinRequest {
    pub rect: Rect,
    pub image: Option<Vec<u8>>,
}

impl PinRequest {
    /// Parses `X Y W H [IMAGE]` from the command line; no arguments means no pin.
    pub fn parse(args: &[String]) -> Result<Option<PinRequest>, Box<dyn std::error::Error>> {
        let (numbers, image) = match args {
            [] => return Ok(None),
            [x, y, w, h] => ([x, y, w, h], None),
            [x, y, w, h, image] => ([x, y, w, h], Some(std::fs::read(image)?)),
            _ => return Err(ui_text::USAGE.into()),
        };
        let [x, y, width, height] = numbers.map(|n| n.parse::<i32>());
        Ok(Some(PinRequest {
            rect: Rect {
                x: x?,
                y: y?,
                width: width?,
                height: height?,
            },
            image,
        }))
    }
}

/// What lies under a point of a pin.
#[derive(Clone, Copy, PartialEq)]
pub enum Hit {
    // The band along the given edges.
    Edges(Edges),
    Text,
    Image,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Key {
    Close,
    ToggleOriginal,
    SelectAll,
    Copy,
}

/// Pointer and keyboard input of a pin, at a desktop point in physical pixels.
pub enum Input {
    Wheel(f64),
    Press(Hit),
    Drag,
    Release,
    Hover,
    Leave,
    Menu,
    Key(Key),
}

/// A pin as its window sees it. Every call comes on the window's thread, input and animation frames in order.
pub trait PinHandler {
    fn hit(&self, x: f64, y: f64, scaling: f64) -> Hit;
    fn input(&self, input: Input, x: f64, y: f64);
    fn frame(&self);
}

enum Drag {
    // The pointer's offset from the top left of the image, and the press point until the pin starts moving.
    Move(f64, f64, Option<(f64, f64)>),
    Scale,
    Select,
}

struct Motion {
    geometry: PinGeometry,
    spring: ZoomSpring,
    drag: Option<Drag>,
    // The time of the last frame while the spring moves.
    animating: Option<Instant>,
}

struct View {
    original: bool,
    document: Document,
    selection: Option<Selection>,
    hover: Option<usize>,
    // The block drawn on top: the one under the pointer, or else the one the selection ends in.
    raised: Option<usize>,
    // The error message shaped for a width.
    error: Option<(String, f32, Buffer)>,
}

impl View {
    fn raise(&mut self) {
        self.raised = self.hover.or(self.selection.map(|s| s.focus.block));
    }
}

/// A pin window drawn by the GPU. While it zooms only the window bounds change, once per frame and in one step; the
/// swap chain shows its last frame stretched to the new bounds, which for a uniform scale is the right picture, and
/// the pin is drawn again at its new size once the zoom stops.
struct Pin {
    id: u32,
    app: AppHandle,
    window: Window,
    handle: Handle,
    clock: Clock,
    frame_pending: Cell<bool>,
    started: Instant,
    image: (f64, f64),
    motion: RefCell<Motion>,
    renderer: RefCell<PinRenderer>,
    view: RefCell<View>,
    session: RefCell<Session>,
}

thread_local! {
    static PINS: RefCell<HashMap<u32, Rc<Pin>>> = RefCell::new(HashMap::new());
    static SPARE: RefCell<Option<Blank>> = const { RefCell::new(None) };
}

fn find(id: u32) -> Option<Rc<Pin>> {
    PINS.with(|pins| pins.borrow().get(&id).cloned())
}

/// Hands the result of background work to its pin, if the pin is still open.
pub fn deliver(id: u32, update: Update) {
    if let Some(pin) = find(id) {
        pin.session.borrow_mut().update(update);
        pin.refresh();
    }
}

/// Runs a pin's context menu command.
pub fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    let mut parts = event.id().as_ref().splitn(3, ':');
    if parts.next() != Some("pin") {
        return;
    }
    let (Some(id), Some(action)) = (parts.next().and_then(|i| i.parse().ok()), parts.next()) else {
        return;
    };
    let Some(pin) = find(id) else {
        return;
    };
    match action {
        "copy" => pin.copy(),
        "original" => pin.toggle_original(),
        "furigana" => {
            let show = !pin.session.borrow().show_furigana;
            pin.session.borrow_mut().set_furigana(show);
            pin.refresh();
        }
        "native" | "first" | "second" => {
            let choice = match action {
                "native" => TargetChoice::Native,
                "first" => TargetChoice::First,
                _ => TargetChoice::Second,
            };
            pin.session.borrow_mut().set_target(choice);
            pin.refresh();
        }
        "retry" => {
            pin.session.borrow_mut().start();
            pin.refresh();
        }
        "settings" => host::open_settings(app),
        "close" => pin.close(),
        _ => {}
    }
}

impl Pin {
    fn bounds(&self) -> Rect {
        self.motion.borrow().geometry.edges()
    }

    /// The image point under a desktop point.
    fn image_point(&self, x: f64, y: f64) -> (f64, f64) {
        let bounds = self.bounds();
        (
            (x - bounds.x as f64) * self.image.0 / bounds.width as f64,
            (y - bounds.y as f64) * self.image.1 / bounds.height as f64,
        )
    }

    fn scaling(&self) -> f64 {
        self.window.scale_factor().unwrap_or(1.0)
    }

    fn request_frame(&self) {
        if !self.frame_pending.replace(true) {
            self.clock.request();
        }
    }

    fn progress_moves(&self) -> bool {
        let progress = &mut self.session.borrow_mut().progress;
        progress.is_active() && progress.fraction().is_none()
    }

    /// Rebuilds the overlay after the session changed and draws it.
    fn refresh(&self) {
        {
            let session = self.session.borrow();
            let mut view = self.view.borrow_mut();
            view.document = Document::build(&view.document, session.layouts(view.original), |t| {
                session.readings_of(t)
            });
            if session.is_empty() {
                view.selection = None;
                view.hover = None;
                view.raised = None;
            }
        }
        self.redraw();
    }

    fn redraw(&self) {
        let bounds = self.bounds();
        let (width, height) = (bounds.width as f64, bounds.height as f64);
        let scaling = self.scaling();
        let error_width = (width - 24.0 * scaling).max(40.0 * scaling) as f32;
        {
            let session = self.session.borrow();
            let mut view = self.view.borrow_mut();
            view.error = session
                .error
                .as_ref()
                .map(|message| match view.error.take() {
                    Some(shaped) if shaped.0 == *message && shaped.1 == error_width => shaped,
                    _ => {
                        let chain = platform::default_fonts().other.join(",");
                        let buffer = text::fonts().paragraph(
                            message,
                            &chain,
                            false,
                            (ERROR_SIZE * scaling) as f32,
                            error_width,
                        );
                        (message.clone(), error_width, buffer)
                    }
                });
        }
        let show_ruby = self.session.borrow().show_furigana;
        let view = self.view.borrow();
        let mut layers = view.document.layers(
            width / self.image.0,
            view.selection.as_ref(),
            view.raised,
            show_ruby,
        );
        let progress = {
            let mut session = self.session.borrow_mut();
            match session.progress.fraction() {
                _ if !session.progress.is_active() => Progress::Hidden,
                Some(fraction) => Progress::Fraction(fraction),
                None => Progress::Moving(
                    self.started.elapsed().as_secs_f64() / INDETERMINATE_PERIOD % 1.0,
                ),
            }
        };
        let chrome = chrome(
            width,
            height,
            scaling,
            progress,
            view.error.as_ref().map(|e| &e.2),
        );
        layers.push(chrome);
        self.renderer
            .borrow_mut()
            .draw(bounds.width as u32, bounds.height as u32, layers);
        drop(view);
        if self.progress_moves() {
            self.request_frame();
        }
    }

    fn update_view(&self, change: impl FnOnce(&mut View, &Document)) {
        {
            let mut view = self.view.borrow_mut();
            let document = std::mem::take(&mut view.document);
            change(&mut view, &document);
            view.document = document;
            view.raise();
        }
        self.redraw();
    }

    fn copy(&self) {
        let text = {
            let view = self.view.borrow();
            view.document.copy_text(view.selection.as_ref())
        };
        if !text.is_empty() {
            let _ = self.app.clipboard().write_text(text);
        }
    }

    fn toggle_original(&self) {
        {
            let mut view = self.view.borrow_mut();
            view.original = !view.original;
            view.selection = None;
            view.hover = None;
            view.raised = None;
        }
        self.refresh();
    }

    fn close(&self) {
        PINS.with(|pins| pins.borrow_mut().remove(&self.id));
        let _ = self.window.close();
    }

    fn show_menu(&self) -> tauri::Result<()> {
        let app = &self.app;
        let id = |action: &str| format!("pin:{}:{action}", self.id);
        let settings = app.state::<Host>().settings();
        let languages = &settings.languages;
        let (show_furigana, current) = {
            let session = self.session.borrow();
            (session.show_furigana, session.target.clone())
        };
        let original = self.view.borrow().original;
        let target = |action: &str, name: &str| {
            let checked = current.as_deref().is_some_and(|t| target::same(t, name));
            CheckMenuItem::with_id(app, id(action), name, true, checked, None::<&str>)
        };
        let menu = Menu::with_items(
            app,
            &[
                &MenuItem::with_id(app, id("copy"), ui_text::COPY, true, Some("CmdOrCtrl+C"))?,
                &CheckMenuItem::with_id(
                    app,
                    id("original"),
                    ui_text::ORIGINAL,
                    true,
                    original,
                    Some("Tab"),
                )?,
                &CheckMenuItem::with_id(
                    app,
                    id("furigana"),
                    ui_text::FURIGANA,
                    true,
                    show_furigana,
                    None::<&str>,
                )?,
                &PredefinedMenuItem::separator(app)?,
                &target("native", &languages.native)?,
                &target("first", &languages.first)?,
                &target("second", &languages.second)?,
                &PredefinedMenuItem::separator(app)?,
                &MenuItem::with_id(app, id("retry"), ui_text::RETRY, true, None::<&str>)?,
                &MenuItem::with_id(app, id("settings"), ui_text::SETTINGS, true, None::<&str>)?,
                &MenuItem::with_id(app, id("close"), ui_text::CLOSE, true, None::<&str>)?,
            ],
        )?;
        self.window.popup_menu(&menu)
    }
}

impl PinHandler for Pin {
    fn hit(&self, x: f64, y: f64, scaling: f64) -> Hit {
        let image = self.bounds();
        let band = EDGE * scaling;
        let (dx, dy) = (x - image.x as f64, y - image.y as f64);
        let mut edges = Edges::NONE;
        if dx < band {
            edges = edges | Edges::LEFT;
        }
        if dx >= image.width as f64 - band {
            edges = edges | Edges::RIGHT;
        }
        if dy < band {
            edges = edges | Edges::TOP;
        }
        if dy >= image.height as f64 - band {
            edges = edges | Edges::BOTTOM;
        }
        if edges != Edges::NONE {
            return Hit::Edges(edges);
        }
        let (ix, iy) = self.image_point(x, y);
        let view = self.view.borrow();
        if view.document.block_at(ix, iy, view.raised).is_some() {
            Hit::Text
        } else {
            Hit::Image
        }
    }

    fn input(&self, input: Input, x: f64, y: f64) {
        match input {
            Input::Wheel(notches) => {
                let mut motion = self.motion.borrow_mut();
                let Motion {
                    geometry, spring, ..
                } = &mut *motion;
                if !spring.is_moving() {
                    spring.jump_to(geometry.scale);
                }
                geometry.anchor_at(x, y);
                spring.notch(notches, |scale| geometry.clamp_scale(scale));
                if motion.animating.is_none() {
                    motion.animating = Some(Instant::now());
                    drop(motion);
                    self.request_frame();
                }
            }
            // A press stops the zoom where it is; a release after scaling draws the pin at its final size.
            Input::Press(hit) => {
                let (ix, iy) = self.image_point(x, y);
                let mut motion = self.motion.borrow_mut();
                let scale = motion.geometry.scale;
                motion.spring.jump_to(scale);
                motion.animating = None;
                motion.drag = Some(match hit {
                    Hit::Edges(edges) => {
                        motion.geometry.begin_edge_drag(edges, x, y);
                        Drag::Scale
                    }
                    Hit::Text => {
                        drop(motion);
                        self.update_view(|view, document| {
                            if let Some(position) = document.position_at(ix, iy, view.raised, false)
                            {
                                view.selection = Some(Selection {
                                    anchor: position,
                                    focus: position,
                                });
                            }
                        });
                        self.motion.borrow_mut().drag = Some(Drag::Select);
                        return;
                    }
                    Hit::Image => Drag::Move(
                        x - motion.geometry.left,
                        y - motion.geometry.top,
                        Some((x, y)),
                    ),
                });
            }
            Input::Drag => {
                let threshold = DRAG_THRESHOLD * self.scaling();
                let mut motion = self.motion.borrow_mut();
                match &mut motion.drag {
                    Some(Drag::Move(dx, dy, press)) => {
                        if press
                            .is_some_and(|(px, py)| (x - px).abs() + (y - py).abs() <= threshold)
                        {
                            return;
                        }
                        *press = None;
                        let (left, top) = (x - *dx, y - *dy);
                        motion.geometry.move_to(left, top);
                    }
                    Some(Drag::Scale) => motion.geometry.drag_edge_to(x, y),
                    Some(Drag::Select) => {
                        drop(motion);
                        let (ix, iy) = self.image_point(x, y);
                        self.update_view(|view, document| {
                            if let (Some(selection), Some(position)) = (
                                view.selection.as_mut(),
                                document.position_at(ix, iy, view.raised, true),
                            ) {
                                selection.focus = position;
                            }
                        });
                        return;
                    }
                    None => return,
                }
                let bounds = motion.geometry.edges();
                drop(motion);
                platform::set_bounds(&self.handle, bounds);
            }
            Input::Release => {
                let drag = self.motion.borrow_mut().drag.take();
                match drag {
                    // A click on the image without moving clears the selection.
                    Some(Drag::Move(_, _, Some(_))) => self.update_view(|view, _| {
                        view.selection = None;
                        view.hover = None;
                    }),
                    Some(Drag::Scale) => self.redraw(),
                    _ => {}
                }
            }
            Input::Hover => {
                let hit = self.hit(x, y, self.scaling());
                let (ix, iy) = self.image_point(x, y);
                let hover = {
                    let view = self.view.borrow();
                    match hit {
                        Hit::Edges(_) => None,
                        _ => view.document.block_at(ix, iy, view.raised),
                    }
                };
                if hover != self.view.borrow().hover {
                    self.update_view(|view, _| view.hover = hover);
                }
            }
            Input::Leave => {
                if self.view.borrow().hover.is_some() {
                    self.update_view(|view, _| view.hover = None);
                }
            }
            Input::Menu => {
                let _ = self.show_menu();
            }
            Input::Key(Key::Close) => self.close(),
            Input::Key(Key::ToggleOriginal) => self.toggle_original(),
            Input::Key(Key::SelectAll) => self.update_view(|view, document| {
                if let Some(all) = document.select_all() {
                    view.selection = Some(all);
                }
            }),
            Input::Key(Key::Copy) => self.copy(),
        }
    }

    fn frame(&self) {
        self.frame_pending.set(false);
        let zoom = {
            let mut motion = self.motion.borrow_mut();
            motion.animating.map(|last| {
                let now = Instant::now();
                motion.spring.step((now - last).as_secs_f64());
                let scale = motion.spring.scale();
                motion.geometry.scale_to(scale);
                let moving = motion.spring.is_moving();
                motion.animating = moving.then_some(now);
                (motion.geometry.edges(), moving)
            })
        };
        match zoom {
            Some((bounds, true)) => {
                platform::set_bounds(&self.handle, bounds);
                self.request_frame();
            }
            Some((bounds, false)) => {
                platform::set_bounds(&self.handle, bounds);
                self.redraw();
            }
            None if self.progress_moves() => self.redraw(),
            None => {}
        }
    }
}

/// The state of the progress bar: hidden, moving on its own at a phase between 0 and 1, or filled to a fraction.
#[derive(Clone, Copy)]
pub enum Progress {
    Hidden,
    Moving(f64),
    Fraction(f64),
}

/// The progress bar along the bottom of a pin and the error message above it, in window pixels.
pub fn chrome(
    width: f64,
    height: f64,
    scaling: f64,
    progress: Progress,
    error: Option<&Buffer>,
) -> Layer<'_> {
    let mut chrome = Layer::default();
    let bar = (PROGRESS_HEIGHT * scaling).min(height / 4.0);
    let top = height - bar;
    let fill = match progress {
        Progress::Hidden => None,
        Progress::Fraction(fraction) => Some((0.0, width * fraction)),
        Progress::Moving(phase) => {
            let length = width * INDETERMINATE_LENGTH;
            let left = -length + (width + length) * phase;
            Some((left.max(0.0), (left + length).min(width)))
        }
    };
    if let Some((left, right)) = fill {
        chrome
            .quads
            .push(Quad::new(0.0, top, width, 1.0, PROGRESS_LINE));
        chrome
            .quads
            .push(Quad::new(0.0, top + 1.0, width, bar - 1.0, PROGRESS_TRACK));
        let accent = [ACCENT[0], ACCENT[1], ACCENT[2], 255];
        chrome
            .quads
            .push(Quad::new(left, top + 1.0, right - left, bar - 1.0, accent));
    }
    if let Some(buffer) = error {
        let (mut text_width, mut text_height) = (0.0f32, 0.0f32);
        for run in buffer.layout_runs() {
            text_width = text_width.max(run.line_w);
            text_height = run.line_top + run.line_height;
        }
        let (pad_x, pad_y) = (6.0 * scaling, 4.0 * scaling);
        let left = 6.0 * scaling;
        let top = height - text_height as f64 - 14.0 * scaling;
        chrome.quads.push(Quad::new(
            left,
            top,
            text_width as f64 + 2.0 * pad_x,
            text_height as f64 + 2.0 * pad_y,
            ERROR_BACKGROUND,
        ));
        chrome.texts.push(TextArea {
            buffer,
            left: (left + pad_x) as f32,
            top: (top + pad_y) as f32,
            scale: 1.0,
            bounds: TextBounds::default(),
            default_color: Color::rgb(255, 255, 255),
            custom_glyphs: &[],
        });
    }
    chrome
}

/// A hidden window ready to become a pin.
struct Blank {
    id: u32,
    window: Window,
    handle: Handle,
    surface: PinSurface,
    bounds: Option<Rect>,
}

impl Blank {
    fn new(app: &AppHandle) -> Result<Blank, Box<dyn std::error::Error>> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let window = WindowBuilder::new(app, format!("pin-{id}"))
            .title(ui_text::APP_NAME)
            .visible(false)
            .decorations(false)
            .shadow(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .build()?;
        let handle = Handle::of(&window)?;
        platform::prepare_pin(&handle, BORDER);
        Ok(Blank {
            id,
            surface: PinSurface::new(&window)?,
            window,
            handle,
            bounds: None,
        })
    }

    fn place(&mut self, bounds: Rect) {
        if self.bounds.replace(bounds) != Some(bounds) {
            platform::set_bounds(&self.handle, bounds);
            self.surface
                .resize(bounds.width as u32, bounds.height as u32);
        }
    }
}

/// Keeps a window ready for the next pin, so that a snip is on the screen before the snipping tool's overlay goes away.
pub fn prepare(app: &AppHandle) {
    if SPARE.with_borrow(Option::is_none)
        && let Ok(blank) = Blank::new(app)
    {
        SPARE.set(Some(blank));
    }
}

/// Opens a pin of the snipping tool's picture where it was taken. The window system is slow while the tool's overlay
/// goes away, so the window is placed beforehand, while the tool saves the picture.
pub fn on_snip(app: &AppHandle, event: SnipEvent) {
    match event {
        SnipEvent::Taken(rect) => {
            if let Some(mut blank) = SPARE.take() {
                blank.place(PinGeometry::new(rect).edges());
                SPARE.set(Some(blank));
            }
        }
        SnipEvent::Saved(rect, image) => {
            let _ = open_pixels(app, rect, image);
            prepare(app);
        }
    }
}

/// Opens a pin window at the request's rectangle.
pub fn open(app: &AppHandle, request: PinRequest) -> Result<(), Box<dyn std::error::Error>> {
    let pixels = match request.image {
        Some(image) => Pixels::decode(&image)?,
        None => platform::capture(request.rect)?,
    };
    open_pixels(app, request.rect, pixels)
}

fn open_pixels(
    app: &AppHandle,
    rect: Rect,
    pixels: Pixels,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut blank = match SPARE.take() {
        Some(blank) => blank,
        None => Blank::new(app)?,
    };
    let geometry = PinGeometry::new(rect);
    blank.place(geometry.edges());
    let Blank {
        id,
        window,
        handle,
        surface,
        ..
    } = blank;
    let renderer = surface.with_image(&pixels);
    let pixels = Arc::new(pixels);
    let pin = Rc::new(Pin {
        id,
        app: app.clone(),
        window: window.clone(),
        clock: Clock::new(&handle),
        handle,
        frame_pending: Cell::new(false),
        started: Instant::now(),
        image: (pixels.width as f64, pixels.height as f64),
        motion: RefCell::new(Motion {
            geometry,
            spring: ZoomSpring::default(),
            drag: None,
            animating: None,
        }),
        renderer: RefCell::new(renderer),
        view: RefCell::new(View {
            original: false,
            document: Document::default(),
            selection: None,
            hover: None,
            raised: None,
            error: None,
        }),
        session: RefCell::new(Session::new(app.clone(), id, pixels)),
    });
    PINS.with(|pins| pins.borrow_mut().insert(id, pin.clone()));
    pin.redraw();
    platform::listen(&handle, pin.clone());
    window.show()?;
    pin.session.borrow_mut().start();
    window.set_focus()?;
    Ok(())
}
