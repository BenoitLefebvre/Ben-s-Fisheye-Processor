//! Drives the real interface without a window. Screenshots of each step are
//! written to `target/interface/`.

use eframe::egui::{self, Vec2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use fisheye_processor::app::{App, MIN_SIZE};
use fisheye_processor::geometry::{EdgeAim, Lens, Projection, Side};
use fisheye_processor::settings::Mode;
use fisheye_processor::updates::Version;
use fisheye_processor::{export::{Format, Options}, import};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Ui = Harness<'static, Option<App>>;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn start() -> Ui {
    let mut ui = Harness::builder().with_size(vec2(1200.0, 1000.0)).wgpu().build_ui_state(
        |ui, app: &mut Option<App>| app.get_or_insert_with(|| App::new(ui.ctx()).unwrap()).show(ui),
        None,
    );
    ui.run_steps(2);
    ui
}

fn app(ui: &mut Ui) -> &mut App {
    ui.state_mut().as_mut().unwrap()
}

/// Steps until background work is finished.
fn settle(ui: &mut Ui) {
    let start = Instant::now();
    ui.run_steps(3);
    while app(ui).busy() {
        assert!(start.elapsed() < Duration::from_secs(30), "background work never finished");
        std::thread::sleep(Duration::from_millis(5));
        ui.run_steps(1);
    }
    ui.run_steps(3);
}

fn open(ui: &mut Ui, path: &Path) {
    app(ui).import(path.to_owned());
    settle(ui);
}

fn screenshot(ui: &mut Ui, name: &str) -> image::RgbaImage {
    let picture = ui.render().unwrap();
    let folder = root().join("target/interface");
    std::fs::create_dir_all(&folder).unwrap();
    picture.save(folder.join(name).with_extension("png")).unwrap();
    picture
}

fn drag(ui: &mut Ui, from: egui::Pos2, by: Vec2) {
    ui.drag_at(from);
    ui.run_steps(1);
    ui.hover_at(from + by / 2.0);
    ui.run_steps(1);
    ui.hover_at(from + by);
    ui.run_steps(1);
    ui.drop_at(from + by);
    ui.run_steps(2);
}

#[test]
fn empty_window() {
    let mut ui = start();
    screenshot(&mut ui, "1-empty");
    assert!(ui.query_by_label("Detection Circle Adjustment").is_none());
}

#[test]
fn stays_dark_on_a_light_computer() {
    let mut ui = Harness::builder().with_theme(egui::Theme::Light).build_ui_state(
        |ui, app: &mut Option<App>| app.get_or_insert_with(|| App::new(ui.ctx()).unwrap()).show(ui),
        None,
    );
    ui.input_mut().system_theme = Some(egui::Theme::Light);
    ui.run_steps(3);
    assert_eq!(ui.ctx.theme(), egui::Theme::Dark);
}

#[test]
fn the_bar_replaces_the_mac_title_bar() {
    let mut ui = Harness::builder().with_size(MIN_SIZE).wgpu().build_ui_state(
        |ui, app: &mut Option<App>| app.get_or_insert_with(|| App::new(ui.ctx()).unwrap()).show(ui),
        None,
    );
    ui.run_steps(2);
    let before = ui.get_by_label("App icon").rect().left();
    app(&mut ui).window_buttons = Some(80.0);
    ui.run_steps(2);
    assert!(before < 80.0 && ui.get_by_label("App icon").rect().left() > 85.0);
    // Everything still fits in the smallest window.
    let name = ui.get_by_label("Ben's Fisheye Processor").rect();
    let import = ui.get_by_label("Import Image").rect();
    assert!(name.right() < import.left(), "{name} {import}");
    let version = ui.get_by_label(VERSION_MENU).rect();
    assert!(version.left() > ui.get_by_label("Export Image").rect().right());
    screenshot(&mut ui, "19-mac-title-bar");

    let moves = |ui: &Ui| {
        let commands = &ui.output().viewport_output[&egui::ViewportId::ROOT].commands;
        commands.contains(&egui::ViewportCommand::StartDrag)
    };
    let mut drag_from = |from: egui::Pos2| {
        ui.drag_at(from);
        ui.step();
        ui.hover_at(from + vec2(30.0, 0.0));
        ui.step();
        let moved = moves(&ui);
        ui.drop_at(from + vec2(30.0, 0.0));
        ui.run_steps(2);
        moved
    };
    assert!(drag_from(egui::pos2(200.0, 26.0)), "the name moves the window");
    assert!(!drag_from(import.center()), "a button does not");
}

