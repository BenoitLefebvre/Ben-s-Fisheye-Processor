//! The interface.

use crate::correction::{self, Distortion};
use crate::export::{self, Format, Options};
use crate::geometry::{
    self, AspectRatio, Circle, EdgeAim, Fisheye, Lens, Orientation, Projection, Side, Vec3, View,
};
use crate::level::{self, Pointed};
use crate::metadata::Metadata;
use crate::render::{Photo, Renderer};
use crate::settings::{History, Mode, Picture, Settings, Work};
use crate::updates::{self, Version};
use crate::{detect, import, panorama, preferences};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use image::{GrayImage, RgbaImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

pub const TITLE: &str = "Ben's Fisheye Processor";
/// The version, which opens a small menu.
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
/// Smallest window in which the bar's buttons fit.
pub const MIN_SIZE: Vec2 = vec2(800.0, 650.0);
const UPDATE_BLUE: Color32 = Color32::from_rgb(0, 92, 138);
const RED: Color32 = Color32::from_rgb(255, 40, 40);
const DROP_BLUE: Color32 = Color32::from_rgb(0, 122, 255);
/// Side of the icon in the top bar.
const ICON_SIZE: f32 = 32.0;
/// Height of a Mac title bar with a toolbar.
const BAR_HEIGHT: f32 = 52.0;
/// Space around and between the photo and the picture.
const MARGIN: f32 = 20.0;
/// Narrowest the photo's side can be, for its controls to fit.
const PHOTO_SIDE: f32 = 320.0;
/// Height of the small pictures, when there are several.
const SMALL_HEIGHT: f32 = 50.0;
/// One press of an arrow key, in half heights of the picture.
const STEP: f32 = 0.01;
const LABEL_WIDTH: f32 = 86.0;
const VALUE_WIDTH: f32 = 44.0;
/// How close to the circle's edge a drag resizes it instead of moving it.
const EDGE_GRAB: f32 = 14.0;

struct Loaded {
    photo: Arc<Photo>,
    name: String,
    thumbnail: TextureHandle,
    detected: Option<Circle>,
    metadata: Arc<Metadata>,
    /// The name of the lens that took the photo.
    lens: Option<String>,
    /// For finding which way is up.
    gray: Arc<GrayImage>,
}

/// What the direction found as up depends on.
type UpKey = (Fisheye, Pointed);

/// Results coming back from background work. The number is the import it
/// belongs to, so results for a photo that has been replaced are ignored.
enum Message {
    Loaded(u64, Result<Loaded, String>),
    /// Also says for which picture.
    Analyzed(u64, u32, Result<Distortion, String>),
    Up(u64, UpKey, Option<Vec3>),
    Panorama(u64, PreviewKey, Result<RgbaImage, String>),
    /// Which picture is being saved, counting from one.
    Exporting(usize),
    /// What to tell the user.
    Exported(Result<String, String>),
    /// Whether the user asked, and the newest version.
    Latest(bool, Result<Version, String>),
}

/// What a preview was made from; it is redone only when this changes.
#[derive(Clone, Copy, PartialEq)]
struct PreviewKey {
    settings: Settings,
    distortion: Option<Distortion>,
    size: (u32, u32),
}

#[derive(Default)]
struct Preview {
    key: Option<PreviewKey>,
    texture: Option<TextureHandle>,
}

impl Preview {
    fn set(&mut self, ctx: &egui::Context, key: PreviewKey, image: &RgbaImage) {
        self.key = Some(key);
        let image = to_egui(image);
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("preview", image, TextureOptions::LINEAR)),
        }
    }
}

/// Choices made in the export window, kept for next time.
struct ExportChoices {
    png: bool,
    quality: u8,
    location: bool,
    /// Every picture, not just the one shown.
    all: bool,
}

impl ExportChoices {
    fn options(&self) -> Options {
        let format = if self.png { Format::Png } else { Format::Jpeg(self.quality) };
        Options { format, location: self.location }
    }
}

/// What is known about newer versions.
#[derive(Clone, Copy, PartialEq)]
enum Update {
    Unknown,
    Checking,
    UpToDate,
    Available(Version),
    Failed,
}

#[derive(Clone, Copy)]
enum CircleDrag {
    /// Offset from the pointer to the centre, in photo pixels.
    Move([f32; 2]),
    /// Distance from the pointer to the edge, in photo pixels.
    Resize(f32),
}

