use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use sniptranslate_core::analyzer;
use sniptranslate_core::furigana::{self, RubySpan};
use sniptranslate_core::layout::{AnalyzedBlock, BlockLayout, OverlayBlock, OverlayLayout};
use sniptranslate_core::model::ModelError;
use sniptranslate_core::output::RecognizedBlock;
use sniptranslate_core::payload::ImagePayload;
use sniptranslate_core::pixels::Pixels;
use sniptranslate_core::progress::ProgressTracker;
use sniptranslate_core::scripts;
use sniptranslate_core::target::TargetChoice;
use sniptranslate_core::translation::{Translation, TranslationEvent};
use tauri::async_runtime::{JoinHandle, spawn, spawn_blocking};
use tauri::{AppHandle, Manager};
use tokio::sync::Semaphore;

use crate::host::Host;
use crate::{claude, pin, text, ui_text};

static READINGS: Semaphore = Semaphore::const_new(furigana::CONCURRENCY);

/// Results of a session's background work, delivered to the pin on the window thread.
pub enum Update {
    Payload(Arc<ImagePayload>),
    Event(u64, TranslationEvent),
    Finished(u64, Result<(), ModelError>),
    Layout(u64, Vec<OverlayBlock>, Box<LayoutState>),
    Readings(u64, String, Option<Vec<RubySpan>>),
}

/// The layout cache of a session. It moves to the worker thread for each layout pass and comes back with the result.
#[derive(Default)]
pub struct LayoutState {
    layout: OverlayLayout,
    metrics: Vec<AnalyzedBlock>,
}

impl LayoutState {
    fn analyze(&mut self, pixels: &Pixels, block: &RecognizedBlock) -> AnalyzedBlock {
        if let Some(known) = self.metrics.iter().find(|a| a.block == *block) {
            return known.clone();
        }
        let analyzed = AnalyzedBlock {
            block: block.clone(),
            metrics: analyzer::analyze(pixels, block),
        };
        self.metrics.push(analyzed.clone());
        analyzed
    }
}

fn post(app: &AppHandle, pin: u32, update: Update) {
    let _ = app.run_on_main_thread(move || pin::deliver(pin, update));
}

/// Translation state of one pin: streams blocks, lays them out on a worker thread and fetches readings. It lives on
/// the window thread.
pub struct Session {
    app: AppHandle,
    pin: u32,
    pixels: Arc<Pixels>,
    payload: Option<Arc<ImagePayload>>,
    pub choice: TargetChoice,
    pub target: Option<String>,
    blocks: Vec<RecognizedBlock>,
    overlay: Vec<OverlayBlock>,
    pub progress: ProgressTracker,
    pub error: Option<String>,
    pub show_furigana: bool,
    // Readings by text, none while they are requested. Texts whose readings failed are not requested again until a
    // retry or until furigana is turned back on.
    readings: HashMap<String, Option<Rc<Vec<RubySpan>>>>,
    failed: HashSet<String>,
    generation: u64,
    tasks: Vec<JoinHandle<()>>,
    // None while a layout pass runs.
    layout: Option<Box<LayoutState>>,
    layout_dirty: bool,
}