/// Middle of the picture on the right.
const PICTURE: egui::Pos2 = egui::pos2(800.0, 545.0);

fn scroll(ui: &mut Ui, at: egui::Pos2, lines: f32) {
    ui.hover_at(at);
    ui.run_steps(1);
    ui.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, lines * 20.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    ui.run_steps(20);
}

fn wait_for_undo_step(ui: &mut Ui) {
    ui.run_steps(40);
}

#[test]
fn virtual_camera() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let circle = app(&mut ui).settings.circle.unwrap();
    assert!((circle.radius - 285.0).abs() < 4.0 && (circle.center[0] - 450.0).abs() < 3.0, "{circle:?}");
    let before = screenshot(&mut ui, "2-virtual-camera");

    // The picture follows the pointer: what was in the middle moves with it.
    drag(&mut ui, PICTURE, vec2(120.0, 60.0));
    let s = app(&mut ui).settings;
    let moved = s.camera_view().project_dome_point([0.0, 1.0, 0.0]).unwrap();
    assert!(moved[0] > 0.2 && moved[1] < -0.1, "{moved:?}");
    assert_ne!(before, screenshot(&mut ui, "3-aimed"));

    scroll(&mut ui, PICTURE, 5.0);
    assert!(app(&mut ui).settings.focal_length > 26.0);

    // Correction finds a distortion and changes the picture.
    ui.get_by_label("AI Rectilinear Processing").click();
    settle(&mut ui);
    assert!(app(&mut ui).settings.correct);
    let corrected = screenshot(&mut ui, "4-corrected");
    app(&mut ui).settings.strength = 5.0;
    settle(&mut ui);
    assert_ne!(corrected, screenshot(&mut ui, "5-corrected-more"));
}

#[test]
fn straight_lines_level_and_grid() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    ui.get_by_label("Straight Lines").click();
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.projection, Projection::Straight);
    assert!(ui.query_by_label("AI Rectilinear Processing").is_none());
    app(&mut ui).settings.roll = 15.0;
    app(&mut ui).settings.rotation = [0.5, 0.2];
    ui.get_by_label("Grid").click();
    settle(&mut ui);
    screenshot(&mut ui, "10-straight-level-grid");
    ui.get_by_label("Re-center").click();
    settle(&mut ui);
    let s = app(&mut ui).settings;
    assert_eq!((s.roll, s.rotation), (0.0, [0.0; 2]));
}

#[test]
fn lines_upright_at_the_edge() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    assert!(ui.query_by_label("Keep Lines Upright").is_none());
    ui.get_by_label("Straight Lines").click();
    settle(&mut ui);
    ui.get_by_label("Keep Lines Upright").click();
    settle(&mut ui);
    // The edge starts on the picture's lower border.
    let s = app(&mut ui).settings;
    assert!(s.slides() && s.edge.height.is_none());
    let bottom = s.camera_view().project_dome_point([1.0, 0.0, 0.0]).unwrap();
    assert!(bottom[0].abs() < 1e-3 && (bottom[1] + 1.0).abs() < 1e-3, "{bottom:?}");
    screenshot(&mut ui, "14-upright-bottom");

    // Slide up and along the edge, then back until it snaps.
    drag(&mut ui, PICTURE, vec2(-80.0, 100.0));
    let s = app(&mut ui).settings;
    assert!(s.edge.height.unwrap() > s.edge_half() && s.edge.azimuth > 0.05, "{:?}", s.edge);
    screenshot(&mut ui, "15-upright-slid");
    drag(&mut ui, PICTURE, vec2(0.0, -96.0));
    assert_eq!(app(&mut ui).settings.edge.height, None);
    drag(&mut ui, PICTURE, vec2(0.0, 60.0));
    ui.get_by_label("Touch Border").click();
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.edge.height, None);
    // The edge stays on the border when zooming.
    scroll(&mut ui, PICTURE, 5.0);
    let s = app(&mut ui).settings;
    assert!(s.focal_length > 26.0 && s.edge.height.is_none());

    ui.get_by_label("Right").click();
    settle(&mut ui);
    screenshot(&mut ui, "16-upright-right");
    // Dragging the hemisphere works too.
    let before = app(&mut ui).settings.edge;
    drag(&mut ui, egui::pos2(200.0, 520.0), vec2(40.0, 30.0));
    let after = app(&mut ui).settings.edge;
    assert!(after != before, "{after:?}");
    ui.get_by_label("Re-center").click();
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.edge, EdgeAim::new(Side::Right));

    // Back to tilting, still pointing the same way.
    ui.get_by_label("Keep Lines Upright").click();
    settle(&mut ui);
    let s = app(&mut ui).settings;
    assert!(!s.slides() && s.rotation[0] < -0.5, "{:?}", s.rotation);
}