pub struct App {
    ctx: egui::Context,
    icon: TextureHandle,
    renderer: Arc<Renderer>,
    /// Of the picture shown. `pictures` catches up in `sync`.
    pub settings: Settings,
    /// Never empty.
    pictures: Vec<Picture>,
    current: usize,
    last_picture: u32,
    history: History,
    loaded: Option<Loaded>,
    import_id: u64,
    loading: bool,
    /// The picture being saved, and how many there are.
    exporting: Option<(usize, usize)>,
    analyzing: bool,
    /// Which way is up, if found.
    up: Option<(UpKey, Option<Vec3>)>,
    finding_up: bool,
    distortion: Option<Distortion>,
    camera: Preview,
    small: HashMap<u32, Preview>,
    panorama: Preview,
    /// The panorama preview being made in the background.
    panorama_job: Option<PreviewKey>,
    /// The point of the dome being dragged in the picture.
    grabbed: Option<Vec3>,
    /// From the pointer to the middle of the frame being dragged on the photo.
    frame_offset: Option<Vec2>,
    /// Whether the controls needed less often are shown.
    advanced: bool,
    /// Whether the picture has the window to itself.
    larger: bool,
    tilt_before_drag: f32,
    grid: bool,
    editing_circle: bool,
    circle_drag: Option<CircleDrag>,
    choices: ExportChoices,
    export_dialog: bool,
    notice: Option<Result<String, String>>,
    /// Asks for the newest version. Not set in tests, which stay off the internet.
    latest: Option<fn() -> Result<Version, String>>,
    check_updates: bool,
    update: Update,
    /// The folder where choices are remembered.
    remembered: Option<PathBuf>,
    /// The lens before the user changes it.
    saved_lens: preferences::Choice,
    sender: mpsc::Sender<Message>,
    receiver: mpsc::Receiver<Message>,
    #[cfg(target_os = "macos")]
    pub title_bar: Option<crate::title_bar::TitleBar>,
    /// Width to leave for the window's own buttons, when the bar is also the
    /// window's title bar.
    pub window_buttons: Option<f32>,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Result<Self, String> {
        // The design is dark, whatever theme the computer uses.
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|style| {
            use egui::TextStyle::{Body, Button, Heading, Small};
            for (text, size) in [(Small, 12.0), (Body, 14.0), (Button, 14.0), (Heading, 17.0)] {
                style.text_styles.insert(text, FontId::proportional(size));
            }
            style.visuals.weak_text_alpha = 0.8;
        });
        let (sender, receiver) = mpsc::channel();
        Ok(Self {
            ctx: ctx.clone(),
            icon: load_icon(ctx)?,
            renderer: Arc::new(Renderer::new()?),
            settings: Settings::default(),
            pictures: vec![Picture { id: 0, settings: Settings::default(), distortion: None }],
            current: 0,
            last_picture: 0,
            history: History::default(),
            loaded: None,
            import_id: 0,
            loading: false,
            exporting: None,
            analyzing: false,
            up: None,
            finding_up: false,
            distortion: None,
            camera: Preview::default(),
            small: HashMap::new(),
            panorama: Preview::default(),
            panorama_job: None,
            grabbed: None,
            frame_offset: None,
            advanced: false,
            larger: false,
            tilt_before_drag: 0.0,
            grid: false,
            editing_circle: false,
            circle_drag: None,
            choices: ExportChoices { png: false, quality: 90, location: false, all: false },
            export_dialog: false,
            notice: None,
            latest: None,
            check_updates: true,
            update: Update::Unknown,
            remembered: None,
            saved_lens: (Lens::default(), 180.0),
            sender,
            receiver,
            #[cfg(target_os = "macos")]
            title_bar: None,
            window_buttons: None,
        })
    }

    /// Uses the choices saved in this folder, and saves them there when they change.
    pub fn remember_in(&mut self, folder: PathBuf) {
        self.check_updates = preferences::check_updates(&folder);
        self.remembered = Some(folder);
    }

    /// Called once, on launch: checks for updates if the user allows it.
    pub fn look_for_updates(&mut self, latest: fn() -> Result<Version, String>) {
        self.latest = Some(latest);
        if self.check_updates {
            self.ask_for_latest(false);
        }
    }

    /// `asked` is whether the user asked for this check, and so wants to hear
    /// that it failed.
    fn ask_for_latest(&mut self, asked: bool) {
        let Some(latest) = self.latest else { return };
        self.update = Update::Checking;
        self.in_background(move || Message::Latest(asked, latest()));
    }

    fn set_check_updates(&mut self, check: bool) {
        self.check_updates = check;
        if let Some(folder) = &self.remembered
            && let Err(error) = preferences::save_check_updates(folder, check)
        {
            self.notice = Some(Err(format!("This choice could not be remembered: {error}")));
        }
    }

    /// The settings for a photo's lens: what the user chose for it before, else
    /// what is known about it, else the last choice for unnamed lenses.
    fn lens_for(&self, name: Option<&str>) -> preferences::Choice {
        let remembered = |name| preferences::lens(self.remembered.as_ref()?, name);
        let known = |name| Lens::known(name).map(|lens| (lens, 180.0));
        name.and_then(|name| remembered(Some(name)).or_else(|| known(name)))
            .or_else(|| remembered(None))
            .unwrap_or((Lens::default(), 180.0))
    }

    fn save_lens(&mut self) {
        let choice = (self.settings.lens, self.settings.covers);
        if self.saved_lens == choice {
            return;
        }
        self.saved_lens = choice;
        let name = self.loaded.as_ref().and_then(|l| l.lens.as_deref());
        if let Some(folder) = &self.remembered
            && let Err(error) = preferences::save_lens(folder, name, choice)
        {
            self.notice = Some(Err(format!("The lens could not be remembered: {error}")));
        }
    }

    pub fn pictures(&self) -> &[Picture] {
        &self.pictures
    }

    /// Brings `pictures` up to date with the one shown, and with the photo's
    /// settings, which they all share.
    fn sync(&mut self) {
        let picture = &mut self.pictures[self.current];
        (picture.settings, picture.distortion) = (self.settings, self.distortion);
        for picture in &mut self.pictures {
            picture.settings = picture.settings.with_photo_of(&self.settings);
        }
    }

    fn work(&mut self) -> Work {
        self.sync();
        Work { pictures: self.pictures.clone(), current: self.current }
    }

    fn show_picture(&mut self, index: usize) {
        self.current = index.min(self.pictures.len() - 1);
        let picture = self.pictures[self.current];
        (self.settings, self.distortion) = (picture.settings, picture.distortion);
        self.grabbed = None;
        self.frame_offset = None;
    }

    /// Adds a picture that starts like the one shown.
    fn add_picture(&mut self) {
        self.sync();
        self.last_picture += 1;
        self.pictures.push(Picture { id: self.last_picture, ..self.pictures[self.current] });
        self.show_picture(self.pictures.len() - 1);
    }

    fn remove_picture(&mut self) {
        if self.pictures.len() > 1 {
            self.sync();
            self.pictures.remove(self.current);
            self.show_picture(self.current);
        }
    }

    /// True while background work is running.
    pub fn busy(&self) -> bool {
        self.loading
            || self.exporting.is_some()
            || self.analyzing
            || self.finding_up
            || self.panorama_job.is_some()
    }

    /// The last thing reported to the user.
    pub fn notice(&self) -> Option<&Result<String, String>> {
        self.notice.as_ref()
    }

    fn in_background(&self, work: impl FnOnce() -> Message + Send + 'static) {
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            // Fails only if the app is closing.
            let _ = sender.send(work());
            ctx.request_repaint();
        });
    }

    pub fn import(&mut self, path: PathBuf) {
        self.import_id += 1;
        self.loading = true;
        self.notice = None;
        let (id, renderer, ctx) = (self.import_id, self.renderer.clone(), self.ctx.clone());
        self.in_background(move || {
            let result = import::load(&path).map(|pixels| {
                let (w, h) = geometry::fit(
                    pixels.width() as f32 / pixels.height() as f32,
                    pixels.width().min(2048) as f32,
                    pixels.height().min(2048) as f32,
                );
                let metadata = Metadata::read(&path);
                let small =
                    image::imageops::thumbnail(&pixels, (w as u32).max(1), (h as u32).max(1));
                Loaded {
                    detected: detect::find_circle(&pixels),
                    photo: Arc::new(renderer.upload(&pixels)),
                    name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                    thumbnail: ctx.load_texture("photo", to_egui(&small), TextureOptions::LINEAR),
                    lens: metadata.lens(),
                    gray: Arc::new(level::prepare(&pixels)),
                    metadata: Arc::new(metadata),
                }
            });
            Message::Loaded(id, result)
        });
    }

    fn ask_for_photo(&mut self) {
        let picked = rfd::FileDialog::new().add_filter("Images", import::EXTENSIONS).pick_file();
        if let Some(path) = picked {
            self.import(path);
        }
    }

    /// Saves the picture shown at full resolution, in the background.
    pub fn export(&mut self, path: PathBuf, options: Options) {
        self.sync();
        let path = options.format.fix_extension(&path);
        let done = format!("Saved to {}", path.display());
        self.save(vec![(self.pictures[self.current], path)], options, done);
    }

    /// Saves every picture in a folder, without replacing any file.
    pub fn export_all(&mut self, folder: &Path, options: Options) {
        let Some(loaded) = &self.loaded else { return };
        let name = loaded.name.clone();
        self.sync();
        let mut jobs: Vec<(Picture, PathBuf)> = Vec::new();
        for (i, picture) in self.pictures.iter().enumerate() {
            let name = format!("{}_{}", picture.settings.export_name(&name), i + 1);
            jobs.push((*picture, export::free_path(folder, &name, options.format)));
        }
        let done = format!("Saved {} pictures in {}", jobs.len(), folder.display());
        self.save(jobs, options, done);
    }

    fn save(&mut self, jobs: Vec<(Picture, PathBuf)>, options: Options, done: String) {
        let Some(loaded) = &self.loaded else { return };
        self.exporting = Some((1, jobs.len()));
        self.notice = None;
        let (photo, metadata) = (loaded.photo.clone(), loaded.metadata.clone());
        let (renderer, sender, ctx) = (self.renderer.clone(), self.sender.clone(), self.ctx.clone());
        self.in_background(move || {
            let exif = metadata.to_exif(options.location);
            for (i, (picture, path)) in jobs.iter().enumerate() {
                let _ = sender.send(Message::Exporting(i + 1));
                ctx.request_repaint();
                let saved = picture
                    .settings
                    .render_export(&renderer, &photo, picture.distortion)
                    .and_then(|image| export::save(&image, options.format, exif.clone(), path));
                if let Err(error) = saved {
                    let before = if i > 0 { format!("Only {i} of {} were saved. ", jobs.len()) } else { String::new() };
                    return Message::Exported(Err(before + &error));
                }
            }
            Message::Exported(Ok(done))
        });
    }

    fn receive(&mut self) {
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Message::Loaded(id, result) if id == self.import_id => {
                    self.loading = false;
                    match result {
                        Ok(loaded) => {
                            // Without a detected circle, show where to set it.
                            self.settings.circle = Some(
                                loaded.detected.unwrap_or_else(|| {
                                    Circle::for_image(loaded.photo.size.0, loaded.photo.size.1)
                                }),
                            );
                            (self.settings.lens, self.settings.covers) = self.lens_for(loaded.lens.as_deref());
                            self.saved_lens = (self.settings.lens, self.settings.covers);
                            self.advanced |= loaded.detected.is_none();
                            self.loaded = Some(loaded);
                            self.editing_circle = false;
                            self.circle_drag = None;
                            self.grabbed = None;
                            self.frame_offset = None;
                            self.distortion = None;
                            self.analyzing = false;
                            self.panorama_job = None;
                            self.camera = Preview::default();
                            self.panorama = Preview::default();
                            self.small.clear();
                            self.up = None;
                            self.finding_up = false;
                            // A new photo starts with one picture, set up like
                            // the last one.
                            self.last_picture += 1;
                            self.pictures = vec![Picture { id: self.last_picture, settings: self.settings, distortion: None }];
                            self.current = 0;
                            let work = self.work();
                            self.history.restart(work);
                        }
                        Err(error) => self.notice = Some(Err(error)),
                    }
                }
                Message::Analyzed(id, picture, result) if id == self.import_id => {
                    self.analyzing = false;
                    self.sync();
                    // Another picture may be shown by now, or this one removed.
                    if let Some(picture) = self.pictures.iter_mut().find(|p| p.id == picture) {
                        match result {
                            Ok(distortion) if picture.settings.correct => {
                                picture.distortion = Some(distortion);
                            }
                            Ok(_) => {}
                            Err(error) => {
                                picture.settings.correct = false;
                                self.notice = Some(Err(error));
                            }
                        }
                    }
                    let picture = self.pictures[self.current];
                    (self.settings, self.distortion) = (picture.settings, picture.distortion);
                }
                Message::Up(id, key, up) if id == self.import_id => {
                    self.finding_up = false;
                    self.up = Some((key, up));
                }
                Message::Panorama(id, key, result) if id == self.import_id => {
                    self.panorama_job = None;
                    match result {
                        Ok(image) => self.panorama.set(&self.ctx, key, &image),
                        Err(error) => {
                            // Remember the attempt so it is not repeated forever.
                            self.panorama.key = Some(key);
                            self.notice = Some(Err(error));
                        }
                    }
                }
                Message::Latest(asked, result) => {
                    self.update = match result {
                        Ok(latest) if latest > Version::current() => Update::Available(latest),
                        Ok(_) => Update::UpToDate,
                        Err(_) if asked => Update::Failed,
                        Err(_) => Update::Unknown,
                    };
                }
                Message::Exporting(picture) => {
                    if let Some((current, _)) = &mut self.exporting {
                        *current = picture;
                    }
                }
                Message::Exported(result) => {
                    self.exporting = None;
                    self.notice = Some(result);
                }
                _ => {}
            }
        }
    }

    /// Keeps `zenith` right for the photo's settings, if a picture needs it.
    fn find_up(&mut self, ui: &Ui) {
        let Some(loaded) = &self.loaded else { return };
        if !self.settings.level && !self.pictures.iter().any(|p| p.settings.level) {
            return;
        }
        let key = (self.settings.fisheye(loaded.photo.size), self.settings.pointed);
        match self.up {
            Some((found, up)) if found == key => {
                self.settings.zenith = up.unwrap_or(key.1.zenith());
            }
            // Not again and again while a slider moves.
            _ if self.finding_up || ui.input(|i| i.pointer.any_down()) => {}
            _ => {
                self.finding_up = true;
                let (id, gray, width) = (self.import_id, loaded.gray.clone(), loaded.photo.size.0);
                self.in_background(move || {
                    Message::Up(id, key, level::find(&gray, width, key.0, key.1))
                });
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.receive();
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        if let Some(path) = dropped {
            self.import(path);
        }
        self.keys(ui);
        self.find_up(ui);

        egui::Panel::top("bar")
            .exact_size(BAR_HEIGHT)
            .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(egui::Margin::symmetric(20, 0)))
            .show(ui, |ui| self.top_bar(ui));
        if self.notice.is_some() {
            egui::Panel::bottom("notice").show(ui, |ui| self.notice_bar(ui));
        }
        if self.loaded.is_some() && !self.larger {
            egui::Panel::bottom("controls")
                .frame(egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(0, 12)))
                .show(ui, |ui| self.controls(ui));
            if self.pictures.len() > 1 && !self.editing_circle {
                egui::Panel::bottom("pictures")
                    .exact_size(SMALL_HEIGHT + 20.0)
                    .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(egui::Margin::symmetric(MARGIN as i8, 8)))
                    .show(ui, |ui| self.picture_strip(ui));
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK))
            .show(ui, |ui| self.workspace(ui));
        self.export_window();

        if self.loaded.is_some() {
            let (held, now) = ui.input(|i| (i.pointer.any_down(), i.time));
            self.save_lens();
            let work = self.work();
            if self.history.observe(work, held, now) {
                self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    fn keys(&mut self, ui: &Ui) {
        self.undo_keys(ui);
        // A button reached with the Tab key, or a window, comes first.
        let taken = ui.memory(|m| m.focused().is_some()) || self.export_dialog;
        if self.loaded.is_none() || self.editing_circle || taken {
            return;
        }
        use egui::{Key, Modifiers};
        let pressed = |modifiers, key| ui.input_mut(|i| i.count_and_consume_key(modifiers, key)) as f32;
        if pressed(Modifiers::NONE, Key::Space) > 0.0 {
            self.larger = !self.larger;
        }
        if self.larger && pressed(Modifiers::NONE, Key::Escape) > 0.0 {
            self.larger = false;
        }
        // Shift first: the plain keys would also match it.
        for (modifiers, size) in [(Modifiers::SHIFT, 10.0 * STEP), (Modifiers::NONE, STEP)] {
            let way = |more, less| (pressed(modifiers, more) - pressed(modifiers, less)) * size;
            let step = [way(Key::ArrowRight, Key::ArrowLeft), way(Key::ArrowUp, Key::ArrowDown)];
            let s = &mut self.settings;
            match s.mode {
                _ if step == [0.0; 2] => {}
                Mode::VirtualCamera => s.nudge(step),
                Mode::Panorama => {
                    let limit = geometry::PANORAMA_TILT_LIMIT;
                    let turn = step[1] * s.panorama_fov / 2.0;
                    s.panorama_tilt = (s.panorama_tilt + turn).clamp(-limit, limit);
                }
            }
        }
    }

    fn undo_keys(&mut self, ui: &Ui) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let redo = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
        let undo = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
        // Redo first: the undo shortcut would also match it.
        if ui.input_mut(|i| i.consume_shortcut(&redo)) {
            self.redo();
        } else if ui.input_mut(|i| i.consume_shortcut(&undo)) {
            self.undo();
        }
    }

    pub fn undo(&mut self) {
        if let Some(work) = self.history.undo() {
            self.restore(work);
        }
    }

    pub fn redo(&mut self) {
        if let Some(work) = self.history.redo() {
            self.restore(work);
        }
    }

    fn restore(&mut self, work: Work) {
        self.pictures = work.pictures;
        self.show_picture(work.current);
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        // No buttons: the window has its own title bar, or is in full screen.
        let buttons = self.window_buttons.filter(|width| *width > 0.0);
        if buttons.is_some() {
            // Under the buttons and the text, so those come first.
            let bar = ui.interact(ui.max_rect(), ui.scope_id().with("move"), egui::Sense::click_and_drag());
            if bar.double_clicked() {
                let zoomed = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!zoomed));
            } else if bar.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
        }
        ui.horizontal_centered(|ui| {
            if let Some(width) = buttons {
                ui.add_space(width / ui.ctx().zoom_factor() - 8.0);
            }
            let button = |text: &str| {
                egui::Button::new(text).fill(Color32::from_gray(45)).min_size(vec2(0.0, 30.0))
                    // Or dragging from a button would move the window.
                    .sense(Sense::click_and_drag())
            };
            ui.add(egui::Image::new((self.icon.id(), Vec2::splat(ICON_SIZE))).alt_text("App icon"));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(TITLE).size(18.0).strong()).selectable(false));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let version = ui
                    .add(button(VERSION).fill(Color32::TRANSPARENT))
                    .on_hover_text("Updates");
                egui::Popup::menu(&version)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        let mut check = self.check_updates;
                        if ui.checkbox(&mut check, "Check for updates when the app opens").changed() {
                            self.set_check_updates(check);
                        }
                        ui.horizontal(|ui| {
                            let idle = self.update != Update::Checking;
                            if ui.add_enabled(idle, egui::Button::new("Check now")).clicked() {
                                self.ask_for_latest(true);
                            }
                            match self.update {
                                Update::Unknown => {}
                                Update::Checking => _ = ui.weak("Checking..."),
                                Update::UpToDate => _ = ui.weak("You have the latest version."),
                                Update::Available(version) => _ = ui.weak(format!("v{version} is available.")),
                                Update::Failed => _ = ui.weak("Could not check. Are you online?"),
                            }
                        });
                    });
                ui.add_space(4.0);
                let ready = self.loaded.is_some() && self.exporting.is_none() && !self.loading;
                if ui.add_enabled(ready, button("Export Image")).clicked() {
                    self.export_dialog = true;
                    self.choices.all = false;
                }
                if ui.add_enabled(!self.loading, button("Import Image")).clicked() {
                    self.ask_for_photo();
                }
                if let Update::Available(version) = self.update {
                    let update = ui.add(button(&format!("Update to v{version}")).fill(UPDATE_BLUE));
                    if update.on_hover_text("Opens the download page in your browser").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(updates::PAGE));
                    }
                }
            });
        });
    }

    fn notice_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let mut close = false;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.button("Dismiss").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let text = match &self.notice {
                        Some(Ok(text)) => RichText::new(text),
                        Some(Err(text)) => RichText::new(text).color(ui.visuals().error_fg_color),
                        None => return,
                    };
                    ui.add(egui::Label::new(text).truncate());
                });
            });
            if close {
                self.notice = None;
            }
        });
    }

    /// The photo's side of the window and the picture's. They get the same
    /// height when the picture is 4:3.
    fn sides(&self, area: Rect) -> (Rect, Rect) {
        let area = area.shrink2(vec2(MARGIN, 0.0));
        let share = if self.settings.mode == Mode::Panorama { 0.25 } else { 3.0 / 7.0 };
        let width = ((area.width() - MARGIN) * share).max(PHOTO_SIDE);
        let (left, rest) = area.split_left_right_at_x(area.left() + width);
        (left, rest.with_min_x(rest.left() + MARGIN))
    }

    /// Controls for the photo at the left, for the picture at the right.
    fn controls(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 8.0;
        let (left, right) = self.sides(ui.available_rect_before_wrap());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(MARGIN);
            for (width, photo) in [(left.width(), true), (right.width(), false)] {
                ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.set_width(width);
                    match self.settings.mode {
                        _ if photo => self.photo_controls(ui),
                        _ if self.editing_circle => {}
                        Mode::VirtualCamera => self.camera_controls(ui),
                        Mode::Panorama => self.panorama_controls(ui),
                    }
                });
                ui.add_space(MARGIN);
            }
        });
    }

    fn photo_controls(&mut self, ui: &mut Ui) {
        if !self.editing_circle {
            ui.horizontal(|ui| {
                let advanced = egui::Button::new("Advanced").selected(self.advanced);
                if ui.add(advanced).on_hover_text("More settings for the photo and the picture").clicked() {
                    self.advanced = !self.advanced;
                }
                if ui.button("Re-center").on_hover_text("Point back at the middle of the photo").clicked() {
                    self.settings.rotation = [0.0; 2];
                    self.settings.edge = EdgeAim::new(self.settings.edge.side);
                    self.settings.roll = 0.0;
                    self.settings.panorama_tilt = 0.0;
                }
                if ui.button("Add Picture").on_hover_text("Make another picture from this photo").clicked() {
                    self.add_picture();
                }
            });
        }
        if self.advanced || self.editing_circle {
            self.circle_controls(ui);
        }
        if self.advanced && !self.editing_circle {
            self.lens_controls(ui);
            let rotation = &mut self.settings.image_rotation;
            let value = format!("{rotation:.0}°");
            row(ui, "Turn Photo", &value, |ui| {
                resettable_slider(ui, "Turn Photo", rotation, -180.0, 180.0, 0.0);
            });
            if ui.button("Reset All").on_hover_text("Everything except the circle and the lens").clicked() {
                self.settings = Settings { mode: self.settings.mode, ..Default::default() }
                    .with_photo_of(&Settings { image_rotation: 0.0, ..self.settings });
                self.distortion = None;
            }
        }
    }

    fn circle_controls(&mut self, ui: &mut Ui) {
        let Some(loaded) = &self.loaded else { return };
        let size = loaded.photo.size;
        let mut circle = self.settings.circle_for(size);
        let status = if loaded.detected == Some(circle) {
            "Circle found automatically"
        } else if loaded.detected.is_none() && circle == Circle::for_image(size.0, size.1) {
            "Circle not found: please adjust it"
        } else {
            "Circle set by hand"
        };
        ui.horizontal(|ui| {
            ui.weak(status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.editing_circle && ui.button("Adjust Circle").clicked() {
                    self.editing_circle = true;
                }
                let automatic = loaded.detected.filter(|&c| c != circle);
                if let Some(detected) = automatic && ui.button("Automatic").clicked() {
                    circle = detected;
                }
            });
        });
        let (min, max) = Circle::radius_range(size);
        row(ui, "Circle Size", "", |ui| {
            slider(ui, "Circle Size", &mut circle.radius, min, max);
        });
        self.settings.circle = Some(circle);
    }

    fn lens_controls(&mut self, ui: &mut Ui) {
        row(ui, "Lens Type", "", |ui| {
            egui::ComboBox::from_id_salt("lens")
                .width(ui.available_width())
                .selected_text(self.settings.lens.label())
                .show_ui(ui, |ui| {
                    for lens in Lens::ALL {
                        ui.selectable_value(&mut self.settings.lens, lens, lens.label());
                    }
                })
                .response
                .on_hover_text("If straight lines look bent with Straight Lines, try another type");
        });
        let s = &mut self.settings;
        s.covers = s.covers.min(s.lens.covers_max());
        let value = format!("{:.0}°", s.covers);
        row(ui, "Lens Covers", &value, |ui| {
            let help = "What the lens sees from edge to edge. Most fisheye lenses see 180°";
            resettable_slider(ui, "Lens Covers", &mut s.covers, geometry::COVERS_MIN, s.lens.covers_max(), 180.0)
                .on_hover_text(help);
        });
        s.covers = s.covers.round();
        let name = self.loaded.as_ref().and_then(|l| l.lens.as_deref());
        if let Some(name) = name {
            let text = if Lens::known(name) == Some(self.settings.lens) && self.settings.covers == 180.0 {
                format!("Right for the {name}")
            } else {
                format!("Remembered for the {name}")
            };
            ui.add(egui::Label::new(RichText::new(text).small().weak()).truncate());
        }
    }

    fn camera_controls(&mut self, ui: &mut Ui) {
        let (fov, aspect) = (self.settings.camera_fov(), self.settings.camera_aspect());
        let s = &mut self.settings;
        let value = format!("{:.0}mm", s.focal_length);
        row(ui, "Zoom", &value, |ui| {
            let [across, down] = geometry::coverage(s.projection, fov, aspect);
            logarithmic_slider(ui, "Zoom", &mut s.focal_length, geometry::FOCAL_MIN, geometry::FOCAL_MAX)
                .on_hover_text(format!(
                    "Like this lens on a full-frame camera. Covers {across:.0}° x {down:.0}°"
                ));
        });
        row(ui, "Shape", "", |ui| {
            for a in AspectRatio::ALL {
                ui.selectable_value(&mut s.aspect, a, a.label());
            }
            ui.separator();
            for o in Orientation::ALL {
                ui.selectable_value(&mut s.orientation, o, o.label());
            }
        });
        // Keeping lines upright has its own way of staying level.
        if !s.slides() {
            row(ui, "Horizon", "", |ui| {
                let help = "Keeps the picture upright wherever you aim, using the vertical lines in the photo";
                ui.checkbox(&mut s.level, "Keep Level").on_hover_text(help);
                if s.level {
                    ui.separator();
                    for pointed in Pointed::ALL {
                        ui.selectable_value(&mut s.pointed, pointed, pointed.label())
                            .on_hover_text("Where the camera pointed when it took the photo");
                    }
                }
            });
            if s.level && matches!(self.up, Some((_, None))) {
                row(ui, "", "", |ui| {
                    let help = "This assumes the camera was held straight. To adjust the picture, use Tilt, under Advanced";
                    ui.weak("No vertical lines found in the photo").on_hover_text(help);
                });
            }
        }
        if !self.advanced {
            return;
        }
        let value = format!("{:.1}°", s.roll);
        row(ui, "Tilt", &value, |ui| {
            resettable_slider(ui, "Tilt", &mut s.roll, -45.0, 45.0, 0.0);
        });
        row(ui, "Style", "", |ui| {
            for (projection, label, help) in [
                (Projection::Straight, "Straight Lines", "Draws like an ordinary lens"),
                (Projection::Natural, "Natural", "Keeps shapes natural and bends straight lines"),
            ] {
                ui.selectable_value(&mut s.projection, projection, label).on_hover_text(help);
            }
        });
        if s.projection == Projection::Natural {
            self.correction_controls(ui);
            return;
        }
        row(ui, "", "", |ui| {
            let mut upright = s.upright;
            ui.checkbox(&mut upright, "Keep Lines Upright").on_hover_text(
                "Slides the frame along the edge of the photo instead of tilting the camera",
            );
            s.set_upright(upright);
            if s.edge.height.is_some() && upright {
                let button = ui.button("Touch Border");
                if button.on_hover_text("Put the photo's edge on the picture's border").clicked() {
                    s.edge.height = None;
                }
            }
        });
        if s.slides() {
            row(ui, "Photo's Edge", "", |ui| {
                for (side, label) in [
                    (Side::Bottom, "Bottom"),
                    (Side::Left, "Left"),
                    (Side::Right, "Right"),
                    (Side::Top, "Top"),
                ] {
                    if ui.selectable_label(s.edge.side == side, label).clicked() {
                        s.edge = EdgeAim::new(side);
                    }
                }
            });
        }
    }

    fn correction_controls(&mut self, ui: &mut Ui) {
        row(ui, "", "", |ui| {
            if ui.checkbox(&mut self.settings.correct, "AI Rectilinear Processing").changed() {
                self.distortion = None;
            }
        });
        if self.settings.correct {
            let strength = &mut self.settings.strength;
            let value = format!("{:+.0}%", *strength * 100.0);
            row(ui, "Strength", &value, |ui| {
                slider(ui, "Correction Strength", strength, correction::STRENGTH_MIN, correction::STRENGTH_MAX);
            });
        }
    }

    fn panorama_controls(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        let value = format!("{:.0}°", s.panorama_fov);
        row(ui, "Height", &value, |ui| {
            slider(ui, "Height", &mut s.panorama_fov, geometry::PANORAMA_FOV_MIN, geometry::PANORAMA_FOV_MAX);
        });
        s.panorama_fov = s.panorama_fov.round();
        let value = format!("{:.0}°", s.panorama_tilt);
        row(ui, "Look Up", &value, |ui| {
            let limit = geometry::PANORAMA_TILT_LIMIT;
            resettable_slider(ui, "Look Up", &mut s.panorama_tilt, -limit, limit, 0.0);
        });
    }

    /// Size of the picture to save, if known.
    fn export_size(&self) -> Option<String> {
        let (loaded, limit) = (self.loaded.as_ref()?, self.renderer.max_size());
        if self.settings.mode == Mode::VirtualCamera {
            let (w, h) = geometry::full_resolution(self.settings.camera_aspect(), loaded.photo.size, limit);
            return Some(format!("Exports at {w} x {h}"));
        }
        // The exact width depends on how much black gets cropped.
        let height = panorama::full_height(loaded.photo.size.0, self.settings.panorama_fov, limit);
        let width = height as f32 * self.panorama.texture.as_ref()?.aspect_ratio();
        Some(format!("Exports at about {width:.0} x {height}"))
    }

    /// The photo and the picture side by side, or whatever replaces them.
    fn workspace(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        if self.loaded.is_none() {
            self.drop_area(ui, area);
        } else if area.is_positive() {
            let (header, below) = area.split_top_bottom_at_y(area.top() + 48.0);
            let below = below.with_max_y(below.bottom() - MARGIN);
            if self.editing_circle {
                let header = header.shrink2(vec2(MARGIN, 0.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(RichText::new("Adjust Circle").strong());
                        ui.weak("Drag inside to move, drag the edge to resize");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Finish").clicked() {
                                self.editing_circle = false;
                            }
                        });
                    });
                });
                self.circle_editor(ui, below);
            } else {
                let ((left, right), (photo, picture)) = (self.sides(header), self.sides(below));
                let picture = if self.larger { below.shrink2(vec2(MARGIN, 0.0)) } else { picture };
                self.headers(ui, left, right);
                match self.settings.mode {
                    Mode::VirtualCamera => self.camera_result(ui, picture),
                    Mode::Panorama => self.panorama_result(ui, picture),
                }
                // After the picture, whose dragging moves the frame.
                if !self.larger {
                    self.photo_view(ui, photo);
                }
            }
            if ui.input(|i| !i.raw.hovered_files.is_empty()) {
                let stroke = Stroke::new(3.0, DROP_BLUE);
                ui.painter().rect_stroke(area, CornerRadius::ZERO, stroke, egui::StrokeKind::Inside);
            }
        }
        self.progress(ui, area);
    }

    fn headers(&mut self, ui: &mut Ui, left: Rect, right: Rect) {
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.horizontal_centered(|ui| {
                let title = if self.larger { "Larger View" } else { "Photo" };
                ui.add(egui::Label::new(RichText::new(title).strong()));
                ui.add(egui::Label::new(RichText::new(match self.settings.mode {
                    _ if self.larger => "Press Space to see the photo again",
                    Mode::VirtualCamera => "Drag the frame, or click to aim",
                    Mode::Panorama => "The lines show what is unrolled",
                }).weak()).truncate());
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
            ui.horizontal_centered(|ui| {
                for (mode, label) in
                    [(Mode::VirtualCamera, "Virtual Camera"), (Mode::Panorama, "Panorama")]
                {
                    ui.selectable_value(&mut self.settings.mode, mode, label);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let larger = egui::Button::new("Larger").selected(self.larger);
                    if ui.add(larger).on_hover_text("Shows only the picture (Space)").clicked() {
                        self.larger = !self.larger;
                    }
                    ui.checkbox(&mut self.grid, "Grid");
                    if let Some(size) = self.export_size() {
                        ui.add(egui::Label::new(RichText::new(size).weak()).truncate());
                    }
                });
            });
        });
    }

    /// Shown until there is a photo.
    fn drop_area(&mut self, ui: &mut Ui, area: Rect) {
        let radius = (area.size().min_elem() * 0.36).max(1.0);
        let circle = Rect::from_center_size(area.center(), Vec2::splat(radius * 2.0));
        let response = ui.interact(circle, ui.scope_id().with("drop"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Open a photo"));
        let dropping = ui.input(|i| !i.raw.hovered_files.is_empty());
        let weak = ui.visuals().weak_text_color();
        let line = if dropping || response.hovered() { DROP_BLUE } else { weak };
        let points: Vec<Pos2> = (0..=180)
            .map(|i| area.center() + Vec2::angled(i as f32 / 180.0 * std::f32::consts::TAU) * radius)
            .collect();
        let painter = ui.painter();
        painter.circle_filled(area.center(), radius, Color32::from_gray(if dropping { 30 } else { 16 }));
        painter.add(egui::Shape::dashed_line(&points, Stroke::new(1.5, line), 7.0, 6.0));
        for (y, text, size, colour) in [
            (-16.0, "Drop a round fisheye photo here", 20.0, Color32::WHITE),
            (12.0, "or click to choose one", 15.0, weak),
            (44.0, import::FORMATS, 12.0, weak),
        ] {
            painter.text(area.center() + vec2(0.0, y), Align2::CENTER_CENTER, text, FontId::proportional(size), colour);
        }
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !self.loading {
            self.ask_for_photo();
        }
    }

    /// The round photo with the captured area outlined. Dragging it aims.
    fn photo_view(&mut self, ui: &mut Ui, area: Rect) {
        let rect = fit_rect(area, 1.0);
        let radius = rect.width() / 2.0;
        let camera = self.settings.mode == Mode::VirtualCamera;
        let sense = if camera { Sense::click_and_drag() } else { Sense::hover() };
        let response = ui.interact(rect, ui.scope_id().with("photo"), sense);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Round photo"));
        if camera {
            self.aim_on_photo(&response, rect);
            self.zoom_camera(ui, &response);
            drag_cursor(&response);
        }

        let Some(loaded) = &self.loaded else { return };
        let (size, circle) = (loaded.photo.size, self.settings.circle_for(loaded.photo.size));
        let painter = ui.painter().with_clip_rect(rect.expand(2.0));
        painter.circle_filled(rect.center(), radius, Color32::from_gray(16));
        painter.add(round_photo(&loaded.thumbnail, size, circle, self.settings.image_rotation, rect));
        painter.circle_stroke(rect.center(), radius, Stroke::new(1.5, Color32::from_gray(70)));
        let on_screen = |direction: Vec3| {
            rect.center() + Vec2::from(self.settings.place(direction)) * (radius - 1.0)
        };
        let outline = |settings: &Settings, stroke: Stroke| {
            for line in captured_outline(settings) {
                painter.line(line.iter().map(|&p| on_screen(p)).collect(), stroke);
            }
        };
        let number = |i: usize, settings: &Settings, colour: Color32| {
            if settings.mode == Mode::VirtualCamera {
                let middle = on_screen(settings.camera_view().dome_point_at([0.0; 2]));
                painter.circle_filled(middle, 10.0, Color32::from_gray(25));
                painter.text(middle, Align2::CENTER_CENTER, i + 1, FontId::proportional(13.0), colour);
            }
        };
        // The other pictures, then the one shown on top.
        for (i, other) in self.pictures.iter().enumerate().filter(|(i, _)| *i != self.current) {
            let settings = other.settings.with_photo_of(&self.settings);
            outline(&settings, Stroke::new(1.5, Color32::from_white_alpha(150)));
            number(i, &settings, Color32::WHITE);
        }
        outline(&self.settings, Stroke::new(2.5, RED));
        if self.pictures.len() > 1 {
            number(self.current, &self.settings, RED);
        }
    }

    /// The pictures made from this photo, to choose from.
    fn picture_strip(&mut self, ui: &mut Ui) {
        self.sync();
        let mut chosen = None;
        ui.horizontal_centered(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ready = self.exporting.is_none() && !self.loading;
                if ui.add_enabled(ready, egui::Button::new("Export All")).clicked() {
                    self.export_dialog = true;
                    self.choices.all = true;
                }
                if ui.button("Remove").on_hover_text("Remove the picture shown").clicked() {
                    self.remove_picture();
                }
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    egui::ScrollArea::horizontal().show(ui, |ui| {
                        for (i, picture) in self.pictures.clone().into_iter().enumerate() {
                            if self.small_picture(ui, i, &picture).clicked() {
                                chosen = Some(i);
                            }
                        }
                    });
                });
            });
        });
        if let Some(i) = chosen {
            self.show_picture(i);
        }
    }

    fn small_picture(&mut self, ui: &mut Ui, i: usize, picture: &Picture) -> egui::Response {
        let settings = picture.settings;
        let old = self.small.get(&picture.id).and_then(|p| p.texture.as_ref()).map(|t| t.aspect_ratio());
        let aspect = match settings.mode {
            Mode::VirtualCamera => settings.camera_aspect(),
            Mode::Panorama => old.unwrap_or(4.0),
        };
        let (rect, response) =
            ui.allocate_exact_size(vec2(SMALL_HEIGHT * aspect.min(4.0), SMALL_HEIGHT), Sense::click());
        let name = format!("Picture {}", i + 1);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let size = pixels(ui, rect.size());
        let key = PreviewKey { settings, distortion: picture.distortion, size };
        // Panoramas take longer, so they wait for the end of a drag.
        let ready = settings.mode == Mode::VirtualCamera || !ui.input(|i| i.pointer.any_down());
        let preview = self.small.entry(picture.id).or_default();
        // The size of a panorama's preview follows from the preview itself.
        let current = preview.key.is_some_and(|old| {
            old == PreviewKey { size: if settings.mode == Mode::Panorama { old.size } else { size }, ..key }
        });
        if let (false, true, Some(loaded)) = (current, ready, &self.loaded) {
            let image = match settings.mode {
                Mode::VirtualCamera => settings.render_camera(&self.renderer, &loaded.photo, size).map(|image| {
                    match picture.distortion {
                        Some(d) if settings.corrects() => correction::apply(&image, d, settings.strength),
                        _ => image,
                    }
                }),
                Mode::Panorama => {
                    let height = panorama::preview_height(settings.panorama_fov, size.1 as f32 * 4.0, size.1 as f32);
                    settings.render_panorama(&self.renderer, &loaded.photo, height)
                }
            };
            match image {
                Ok(image) => preview.set(&self.ctx, key, &image),
                Err(error) => {
                    preview.key = Some(key);
                    self.notice = Some(Err(error));
                }
            }
        }
        let preview = &self.small[&picture.id];
        if let Some(texture) = &preview.texture {
            paint_image(ui.painter(), texture, fit_rect(rect, texture.aspect_ratio()));
        }
        let (stroke, colour) = if i == self.current {
            (Stroke::new(2.5, RED), RED)
        } else if response.hovered() {
            (Stroke::new(1.5, Color32::WHITE), Color32::WHITE)
        } else {
            (Stroke::new(1.0, Color32::from_gray(90)), Color32::WHITE)
        };
        ui.painter().rect_stroke(rect, CornerRadius::ZERO, stroke, egui::StrokeKind::Inside);
        let corner = rect.left_top() + Vec2::splat(12.0);
        ui.painter().circle_filled(corner, 8.0, Color32::from_black_alpha(170));
        ui.painter().text(corner, Align2::CENTER_CENTER, i + 1, FontId::proportional(12.0), colour);
        response
    }

    /// Dragging from inside the frame moves it along; pressing elsewhere first
    /// brings it under the pointer.
    fn aim_on_photo(&mut self, response: &egui::Response, rect: Rect) {
        let radius = rect.width() / 2.0;
        let place = |p: Pos2| (p - rect.center()) / radius;
        if response.is_pointer_button_down_on() && self.frame_offset.is_none()
            && let Some(pressed) = self.ctx.input(|i| i.pointer.press_origin())
        {
            let (view, place) = (self.settings.camera_view(), place(pressed));
            let inside = view.project_dome_point(self.settings.direction(place.into())).is_some_and(|[x, y]| {
                x.abs() < self.settings.camera_aspect() && y.abs() < 1.0
            });
            let middle = Vec2::from(self.settings.place(view.dome_point_at([0.0; 2])));
            self.frame_offset = Some(if inside { middle - place } else { Vec2::ZERO });
            if !inside {
                self.settings.look_at(self.settings.direction(place.into()));
            }
        }
        if response.dragged()
            && let (Some(offset), Some(pointer)) = (self.frame_offset, response.interact_pointer_pos())
        {
            self.settings.look_at(self.settings.direction((place(pointer) + offset).into()));
        }
        if !response.is_pointer_button_down_on() {
            self.frame_offset = None;
        }
    }

    /// Turns the camera so the point under the pointer when the drag started
    /// stays under it.
    fn drag_picture(&mut self, response: &egui::Response, rect: Rect) {
        let view = self.settings.camera_view();
        if response.drag_started() {
            let start = self.ctx.input(|i| i.pointer.press_origin());
            self.grabbed = start.map(|p| view.dome_point_at(from_screen(rect, p)));
        }
        if response.dragged()
            && let (Some(point), Some(pointer)) = (self.grabbed, response.interact_pointer_pos())
        {
            self.settings.bring(&view, point, from_screen(rect, pointer));
        }
        if response.drag_stopped() {
            self.grabbed = None;
        }
    }

    /// Scrolling up zooms in.
    fn zoom_camera(&mut self, ui: &Ui, response: &egui::Response) {
        self.settings.focal_length = (self.settings.focal_length * zoom(ui, response))
            .clamp(geometry::FOCAL_MIN, geometry::FOCAL_MAX);
    }

    fn correct_when_ready(&mut self) {
        if let (true, None, false, Some(loaded)) =
            (self.settings.corrects(), self.distortion, self.analyzing, &self.loaded)
        {
            self.analyzing = true;
            let (id, picture, settings) = (self.import_id, self.pictures[self.current].id, self.settings);
            let (renderer, photo) = (self.renderer.clone(), loaded.photo.clone());
            self.in_background(move || Message::Analyzed(id, picture, settings.analyze(&renderer, &photo)));
        }
    }

    fn progress(&mut self, ui: &mut Ui, area: Rect) {
        let message = if self.loading {
            "Loading Image...".to_owned()
        } else if let Some((picture, count)) = self.exporting {
            if count > 1 {
                format!("Exporting {picture} of {count} at Full Resolution...")
            } else {
                "Exporting at Full Resolution...".to_owned()
            }
        } else {
            return;
        };
        ui.painter().rect_filled(area, CornerRadius::ZERO, Color32::from_black_alpha(80));
        let window = Rect::from_center_size(area.center(), vec2(280.0, 100.0));
        ui.painter().rect_filled(window, CornerRadius::same(10), ui.visuals().panel_fill);
        ui.scope_builder(egui::UiBuilder::new().max_rect(window.shrink(18.0)), |ui| {
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                ui.label(message);
            });
        });
    }

    fn circle_editor(&mut self, ui: &mut Ui, area: Rect) {
        let Some(loaded) = &self.loaded else { return };
        let size = loaded.photo.size;
        // Leave room, as the circle can reach beyond the photo.
        let rect = fit_rect(area.shrink(40.0), size.0 as f32 / size.1 as f32);
        let painter = ui.painter().with_clip_rect(area);
        paint_image(&painter, &loaded.thumbnail, rect);

        let scale = rect.width() / size.0 as f32;
        let mut circle = self.settings.circle_for(size);
        let on_photo = |p: Pos2| [(p.x - rect.min.x) / scale, (p.y - rect.min.y) / scale];
        let to_center = |c: &Circle, p: [f32; 2]| (p[0] - c.center[0]).hypot(p[1] - c.center[1]);
        let grab = |p: Pos2| {
            let p = on_photo(p);
            let from_edge = circle.radius - to_center(&circle, p);
            if from_edge.abs() * scale < EDGE_GRAB {
                Some(CircleDrag::Resize(from_edge))
            } else if from_edge > 0.0 {
                Some(CircleDrag::Move([circle.center[0] - p[0], circle.center[1] - p[1]]))
            } else {
                None
            }
        };

        let response = ui.interact(area, ui.scope_id().with("circle"), Sense::drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Circle editor"));
        if response.drag_started() {
            self.circle_drag = ui.input(|i| i.pointer.press_origin()).and_then(grab);
        }
        let hovered = response.hover_pos().and_then(grab);
        match self.circle_drag.or(hovered) {
            Some(CircleDrag::Move(_)) => ui.ctx().set_cursor_icon(CursorIcon::Move),
            Some(CircleDrag::Resize(_)) => ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe),
            None => {}
        }
        if let (Some(drag), Some(pointer)) = (self.circle_drag, response.interact_pointer_pos()) {
            let p = on_photo(pointer);
            match drag {
                CircleDrag::Move(offset) => {
                    circle.center = [
                        (p[0] + offset[0]).clamp(0.0, size.0 as f32),
                        (p[1] + offset[1]).clamp(0.0, size.1 as f32),
                    ];
                }
                CircleDrag::Resize(offset) => {
                    let (min, max) = Circle::radius_range(size);
                    circle.radius = (to_center(&circle, p) + offset).clamp(min, max);
                }
            }
            self.settings.circle = Some(circle);
        }
        if response.drag_stopped() {
            self.circle_drag = None;
        }
        paint_circle(&painter, rect, size, circle, 2.0);
        let center = rect.min + vec2(circle.center[0], circle.center[1]) * scale;
        for arm in [vec2(8.0, 0.0), vec2(0.0, 8.0)] {
            painter.line_segment([center - arm, center + arm], Stroke::new(2.0, RED));
        }
    }

    fn camera_result(&mut self, ui: &mut Ui, area: Rect) {
        let rect = fit_rect(area, self.settings.camera_aspect());
        let response = ui.interact(rect, ui.scope_id().with("camera"), Sense::drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Picture"));
        self.drag_picture(&response, rect);
        drag_cursor(&response);
        self.zoom_camera(ui, &response);
        self.correct_when_ready();

        let Some(loaded) = &self.loaded else { return };
        let size = pixels(ui, rect.size());
        let key = PreviewKey { settings: self.settings, distortion: self.distortion, size };
        if self.camera.key != Some(key) {
            match self.settings.render_camera(&self.renderer, &loaded.photo, size) {
                Ok(mut image) => {
                    if let (true, Some(d)) = (self.settings.corrects(), self.distortion) {
                        image = correction::apply(&image, d, self.settings.strength);
                    }
                    self.camera.set(&self.ctx, key, &image);
                }
                Err(error) => {
                    self.camera.key = Some(key);
                    self.notice = Some(Err(error));
                }
            }
        }
        if let Some(texture) = &self.camera.texture {
            paint_image(ui.painter(), texture, rect);
        }
        if self.grid {
            paint_grid(ui.painter(), rect);
        }

        // The same colour as the frame on the photo.
        let stroke = Stroke::new(2.5, RED);
        ui.painter().rect_stroke(rect, CornerRadius::ZERO, stroke, egui::StrokeKind::Outside);
    }

    fn panorama_result(&mut self, ui: &mut Ui, area: Rect) {
        let aspect = self.panorama.texture.as_ref().map(|t| t.aspect_ratio());
        let rect = aspect.map_or(area, |a| fit_rect(area, a));
        let response = ui.interact(rect, ui.scope_id().with("panorama"), Sense::drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Picture"));
        drag_cursor(&response);
        let s = &mut self.settings;
        if response.drag_started() {
            self.tilt_before_drag = s.panorama_tilt;
        }
        if let (true, Some(moved)) = (response.dragged(), response.total_drag_delta()) {
            // Pulling the picture down looks further up.
            let limit = geometry::PANORAMA_TILT_LIMIT;
            let turn = moved.y / rect.height() * s.panorama_fov;
            s.panorama_tilt = (self.tilt_before_drag + turn).clamp(-limit, limit);
        }
        let zoom = zoom(ui, &response);
        if zoom != 1.0 {
            // At least one degree a step, as the angle is a whole number.
            let step = (s.panorama_fov / zoom - s.panorama_fov).abs().max(1.0);
            let step = if zoom > 1.0 { -step } else { step };
            s.panorama_fov = (s.panorama_fov + step)
                .round()
                .clamp(geometry::PANORAMA_FOV_MIN, geometry::PANORAMA_FOV_MAX);
        }

        let Some(loaded) = &self.loaded else { return };
        let (max_width, max_height) = pixels(ui, area.size());
        let fov = self.settings.panorama_fov;
        // Never wider than a texture, and no taller than the real thing.
        let limit = self.renderer.max_size().min(8192);
        let height = panorama::preview_height(fov, max_width.min(limit) as f32, max_height as f32)
            .min(panorama::full_height(loaded.photo.size.0, fov, self.renderer.max_size()));
        // Only what the panorama depends on, so other changes don't redo it.
        let settings = Settings {
            mode: Mode::Panorama,
            circle: self.settings.circle,
            lens: self.settings.lens,
            covers: self.settings.covers,
            image_rotation: self.settings.image_rotation,
            panorama_tilt: self.settings.panorama_tilt,
            panorama_fov: fov,
            ..Default::default()
        };
        let key = PreviewKey { settings, distortion: None, size: (0, height) };
        if self.panorama.key != Some(key) && self.panorama_job.is_none() {
            self.panorama_job = Some(key);
            let (id, renderer, photo) = (self.import_id, self.renderer.clone(), loaded.photo.clone());
            self.in_background(move || {
                Message::Panorama(id, key, settings.render_panorama(&renderer, &photo, height))
            });
        }
        match &self.panorama.texture {
            Some(texture) => {
                paint_image(ui.painter(), texture, rect);
                if self.grid {
                    paint_grid(ui.painter(), rect);
                }
            }
            None => {
                ui.painter().text(area.center(), Align2::CENTER_CENTER, "Generating preview...", FontId::proportional(17.0), Color32::GRAY);
            }
        }
    }

    fn export_choices(ui: &mut Ui, choices: &mut ExportChoices, ask_location: bool) {
        ui.horizontal(|ui| {
            ui.label("Format:");
            ui.radio_value(&mut choices.png, false, "JPEG");
            ui.radio_value(&mut choices.png, true, "PNG");
        });
        ui.add_enabled_ui(!choices.png, |ui| {
            ui.horizontal(|ui| {
                let label = ui.label("Quality:").id;
                ui.add(egui::Slider::new(&mut choices.quality, 10..=100).suffix("%")).labelled_by(label);
            });
        });
        if ask_location {
            ui.checkbox(&mut choices.location, "Include where the photo was taken");
        }
    }

    fn export_window(&mut self) {
        if !self.export_dialog {
            return;
        }
        let has_location = self.loaded.as_ref().is_some_and(|l| l.metadata.has_location());
        let mut save = false;
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("export")).show(&self.ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Export");
            ui.add_space(8.0);
            let count = self.pictures.len();
            if count > 1 {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.choices.all, false, format!("Picture {}", self.current + 1));
                    ui.radio_value(&mut self.choices.all, true, format!("All {count} pictures"));
                });
            }
            Self::export_choices(ui, &mut self.choices, has_location);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                save = ui.button("Save As...").clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if save || close || response.should_close() {
            self.export_dialog = false;
        }
        let options = self.choices.options();
        if save && self.choices.all && self.pictures.len() > 1 {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                self.export_all(&folder, options);
            }
        } else if save && let Some(path) = self.ask_where_to_save(options.format) {
            self.export(path, options);
        }
    }

    fn ask_where_to_save(&self, format: Format) -> Option<PathBuf> {
        let name = self.settings.export_name(&self.loaded.as_ref()?.name);
        let extension = format.extension();
        rfd::FileDialog::new()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(format!("{name}.{extension}"))
            .save_file()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        if let Some(bar) = &self.title_bar {
            let full_screen = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
            self.window_buttons = Some(bar.buttons_width(full_screen));
        }
        self.show(ui);
        if let Some(turns) = &self.renderer.turns {
            turns.window(ui);
        }
    }
}

