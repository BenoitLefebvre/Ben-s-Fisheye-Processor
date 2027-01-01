//! The interface.

use crate::correction::{self, Distortion};
use crate::export::{self, Format, Options};
use crate::geometry::{
    self, AspectRatio, Circle, EdgeAim, Lens, Orientation, Projection, Side, Vec3, View,
};
use crate::metadata::Metadata;
use crate::render::{Photo, Renderer};
use crate::settings::{History, Mode, Settings};
use crate::updates::{self, Version};
use crate::{detect, import, panorama, preferences};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

pub const TITLE: &str = "Ben's Fisheye Processor";
/// The version, which opens a small menu.
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
/// Smallest window in which the bar's buttons fit.
pub const MIN_SIZE: Vec2 = vec2(800.0, 650.0);
const UPDATE_BLUE: Color32 = Color32::from_rgb(0, 92, 138);
const RED: Color32 = Color32::from_rgb(255, 40, 40);
/// Side of the icon in the top bar.
const ICON_SIZE: f32 = 32.0;
/// Height of a Mac title bar with a toolbar.
const BAR_HEIGHT: f32 = 52.0;
const EMPTY_PHOTO_HEIGHT: f32 = 300.0;
const PHOTO_HEIGHT: f32 = 150.0;
const HEMISPHERE_HEIGHT: f32 = 220.0;
/// How close to the circle's edge a drag resizes it instead of moving it.
const EDGE_GRAB: f32 = 14.0;

struct Loaded {
    photo: Arc<Photo>,
    name: String,
    thumbnail: TextureHandle,
    detected: Option<Circle>,
    metadata: Arc<Metadata>,
}