#[test]
fn lens_is_remembered_and_survives_a_reset() {
    let folder = root().join("target/interface/remembered-lens");
    let _ = std::fs::remove_dir_all(&folder);
    let mut ui = start();
    app(&mut ui).remember_in(folder.clone());
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let before = screenshot(&mut ui, "17-lens-usual");
    app(&mut ui).settings.lens = Lens::Equisolid;
    settle(&mut ui);
    assert_ne!(before, screenshot(&mut ui, "18-lens-equisolid"));
    ui.get_by_label("Reset All").click();
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.lens, Lens::Equisolid);

    let mut ui = start();
    app(&mut ui).remember_in(folder);
    assert_eq!(app(&mut ui).settings.lens, Lens::Equisolid);
}

const VERSION_MENU: &str = concat!("v", env!("CARGO_PKG_VERSION"));

fn wait_for_answer(ui: &mut Ui) {
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        ui.run_steps(1);
    }
}

#[test]
fn offers_updates_unless_turned_off() {
    const SWITCH: &str = "Check for updates when the app opens";
    const UPDATE: &str = "Update to v99.10.10";
    let newer = || Ok(Version(99, 10, 10));
    let folder = root().join("target/interface/remembered-updates");
    let _ = std::fs::remove_dir_all(&folder);
    // In the smallest window, with the Mac's window buttons.
    let launch = |latest| {
        let mut ui = start();
        ui.set_size(MIN_SIZE);
        app(&mut ui).window_buttons = Some(80.0);
        app(&mut ui).remember_in(folder.clone());
        app(&mut ui).look_for_updates(latest);
        wait_for_answer(&mut ui);
        ui
    };
    let offered = |ui: &Ui| ui.query_by_label(UPDATE).is_some();
    let open_menu = |ui: &mut Ui| {
        ui.get_by_label(VERSION_MENU).click();
        ui.run_steps(3);
    };
    let check_now = |ui: &mut Ui| {
        ui.get_by_label("Check now").click();
        wait_for_answer(ui);
    };

    let mut ui = launch(newer);
    let (name, update) = (ui.get_by_label("Ben's Fisheye Processor").rect(), ui.get_by_label(UPDATE).rect());
    assert!(name.right() < update.left(), "{name} {update}");
    screenshot(&mut ui, "20-update");
    ui.get_by_label(UPDATE).click();
    ui.step();
    assert!(ui.output().platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(to) if to.url == fisheye_processor::updates::PAGE)
    }));

    let mut ui = launch(|| Ok(Version::current()));
    assert!(!offered(&ui));
    open_menu(&mut ui);
    check_now(&mut ui);
    screenshot(&mut ui, "21-update-menu");
    ui.get_by_label("You have the latest version.");

    // Offline: silent on launch, but says so when asked.
    let mut ui = launch(|| Err("offline".into()));
    assert!(!offered(&ui));
    open_menu(&mut ui);
    assert!(ui.query_by_label("Could not check. Are you online?").is_none());
    check_now(&mut ui);
    ui.get_by_label("Could not check. Are you online?");
    ui.get_by_label(SWITCH).click();
    ui.run_steps(2);

    // Off is remembered, and "Check now" still works.
    let mut ui = launch(newer);
    assert!(!offered(&ui));
    open_menu(&mut ui);
    check_now(&mut ui);
    assert!(offered(&ui));
    ui.get_by_label(SWITCH).click();
    ui.run_steps(2);
    assert!(offered(&launch(newer)));
}