/// The captured area as lines on the dome: the camera's frame, or the top and
/// bottom of the panorama.
fn captured_outline(settings: &Settings) -> Vec<Vec<Vec3>> {
    const STEPS: usize = 48;
    let along = |i: usize| i as f32 / STEPS as f32;
    if settings.mode == Mode::Panorama {
        let edge = |y: f32| {
            (0..=STEPS)
                .map(|i| {
                    let sweep = along(i) * std::f32::consts::PI;
                    View::panorama_frame(sweep, settings.panorama_tilt, settings.panorama_fov)
                        .dome_point_at([0.0, y])
                })
                .collect()
        };
        return vec![edge(1.0), edge(-1.0)];
    }
    let view = settings.camera_view();
    let w = settings.camera_aspect();
    let corners = [[-w, 1.0], [w, 1.0], [w, -1.0], [-w, -1.0], [-w, 1.0]];
    corners
        .windows(2)
        .map(|pair| {
            (0..=STEPS)
                .map(|i| {
                    let mix = |k: usize| pair[0][k] + (pair[1][k] - pair[0][k]) * along(i);
                    view.dome_point_at([mix(0), mix(1)])
                })
                .collect()
        })
        .collect()
}

/// Screen points as `View` counts them: from the centre, in half heights.
fn from_screen(rect: Rect, p: Pos2) -> [f32; 2] {
    let v = (p - rect.center()) / (rect.height() / 2.0);
    [v.x, -v.y]
}