/// Results coming back from background work. The number is the import it
/// belongs to, so results for a photo that has been replaced are ignored.
enum Message {
    Loaded(u64, Result<Loaded, String>),
    Analyzed(u64, Result<Distortion, String>),
    Panorama(u64, PreviewKey, Result<RgbaImage, String>),
    Exported(Result<PathBuf, String>),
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
    pub settings: Settings,
    history: History,
    loaded: Option<Loaded>,
    import_id: u64,
    loading: bool,
    exporting: bool,
    analyzing: bool,
    distortion: Option<Distortion>,
    camera: Preview,
    hemisphere: Preview,
    panorama: Preview,
    /// The panorama preview being made in the background.
    panorama_job: Option<PreviewKey>,
    /// The point of the dome being dragged.
    grabbed: Option<Vec3>,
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
    /// The folder where choices are remembered, and the lens last saved there.
    remembered: Option<(PathBuf, Lens)>,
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
            history: History::default(),
            loaded: None,
            import_id: 0,
            loading: false,
            exporting: false,
            analyzing: false,
            distortion: None,
            camera: Preview::default(),
            hemisphere: Preview::default(),
            panorama: Preview::default(),
            panorama_job: None,
            grabbed: None,
            tilt_before_drag: 0.0,
            grid: false,
            editing_circle: false,
            circle_drag: None,
            choices: ExportChoices { png: false, quality: 90, location: false },
            export_dialog: false,
            notice: None,
            latest: None,
            check_updates: true,
            update: Update::Unknown,
            remembered: None,
            sender,
            receiver,
            #[cfg(target_os = "macos")]
            title_bar: None,
            window_buttons: None,
        })
    }

    /// Uses the choices saved in this folder, and saves them there when they change.
    pub fn remember_in(&mut self, folder: PathBuf) {
        self.settings.lens = preferences::lens(&folder);
        self.check_updates = preferences::check_updates(&folder);
        self.history.restart(self.settings);
        self.remembered = Some((folder, self.settings.lens));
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
        if let Some((folder, _)) = &self.remembered
            && let Err(error) = preferences::save_check_updates(folder, check)
        {
            self.notice = Some(Err(format!("This choice could not be remembered: {error}")));
        }
    }

    fn save_lens(&mut self) {
        let lens = self.settings.lens;
        if let Some((folder, saved)) = &mut self.remembered
            && *saved != lens
        {
            *saved = lens;
            if let Err(error) = preferences::save_lens(folder, lens) {
                self.notice = Some(Err(format!("The lens could not be remembered: {error}")));
            }
        }
    }

    /// True while background work is running.
    pub fn busy(&self) -> bool {
        self.loading
            || self.exporting
            || self.analyzing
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
                let small =
                    image::imageops::thumbnail(&pixels, (w as u32).max(1), (h as u32).max(1));
                Loaded {
                    detected: detect::find_circle(&pixels),
                    photo: Arc::new(renderer.upload(&pixels)),
                    name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                    thumbnail: ctx.load_texture("photo", to_egui(&small), TextureOptions::LINEAR),
                    metadata: Arc::new(Metadata::read(&path)),
                }
            });
            Message::Loaded(id, result)
        });
    }

    /// Renders at full resolution and saves, in the background.
    pub fn export(&mut self, path: PathBuf, options: Options) {
        let Some(loaded) = &self.loaded else { return };
        self.exporting = true;
        self.notice = None;
        let (photo, metadata) = (loaded.photo.clone(), loaded.metadata.clone());
        let renderer = self.renderer.clone();
        let (settings, distortion) = (self.settings, self.distortion);
        let path = options.format.fix_extension(&path);
        self.in_background(move || {
            let exif = metadata.to_exif(options.location);
            Message::Exported(
                settings
                    .render_export(&renderer, &photo, distortion)
                    .and_then(|image| export::save(&image, options.format, exif, &path))
                    .map(|()| path),
            )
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
                            self.loaded = Some(loaded);
                            self.history.restart(self.settings);
                            self.editing_circle = false;
                            self.circle_drag = None;
                            self.grabbed = None;
                            self.distortion = None;
                            self.analyzing = false;
                            self.panorama_job = None;
                            self.camera = Preview::default();
                            self.hemisphere = Preview::default();
                            self.panorama = Preview::default();
                        }
                        Err(error) => self.notice = Some(Err(error)),
                    }
                }
                Message::Analyzed(id, result) if id == self.import_id => {
                    self.analyzing = false;
                    match result {
                        Ok(distortion) if self.settings.correct => {
                            self.distortion = Some(distortion);
                        }
                        Ok(_) => {}
                        Err(error) => self.fail_correction(error),
                    }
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
                Message::Exported(result) => {
                    self.exporting = false;
                    self.notice = Some(result.map(|path| format!("Saved to {}", path.display())));
                }
                _ => {}
            }
        }
    }

    fn fail_correction(&mut self, error: String) {
        self.settings.correct = false;
        self.notice = Some(Err(error));
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.receive();
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        if let Some(path) = dropped {
            self.import(path);
        }
        self.undo_keys(ui);

        egui::Panel::top("bar")
            .exact_size(BAR_HEIGHT)
            .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(egui::Margin::symmetric(20, 0)))
            .show(ui, |ui| self.top_bar(ui));
        egui::Panel::left("controls")
            .exact_size(400.0)
            .resizable(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.controls(ui));
            });
        if self.notice.is_some() {
            egui::Panel::bottom("notice").show(ui, |ui| self.notice_bar(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK))
            .show(ui, |ui| self.result(ui));
        self.export_window();

        if self.loaded.is_some() {
            let (held, now) = ui.input(|i| (i.pointer.any_down(), i.time));
            self.save_lens();
            if self.history.observe(self.settings, held, now) {
                self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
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
        if let Some(settings) = self.history.undo() {
            self.restore(settings);
        }
    }

    pub fn redo(&mut self) {
        if let Some(settings) = self.history.redo() {
            self.restore(settings);
        }
    }

    fn restore(&mut self, settings: Settings) {
        if settings.correct != self.settings.correct {
            self.distortion = None;
        }
        self.settings = settings;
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
                let ready = self.loaded.is_some() && !self.exporting && !self.loading;
                if ui.add_enabled(ready, button("Export Image")).clicked() {
                    self.export_dialog = true;
                }
                if ui.add_enabled(!self.loading, button("Import Image")).clicked() {
                    let picked = rfd::FileDialog::new()
                        .add_filter("Images", import::EXTENSIONS)
                        .pick_file();
                    if let Some(path) = picked {
                        self.import(path);
                    }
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

    fn controls(&mut self, ui: &mut Ui) {
        ui.spacing_mut().slider_width = 270.0;
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(6.0);
        ui.heading("Import");
        self.photo_view(ui);
        self.circle_controls(ui);
        ui.separator();

        ui.heading("Processing");
        choice(ui, &mut self.settings.mode, [
            (Mode::VirtualCamera, "Virtual Camera"),
            (Mode::Panorama, "Panorama"),
        ]);
        self.hemisphere_view(ui);

        ui.add_enabled_ui(self.loaded.is_some(), |ui| {
            match self.settings.mode {
                Mode::VirtualCamera => self.camera_controls(ui),
                Mode::Panorama => self.panorama_controls(ui),
            }
            let rotation = &mut self.settings.image_rotation;
            ui.weak(format!("Image Rotation: {rotation:.0}°"));
            ends(ui, "-180°", "+180°", |ui| {
                resettable_slider(ui, "Image Rotation", rotation, -180.0, 180.0, 0.0);
            });
            ui.horizontal(|ui| {
                if ui.button("Re-center").on_hover_text("Point back at the middle of the photo").clicked() {
                    self.settings.rotation = [0.0; 2];
                    self.settings.edge = EdgeAim::new(self.settings.edge.side);
                    self.settings.roll = 0.0;
                    self.settings.panorama_tilt = 0.0;
                }
                if ui.button("Reset All").on_hover_text("Everything except the circle and the lens").clicked() {
                    self.settings = Settings {
                        mode: self.settings.mode,
                        circle: self.settings.circle,
                        lens: self.settings.lens,
                        ..Default::default()
                    };
                    self.distortion = None;
                }
            });
        });
        ui.add_space(12.0);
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
        ends(ui, "-", "+", |ui| {
            slider(ui, "Circle Size", &mut circle.radius, min, max);
        });
        ui.horizontal(|ui| {
            let label = ui.weak("Lens Type").id;
            egui::ComboBox::from_id_salt("lens")
                .width(170.0)
                .selected_text(self.settings.lens.label())
                .show_ui(ui, |ui| {
                    for lens in Lens::ALL {
                        ui.selectable_value(&mut self.settings.lens, lens, lens.label());
                    }
                })
                .response
                .labelled_by(label)
                .on_hover_text("If straight lines look bent with Straight Lines, try another type");
        });
        self.settings.circle = Some(circle);
    }

    fn camera_controls(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        choice(ui, &mut s.projection, [
            (Projection::Natural, "Natural"),
            (Projection::Straight, "Straight Lines"),
        ]);
        if s.projection == Projection::Straight {
            ui.horizontal(|ui| {
                let mut upright = s.upright;
                ui.checkbox(&mut upright, "Keep Lines Upright").on_hover_text(
                    "Slides the frame along the hemisphere's edge instead of tilting the camera",
                );
                s.set_upright(upright);
                if s.edge.height.is_some() && upright {
                    let button = ui.button("Touch Border");
                    if button.on_hover_text("Put the hemisphere's edge on the picture's border").clicked() {
                        s.edge.height = None;
                    }
                }
            });
        }
        if s.slides() {
            ui.horizontal(|ui| {
                ui.weak("Hemisphere Edge");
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
        let angle = geometry::angle_of_view(s.focal_length);
        ui.weak(format!("Lens Focal Length: {:.0}mm - FOV: {angle:.1}°", s.focal_length));
        ends(ui, "24mm", "200mm", |ui| {
            slider(ui, "Lens Focal Length", &mut s.focal_length, geometry::FOCAL_MIN, geometry::FOCAL_MAX);
        });
        ui.weak(format!("Level Horizon: {:.1}°", s.roll));
        ends(ui, "-45°", "+45°", |ui| {
            resettable_slider(ui, "Level Horizon", &mut s.roll, -45.0, 45.0, 0.0);
        });
        ui.horizontal(|ui| {
            let label = ui.weak("Orientation").id;
            egui::ComboBox::from_id_salt("orientation")
                .width(100.0)
                .selected_text(s.orientation.label())
                .show_ui(ui, |ui| {
                    for o in Orientation::ALL {
                        ui.selectable_value(&mut s.orientation, o, o.label());
                    }
                })
                .response
                .labelled_by(label);
            let label = ui.weak("Aspect Ratio").id;
            egui::ComboBox::from_id_salt("aspect")
                .width(60.0)
                .selected_text(s.aspect.label())
                .show_ui(ui, |ui| {
                    for a in AspectRatio::ALL {
                        ui.selectable_value(&mut s.aspect, a, a.label());
                    }
                })
                .response
                .labelled_by(label);
        });
        if let Some(loaded) = &self.loaded {
            let (w, h) = geometry::full_resolution(
                self.settings.camera_aspect(),
                loaded.photo.size,
                self.renderer.max_size(),
            );
            ui.small(format!("Export size: {w} x {h}px"));
        }
    }

    fn panorama_controls(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        ui.weak(format!("Vertical Field of View: {:.0}°", s.panorama_fov));
        ends(ui, "10°", "80°", |ui| {
            slider(ui, "Vertical Field of View", &mut s.panorama_fov, geometry::PANORAMA_FOV_MIN, geometry::PANORAMA_FOV_MAX);
        });
        s.panorama_fov = s.panorama_fov.round();
        ui.weak(format!("Look Up or Down: {:.0}°", s.panorama_tilt));
        ends(ui, "Down", "Up", |ui| {
            let limit = geometry::PANORAMA_TILT_LIMIT;
            resettable_slider(ui, "Look Up or Down", &mut s.panorama_tilt, -limit, limit, 0.0);
        });
        if let (Some(loaded), Some(texture)) = (&self.loaded, &self.panorama.texture) {
            // The exact width depends on how much black gets cropped.
            let height = panorama::full_height(loaded.photo.size.0, s.panorama_fov, self.renderer.max_size());
            let width = height as f32 * texture.aspect_ratio();
            ui.small(format!("Export size: about {width:.0} x {height}px"));
        }
    }

    /// Drop area showing the photo and its circle.
    fn photo_view(&mut self, ui: &mut Ui) {
        let height = if self.loaded.is_some() { PHOTO_HEIGHT } else { EMPTY_PHOTO_HEIGHT };
        let sense = if self.loaded.is_some() { Sense::click() } else { Sense::hover() };
        let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Photo"));
        let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
        let painter = ui.painter().with_clip_rect(outer);
        let (fill, line) = if hovering {
            (Color32::from_rgba_unmultiplied(0, 122, 255, 30), Color32::from_rgb(0, 122, 255))
        } else {
            (ui.visuals().extreme_bg_color, ui.visuals().weak_text_color())
        };
        painter.rect_filled(outer, CornerRadius::same(8), fill);
        let edge = outer.shrink(1.0);
        painter.add(egui::Shape::dashed_line(
            &[edge.left_top(), edge.right_top(), edge.right_bottom(), edge.left_bottom(), edge.left_top()],
            Stroke::new(1.5, line),
            5.0,
            5.0,
        ));

        let Some(loaded) = &self.loaded else {
            let text = ui.visuals().weak_text_color();
            let center = outer.center();
            painter.text(center - vec2(0.0, 10.0), Align2::CENTER_CENTER, "Drag & Drop Fisheye Image", FontId::proportional(17.0), text);
            painter.text(center + vec2(0.0, 14.0), Align2::CENTER_CENTER, import::FORMATS, FontId::proportional(12.0), text);
            return;
        };
        let rect = fit_rect(outer.shrink(4.0), loaded.thumbnail.aspect_ratio());
        paint_image(&painter, &loaded.thumbnail, rect);
        paint_circle(&painter, rect, loaded.photo.size, self.settings.circle_for(loaded.photo.size), 2.0);
        if response.on_hover_text("Click to adjust the circle").clicked() {
            self.editing_circle = !self.editing_circle;
        }
    }

    /// The photo on the hemisphere, with the area being captured outlined.
    fn hemisphere_view(&mut self, ui: &mut Ui) {
        let camera_mode = self.settings.mode == Mode::VirtualCamera;
        let sense = if camera_mode && self.loaded.is_some() { Sense::drag() } else { Sense::hover() };
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), HEMISPHERE_HEIGHT), sense);
        if camera_mode {
            self.drag_dome(&response, rect, &self.settings.hemisphere_view(), false);
        }
        let view = self.settings.hemisphere_view();
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::BLACK);

        let Some(loaded) = &self.loaded else {
            paint_wireframe(&painter, rect, &view);
            return;
        };
        let size = pixels(ui, rect.size());
        let key = PreviewKey { settings: self.settings, distortion: None, size };
        if self.hemisphere.key != Some(key) {
            match self.settings.render_hemisphere(&self.renderer, &loaded.photo, size) {
                Ok(image) => self.hemisphere.set(&self.ctx, key, &image),
                Err(error) => {
                    self.hemisphere.key = Some(key);
                    self.notice = Some(Err(error));
                }
            }
        }
        if let Some(texture) = &self.hemisphere.texture {
            paint_image(&painter, texture, rect);
        }
        for line in captured_outline(&self.settings) {
            // Parts of the outline can be behind this view's camera.
            let points: Vec<Option<Pos2>> = line
                .iter()
                .map(|&p| Some(to_screen(rect, view.project_dome_point(p)?)))
                .collect();
            for visible in points.split(Option::is_none).filter(|part| part.len() > 1) {
                painter.line(visible.iter().copied().flatten().collect(), Stroke::new(2.0, RED));
            }
        }
    }

    /// Turns the camera so the point under the pointer when the drag started
    /// stays under it. `in_picture` tells the picture from the hemisphere view.
    fn drag_dome(&mut self, response: &egui::Response, rect: Rect, view: &View, in_picture: bool) {
        if response.drag_started() {
            let start = self.ctx.input(|i| i.pointer.press_origin());
            self.grabbed = start.map(|p| view.dome_point_at(from_screen(rect, p)));
        }
        if response.dragged()
            && let (Some(point), Some(pointer)) = (self.grabbed, response.interact_pointer_pos())
        {
            let (s, pointer) = (&mut self.settings, from_screen(rect, pointer));
            if !s.slides() {
                s.rotation = view.aim(s.rotation, point, pointer);
            } else if in_picture {
                s.edge = s.edge.follow(view, point, pointer, s.edge_half());
            } else {
                let t = (s.camera_view().fov.to_radians() / 2.0).tan();
                s.edge = s.edge.nudge(point, view.dome_point_at(pointer), s.edge_half(), t);
            }
        }
        if response.drag_stopped() {
            self.grabbed = None;
        }
    }

    /// Right side: the resulting picture, or the photo while adjusting the circle.
    fn result(&mut self, ui: &mut Ui) {
        let title = match self.settings.mode {
            _ if self.editing_circle => "Adjust Circle",
            Mode::VirtualCamera => "Virtual Camera View",
            Mode::Panorama => "Panorama Preview",
        };
        egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).strong());
                if self.loaded.is_none() {
                    return;
                }
                ui.weak(match self.settings.mode {
                    _ if self.editing_circle => "Drag inside to move, drag the edge to resize",
                    Mode::VirtualCamera if self.settings.slides() => {
                        "Drag to slide along the edge, scroll to zoom"
                    }
                    Mode::VirtualCamera => "Drag to aim, scroll to zoom",
                    Mode::Panorama => "Drag up or down to aim, scroll to zoom",
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.editing_circle {
                        if ui.button("Finish").clicked() {
                            self.editing_circle = false;
                        }
                    } else {
                        ui.checkbox(&mut self.grid, "Grid");
                    }
                });
            });
        });
        let area = ui.available_rect_before_wrap();
        if self.loaded.is_some() && area.is_positive() {
            match self.settings.mode {
                _ if self.editing_circle => self.circle_editor(ui, area),
                Mode::VirtualCamera => self.camera_result(ui, area),
                Mode::Panorama => self.panorama_result(ui, area),
            }
        }
        self.progress(ui, area);
    }

    fn progress(&mut self, ui: &mut Ui, area: Rect) {
        let message = if self.loading {
            "Loading Image...".to_owned()
        } else if self.exporting {
            "Exporting at Full Resolution...".to_owned()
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
        let rect = fit_rect(area.shrink(20.0), self.settings.camera_aspect());
        let response = ui.interact(rect, ui.scope_id().with("camera"), Sense::drag());
        self.drag_dome(&response, rect, &self.settings.camera_view(), true);
        drag_cursor(&response);
        // Scrolling up zooms in.
        self.settings.focal_length = (self.settings.focal_length * zoom(ui, &response))
            .clamp(geometry::FOCAL_MIN, geometry::FOCAL_MAX);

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

        // Straight lines need no correcting.
        if self.settings.projection == Projection::Straight {
            return;
        }
        let corner = Rect::from_min_size(area.min + Vec2::splat(20.0), vec2(260.0, 90.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(corner), |ui| {
            egui::Frame::new()
                .fill(Color32::from_black_alpha(180))
                .corner_radius(8)
                .inner_margin(12)
                .show(ui, |ui| self.correction_controls(ui));
        });
    }

    fn correction_controls(&mut self, ui: &mut Ui) {
        *ui.visuals_mut() = egui::Visuals::dark();
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        if ui.checkbox(&mut self.settings.correct, "AI Rectilinear Processing").changed() {
            self.distortion = None;
        }
        if !self.settings.correct {
            return;
        }
        if let (None, false, Some(loaded)) = (self.distortion, self.analyzing, &self.loaded) {
            self.analyzing = true;
            let (id, settings) = (self.import_id, self.settings);
            let (renderer, photo) = (self.renderer.clone(), loaded.photo.clone());
            self.in_background(move || Message::Analyzed(id, settings.analyze(&renderer, &photo)));
        }
        let strength = &mut self.settings.strength;
        ui.small(format!("Correction Strength: {:+.0}%", *strength * 100.0));
        ui.spacing_mut().slider_width = 200.0;
        slider(ui, "Correction Strength", strength, correction::STRENGTH_MIN, correction::STRENGTH_MAX);
    }

    fn panorama_result(&mut self, ui: &mut Ui, area: Rect) {
        let aspect = self.panorama.texture.as_ref().map(|t| t.aspect_ratio());
        let rect = aspect.map_or(area, |a| fit_rect(area, a));
        let response = ui.interact(rect, ui.scope_id().with("panorama"), Sense::drag());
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
            ui.heading("Export Image");
            ui.add_space(8.0);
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
        if save && let Some(path) = self.ask_where_to_save(options.format) {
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

fn to_screen(rect: Rect, [x, y]: [f32; 2]) -> Pos2 {
    rect.center() + vec2(x, -y) * rect.height() / 2.0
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

/// Two side by side options, one of them chosen.
fn choice<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: [(T, &str); 2]) {
    ui.columns(2, |columns| {
        for (ui, (option, label)) in columns.iter_mut().zip(options) {
            ui.vertical_centered_justified(|ui| ui.selectable_value(value, option, label));
        }
    });
}

/// Something between two short labels.
fn ends(ui: &mut Ui, left: &str, right: &str, middle: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(left);
        middle(ui);
        ui.label(right);
    });
}

/// A slider that goes back to `reset` on a double-click.
fn resettable_slider(ui: &mut Ui, name: &str, value: &mut f32, min: f32, max: f32, reset: f32) {
    let response = slider(ui, name, value, min, max).on_hover_text("Double-click to reset");
    let id = response.id.with("reset");
    if ui.interact(response.rect, id, Sense::click()).double_clicked() {
        *value = reset;
    }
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

fn paint_wireframe(painter: &egui::Painter, rect: Rect, view: &View) {
    const STEPS: usize = 24;
    let stroke = Stroke::new(1.0, Color32::from_gray(110));
    let turn = std::f32::consts::TAU / STEPS as f32;
    let at = |ring: usize, spoke: usize| {
        let [x, y] = view.project_dome_point(geometry::dome_point(ring as f32 * turn / 4.0, spoke as f32 * turn))?;
        Some(rect.center() + vec2(x, -y) * rect.height() / 2.0)
    };
    for ring in 0..STEPS {
        for spoke in 0..STEPS {
            let Some(here) = at(ring, spoke) else { continue };
            for next in [at(ring + 1, spoke), at(ring, spoke + 1)].into_iter().flatten() {
                painter.line_segment([here, next], stroke);
            }
        }
    }
}