#[test]
fn undo_and_redo() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let original = app(&mut ui).settings;
    drag(&mut ui, PICTURE, vec2(100.0, 0.0));
    wait_for_undo_step(&mut ui);
    let aimed = app(&mut ui).settings;
    ui.get_by_label("Reset All").click();
    wait_for_undo_step(&mut ui);
    assert_eq!(app(&mut ui).settings.rotation, [0.0; 2]);

    ui.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    ui.run_steps(2);
    assert_eq!(app(&mut ui).settings, aimed);
    ui.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    ui.run_steps(2);
    assert_eq!(app(&mut ui).settings, original);
    ui.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
    ui.run_steps(2);
    assert_eq!(app(&mut ui).settings, aimed);
}

#[test]
fn circle_editor() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let found = app(&mut ui).settings.circle.unwrap();
    ui.get_by_label("Adjust Circle").click();
    settle(&mut ui);
    // The photo is 900 wide and shown 720 wide.
    drag(&mut ui, PICTURE + vec2(30.0, 0.0), vec2(40.0, -16.0));
    let moved = app(&mut ui).settings.circle.unwrap();
    assert!((moved.center[0] - found.center[0] - 50.0).abs() < 2.0, "{moved:?}");
    assert!((moved.center[1] - found.center[1] + 20.0).abs() < 2.0, "{moved:?}");
    assert_eq!(moved.radius, found.radius);
    let edge = PICTURE + vec2(40.0 + moved.radius * 0.8, -16.0);
    drag(&mut ui, edge, vec2(-40.0, 0.0));
    let shrunk = app(&mut ui).settings.circle.unwrap();
    assert!((shrunk.radius - found.radius + 50.0).abs() < 3.0, "{shrunk:?}");
    screenshot(&mut ui, "11-circle");
    ui.get_by_label("Automatic").click();
    ui.run_steps(2);
    assert_eq!(app(&mut ui).settings.circle, Some(found));
    ui.get_by_label("Finish").click();
    settle(&mut ui);
}

#[test]
fn panorama() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    ui.get_by_label("Panorama").click();
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.mode, Mode::Panorama);
    let before = screenshot(&mut ui, "6-panorama");
    app(&mut ui).settings.panorama_fov = 60.0;
    settle(&mut ui);
    assert_ne!(before, screenshot(&mut ui, "7-panorama-60"));

    drag(&mut ui, PICTURE, vec2(0.0, 60.0));
    settle(&mut ui);
    // 60 points of a picture about 286 points and 60 degrees tall.
    let tilt = app(&mut ui).settings.panorama_tilt;
    assert!((tilt - 12.6).abs() < 0.5, "{tilt}");
    screenshot(&mut ui, "13-panorama-up");
    scroll(&mut ui, PICTURE, 5.0);
    assert!(app(&mut ui).settings.panorama_fov < 60.0);
}

#[test]
fn exports_at_full_resolution() {
    let folder = root().join("target/interface/exports");
    std::fs::create_dir_all(&folder).unwrap();
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    ui.get_by_label("Export Image").click();
    ui.run_steps(3);
    screenshot(&mut ui, "8-export");
    ui.get_by_label("Cancel").click();
    ui.run_steps(3);

    // The photo is 900 x 600, so the long side is 900 whatever the window size.
    app(&mut ui).export(folder.join("camera"), Options { format: Format::Png, location: false });
    settle(&mut ui);
    assert!(matches!(app(&mut ui).notice(), Some(Ok(_))), "{:?}", app(&mut ui).notice());
    assert_eq!(import::load(&folder.join("camera.png")).unwrap().dimensions(), (900, 675));

    app(&mut ui).settings.mode = Mode::Panorama;
    app(&mut ui).export(folder.join("panorama.jpg"), Options { format: Format::Jpeg(90), location: false });
    settle(&mut ui);
    assert_eq!(import::load(&folder.join("panorama.jpg")).unwrap().height(), 332);
}

#[test]
fn reports_problems() {
    let mut ui = start();
    open(&mut ui, &root().join("Cargo.toml"));
    assert!(matches!(app(&mut ui).notice(), Some(Err(e)) if e.contains("Cargo.toml")));
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    assert!(app(&mut ui).notice().is_none());
    app(&mut ui).export(PathBuf::from("/nonexistent/folder/a.png"), Options { format: Format::Png, location: false });
    settle(&mut ui);
    assert!(matches!(app(&mut ui).notice(), Some(Err(_))));
    screenshot(&mut ui, "9-error");
}