fn drag_cursor(response: &egui::Response) {
    if response.dragged() {
        response.ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if response.hovered() {
        response.ctx.set_cursor_icon(CursorIcon::Grab);
    }
}

/// How much scrolling or pinching over a picture enlarges it this frame.
fn zoom(ui: &Ui, response: &egui::Response) -> f32 {
    if !response.hovered() {
        return 1.0;
    }
    ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta().y * 0.003).exp())
}

/// A label, something filling the middle, and its value.
fn row(ui: &mut Ui, label: &str, value: &str, middle: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y;
        let cell = |ui: &mut Ui, width: f32, text: &str, layout: egui::Layout| {
            ui.allocate_ui_with_layout(vec2(width, height), layout, |ui| {
                ui.set_width(width);
                ui.weak(text);
            });
        };
        let (left, right) = (egui::Layout::left_to_right(egui::Align::Center), egui::Layout::right_to_left(egui::Align::Center));
        cell(ui, LABEL_WIDTH, label, left);
        if !value.is_empty() {
            let space = VALUE_WIDTH + ui.spacing().item_spacing.x;
            ui.spacing_mut().slider_width = (ui.available_width() - space).max(40.0);
        } else {
            ui.spacing_mut().slider_width = ui.available_width().max(40.0);
        }
        middle(ui);
        if !value.is_empty() {
            cell(ui, VALUE_WIDTH, value, right);
        }
    });
}