impl Session {
    pub fn new(app: AppHandle, pin: u32, pixels: Arc<Pixels>) -> Session {
        let show_furigana = app.state::<Host>().settings().furigana;
        Session {
            app,
            pin,
            pixels,
            payload: None,
            choice: TargetChoice::Auto,
            target: None,
            blocks: Vec::new(),
            overlay: Vec::new(),
            progress: ProgressTracker::default(),
            error: None,
            show_furigana,
            readings: HashMap::new(),
            failed: HashSet::new(),
            generation: 0,
            tasks: Vec::new(),
            layout: Some(Box::default()),
            layout_dirty: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.overlay.is_empty()
    }

    /// The overlay layouts drawn in a view, in reading order. While furigana is on, the translation view also shows
    /// the original text of untranslated Japanese blocks so that they get readings.
    pub fn layouts(&self, original: bool) -> impl Iterator<Item = &BlockLayout> {
        self.overlay.iter().filter_map(move |b| {
            if original {
                Some(&b.original)
            } else {
                b.translation
                    .as_ref()
                    .or((self.show_furigana && b.original.reserves_ruby).then_some(&b.original))
            }
        })
    }

    pub fn readings_of(&self, text: &str) -> Option<Rc<Vec<RubySpan>>> {
        self.readings.get(text).cloned().flatten()
    }

    pub fn start(&mut self) {
        for task in self.tasks.drain(..) {
            task.abort();
        }
        self.generation += 1;
        self.failed.clear();
        self.readings.retain(|_, spans| spans.is_some());
        self.blocks.clear();
        self.overlay.clear();
        self.target = None;
        self.error = None;
        self.progress = ProgressTracker::default();

        let generation = self.generation;
        let host = self.app.state::<Host>();
        let settings = host.settings();
        let api_key = host.api_key();
        let (app, pin, pixels, payload, choice) = (
            self.app.clone(),
            self.pin,
            self.pixels.clone(),
            self.payload.clone(),
            self.choice,
        );
        self.tasks.push(spawn(async move {
            let payload = match payload {
                Some(payload) => payload,
                None => {
                    let Ok(payload) = spawn_blocking(move || ImagePayload::encode(&pixels)).await
                    else {
                        return;
                    };
                    let payload = Arc::new(payload);
                    post(&app, pin, Update::Payload(payload.clone()));
                    payload
                }
            };
            let fonts = if settings.auto_fonts {
                spawn_blocking(text::installed_families).await.ok()
            } else {
                None
            };
            let (request, mut translation) =
                Translation::start(&settings, &payload, choice, fonts.as_deref());
            // A chosen target is known before the answer starts; an automatic one comes with the answer.
            if let Some(target) = translation.target() {
                let event = TranslationEvent::TargetDecided(target.to_owned());
                post(&app, pin, Update::Event(generation, event));
            }
            let result = claude::stream(&settings, &api_key, &request, |chunk| {
                for event in translation.feed(chunk) {
                    post(&app, pin, Update::Event(generation, event));
                }
            })
            .await;
            if result.is_ok() {
                for event in translation.finish() {
                    post(&app, pin, Update::Event(generation, event));
                }
            }
            post(&app, pin, Update::Finished(generation, result));
        }));
    }

    pub fn set_target(&mut self, choice: TargetChoice) {
        self.choice = choice;
        self.start();
    }

    /// Readings requested after the translation has completed are a new phase of progress.
    pub fn set_furigana(&mut self, show: bool) {
        self.show_furigana = show;
        if show {
            self.failed.clear();
            if !self.progress.is_active() {
                self.progress = ProgressTracker::for_readings();
            }
            let blocks = self.blocks.clone();
            self.request_readings(&blocks);
        }
    }

    pub fn update(&mut self, update: Update) {
        match update {
            Update::Payload(payload) => self.payload = Some(payload),
            Update::Event(generation, event) if generation == self.generation => match event {
                TranslationEvent::TargetDecided(target) => {
                    self.target = Some(target);
                    if !self.blocks.is_empty() {
                        let blocks = self.blocks.clone();
                        self.request_readings(&blocks);
                        self.schedule_layout();
                    }
                }
                TranslationEvent::BlockReceived(block) => {
                    self.progress
                        .block_received(block.bounds.bottom() / self.pixels.height as f64);
                    self.request_readings(std::slice::from_ref(&block));
                    self.blocks.push(block);
                    self.schedule_layout();
                }
            },
            Update::Finished(generation, result) if generation == self.generation => {
                self.progress.stream_completed();
                match result {
                    Ok(()) if self.blocks.is_empty() => {
                        self.error = Some(ui_text::NO_TEXT_FOUND.to_owned())
                    }
                    Ok(()) => {}
                    Err(error) => self.error = Some(describe(error)),
                }
            }
            Update::Layout(generation, overlay, state) => {
                self.layout = Some(state);
                if generation == self.generation {
                    self.overlay = overlay;
                }
                if self.layout_dirty {
                    self.schedule_layout();
                }
            }
            Update::Readings(generation, text, spans) => {
                if generation == self.generation {
                    self.progress.reading_completed();
                }
                match spans {
                    Some(spans) => {
                        self.readings.insert(text, Some(Rc::new(spans)));
                    }
                    None => {
                        self.readings.remove(&text);
                        self.failed.insert(text);
                    }
                }
            }
            _ => {}
        }
    }

    fn schedule_layout(&mut self) {
        let Some(mut state) = self.layout.take() else {
            self.layout_dirty = true;
            return;
        };
        self.layout_dirty = false;
        let blocks = self.blocks.clone();
        let target = self.target.clone().unwrap_or_default();
        let settings = self.app.state::<Host>().settings();
        let (app, pin, pixels, generation) = (
            self.app.clone(),
            self.pin,
            self.pixels.clone(),
            self.generation,
        );
        spawn_blocking(move || {
            let analyzed: Vec<AnalyzedBlock> =
                blocks.iter().map(|b| state.analyze(&pixels, b)).collect();
            let overlay = state.layout.build(
                &mut text::Measurer,
                &analyzed,
                &target,
                &settings,
                pixels.width,
                pixels.height,
            );
            post(&app, pin, Update::Layout(generation, overlay, state));
        });
    }

    // Readings are requested as soon as a block arrives, with the same rule the layout uses to reserve room for them.
    fn request_readings(&mut self, blocks: &[RecognizedBlock]) {
        if !self.show_furigana {
            return;
        }
        for block in blocks {
            if let (Some(translation), Some(target)) = (&block.translation, &self.target)
                && scripts::needs_furigana(target, translation)
            {
                self.fetch_readings(translation.clone());
            }
            if scripts::needs_furigana(&block.language, &block.text) {
                self.fetch_readings(block.text.clone());
            }
        }
    }

    fn fetch_readings(&mut self, text: String) {
        if self.failed.contains(&text) || self.readings.contains_key(&text) {
            return;
        }
        self.readings.insert(text.clone(), None);
        self.progress.reading_requested();
        let host = self.app.state::<Host>();
        let (settings, api_key) = (host.settings(), host.api_key());
        let (app, pin, generation) = (self.app.clone(), self.pin, self.generation);
        self.tasks.push(spawn(async move {
            // A transient error or an answer without readings is tried once more.
            let _permit = READINGS.acquire().await;
            let request = furigana::request(&text);
            let mut spans = None;
            for _ in 0..2 {
                let mut answer = String::new();
                match claude::stream(&settings, &api_key, &request, |c| answer.push_str(c)).await {
                    Ok(()) => spans = furigana::parse(&text, &answer),
                    Err(error) if error.is_transient() => continue,
                    Err(_) => break,
                }
                if spans.is_some() {
                    break;
                }
            }
            post(&app, pin, Update::Readings(generation, text, spans));
        }));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

fn describe(error: ModelError) -> String {
    match error {
        ModelError::MissingApiKey => ui_text::ERROR_MISSING_API_KEY.to_owned(),
        ModelError::Unauthorized => ui_text::ERROR_UNAUTHORIZED.to_owned(),
        ModelError::RateLimited => ui_text::ERROR_RATE_LIMITED.to_owned(),
        ModelError::Overloaded => ui_text::ERROR_OVERLOADED.to_owned(),
        ModelError::Network => ui_text::ERROR_NETWORK.to_owned(),
        ModelError::Refused => ui_text::ERROR_REFUSED.to_owned(),
        ModelError::Truncated => ui_text::ERROR_TRUNCATED.to_owned(),
        ModelError::Other(message) => format!("{}{message}", ui_text::ERROR_OTHER),
    }
}