/// A slider that goes back to `reset` on a double-click.
fn resettable_slider(ui: &mut Ui, name: &str, value: &mut f32, min: f32, max: f32, reset: f32) -> egui::Response {
    let response = slider(ui, name, value, min, max).on_hover_text("Double-click to reset");
    let id = response.id.with("reset");
    if ui.interact(response.rect, id, Sense::click()).double_clicked() {
        *value = reset;
    }
    response
}

/// The round part of the photo, turned, filling `rect`.
fn round_photo(
    texture: &TextureHandle,
    size: (u32, u32),
    circle: Circle,
    rotation: f32,
    rect: Rect,
) -> egui::Mesh {
    const STEPS: u32 = 180;
    let mut mesh = egui::Mesh::with_texture(texture.id());
    let (s, c) = rotation.to_radians().sin_cos();
    let mut add = |place: Vec2| {
        // The same as in the shader.
        let turned = vec2(c * place.x - s * place.y, s * place.x + c * place.y);
        let at = Vec2::from(circle.center) + turned * circle.radius;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: rect.center() + place * rect.width() / 2.0,
            uv: pos2(at.x / size.0 as f32, at.y / size.1 as f32),
            color: Color32::WHITE,
        });
    };
    add(Vec2::ZERO);
    for i in 0..STEPS {
        add(Vec2::angled(i as f32 / STEPS as f32 * std::f32::consts::TAU));
    }
    for i in 0..STEPS {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % STEPS);
    }
    mesh
}

fn paint_circle(painter: &egui::Painter, rect: Rect, size: (u32, u32), circle: Circle, width: f32) {
    let scale = rect.width() / size.0 as f32;
    let center = rect.min + vec2(circle.center[0], circle.center[1]) * scale;
    painter.circle_stroke(center, circle.radius * scale, Stroke::new(width, RED));
}

fn paint_grid(painter: &egui::Painter, rect: Rect) {
    const CELLS: usize = 6;
    let stroke = Stroke::new(1.0, Color32::from_white_alpha(110));
    for i in 1..CELLS {
        let t = i as f32 / CELLS as f32;
        painter.hline(rect.x_range(), egui::lerp(rect.y_range(), t), stroke);
        painter.vline(egui::lerp(rect.x_range(), t), rect.y_range(), stroke);
    }
}

fn slider(ui: &mut Ui, name: &str, value: &mut f32, min: f32, max: f32) -> egui::Response {
    let response = ui.add(egui::Slider::new(value, min..=max).show_value(false));
    let (enabled, value) = (ui.is_enabled(), *value as f64);
    response.widget_info(|| egui::WidgetInfo::slider(enabled, value, name));
    response
}

/// For values where doubling matters as much at either end.
fn logarithmic_slider(ui: &mut Ui, name: &str, value: &mut f32, min: f32, max: f32) -> egui::Response {
    let mut position = (*value / min).ln() / (max / min).ln();
    let response = ui.add(egui::Slider::new(&mut position, 0.0..=1.0).show_value(false));
    if response.changed() {
        *value = (min * (max / min).powf(position)).clamp(min, max);
    }
    let (enabled, value) = (ui.is_enabled(), *value as f64);
    response.widget_info(|| egui::WidgetInfo::slider(enabled, value, name));
    response
}

fn load_icon(ctx: &egui::Context) -> Result<TextureHandle, String> {
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .map_err(|e| format!("The app icon could not be read: {e}"))?;
    // Twice the size shown, to be sharp on Retina screens.
    let side = ICON_SIZE as u32 * 2;
    let icon = icon.resize_exact(side, side, image::imageops::FilterType::Lanczos3).into_rgba8();
    Ok(ctx.load_texture("icon", to_egui(&icon), TextureOptions::LINEAR))
}

fn to_egui(image: &RgbaImage) -> egui::ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, image)
}

fn pixels(ui: &Ui, size: Vec2) -> (u32, u32) {
    let size = size * ui.ctx().pixels_per_point();
    ((size.x.round() as u32).max(1), (size.y.round() as u32).max(1))
}

fn fit_rect(area: Rect, aspect: f32) -> Rect {
    let (w, h) = geometry::fit(aspect, area.width().max(1.0), area.height().max(1.0));
    Rect::from_center_size(area.center(), vec2(w, h))
}

fn paint_image(painter: &egui::Painter, texture: &TextureHandle, rect: Rect) {
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture.id(), rect, whole, Color32::WHITE);
}
