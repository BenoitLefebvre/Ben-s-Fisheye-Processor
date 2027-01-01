//! Drives the real interface without a window. Screenshots of each step are
//! written to `target/interface/`.

use eframe::egui::{self, Vec2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use fisheye_processor::app::{App, MIN_SIZE};
use fisheye_processor::geometry::{EdgeAim, Lens, Projection, Side};
use fisheye_processor::settings::Mode;
use fisheye_processor::updates::Version;
use fisheye_processor::{export::{self, Format, Options}, import};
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
    ui.get_by_label("Open a photo");
    assert!(ui.query_by_label("Zoom").is_none() && ui.query_by_label("Advanced").is_none());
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
fn picture(ui: &Ui) -> egui::Pos2 {
    ui.get_by_label("Picture").rect().center()
}

fn advanced(ui: &mut Ui) {
    ui.get_by_label("Advanced").click();
    ui.run_steps(4);
}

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

fn drag_picture(ui: &mut Ui, by: Vec2) {
    let from = picture(ui);
    drag(ui, from, by);
}

fn scroll_picture(ui: &mut Ui, lines: f32) {
    let at = picture(ui);
    scroll(ui, at, lines);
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
    drag_picture(&mut ui, vec2(120.0, 60.0));
    let s = app(&mut ui).settings;
    let moved = s.camera_view().project_dome_point([0.0, 1.0, 0.0]).unwrap();
    assert!(moved[0] > 0.2 && moved[1] < -0.1, "{moved:?}");
    assert_ne!(before, screenshot(&mut ui, "3-aimed"));

    scroll_picture(&mut ui, 5.0);
    assert!(app(&mut ui).settings.focal_length > 19.5);

    // Natural is for those who want it; the correction belongs to it.
    assert_eq!(app(&mut ui).settings.projection, Projection::Straight);
    assert!(ui.query_by_label("Natural").is_none());
    advanced(&mut ui);
    assert!(ui.query_by_label("AI Rectilinear Processing").is_none());
    ui.get_by_label("Natural").click();
    settle(&mut ui);
    // Correction finds a distortion and changes the picture.
    ui.get_by_label("AI Rectilinear Processing").click();
    settle(&mut ui);
    assert!(app(&mut ui).settings.correct);
    // It is still applied with the controls closed.
    advanced(&mut ui);
    let corrected = screenshot(&mut ui, "4-corrected");
    app(&mut ui).settings.strength = 5.0;
    settle(&mut ui);
    assert_ne!(corrected, screenshot(&mut ui, "5-corrected-more"));
}

#[test]
fn straight_lines_level_and_grid() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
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
    advanced(&mut ui);
    ui.get_by_label("Keep Lines Upright").click();
    settle(&mut ui);
    // The edge starts on the picture's lower border.
    let s = app(&mut ui).settings;
    assert!(s.slides() && s.edge.height.is_none());
    let bottom = s.camera_view().project_dome_point([1.0, 0.0, 0.0]).unwrap();
    assert!(bottom[0].abs() < 1e-3 && (bottom[1] + 1.0).abs() < 1e-3, "{bottom:?}");
    screenshot(&mut ui, "14-upright-bottom");

    // Slide up and along the edge, then back until it snaps.
    drag_picture(&mut ui, vec2(-50.0, 100.0));
    let s = app(&mut ui).settings;
    assert!(s.edge.height.unwrap() > s.edge_half() && s.edge.azimuth > 0.05, "{:?}", s.edge);
    screenshot(&mut ui, "15-upright-slid");
    drag_picture(&mut ui, vec2(0.0, -96.0));
    assert_eq!(app(&mut ui).settings.edge.height, None);
    drag_picture(&mut ui, vec2(0.0, 60.0));
    ui.get_by_label("Touch Border").click();
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.edge.height, None);
    // The edge stays on the border when zooming.
    scroll_picture(&mut ui, 5.0);
    let s = app(&mut ui).settings;
    assert!(s.focal_length > 19.5 && s.edge.height.is_none());

    ui.get_by_label("Right").click();
    settle(&mut ui);
    screenshot(&mut ui, "16-upright-right");
    // Dragging the frame on the photo works too.
    let before = app(&mut ui).settings.edge;
    let photo = ui.get_by_label("Round photo").rect();
    drag(&mut ui, photo.center() + vec2(photo.width() * 0.3, 0.0), vec2(-40.0, 50.0));
    let after = app(&mut ui).settings.edge;
    assert!(after.height.unwrap() > 0.5 && after.azimuth < before.azimuth, "{after:?}");
    ui.get_by_label("Re-center").click();
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.edge, EdgeAim::new(Side::Right));

    // Back to tilting, still pointing the same way.
    ui.get_by_label("Keep Lines Upright").click();
    settle(&mut ui);
    let s = app(&mut ui).settings;
    assert!(!s.slides() && s.rotation[0] < -0.5, "{:?}", s.rotation);
}

/// Where the camera points, on the round photo: from its middle, in radii.
fn aim(ui: &mut Ui) -> Vec2 {
    let s = app(ui).settings;
    s.place(s.camera_view().dome_point_at([0.0; 2])).into()
}

#[test]
fn aiming_on_the_round_photo() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let photo = ui.get_by_label("Round photo").rect();
    let (middle, radius) = (photo.center(), photo.width() / 2.0);
    let near = |a: Vec2, b: Vec2| (a - b).length() < 0.01;

    // From inside the frame, a drag moves it along.
    drag(&mut ui, middle + vec2(30.0, 20.0), vec2(0.4, -0.2) * radius);
    let now = aim(&mut ui);
    assert!(near(now, vec2(0.4, -0.2)), "{now:?}");
    screenshot(&mut ui, "22-aimed-on-photo");
    // A click elsewhere brings it there, and dragging goes on from there.
    let far = vec2(-0.5, 0.6);
    ui.drag_at(middle + far * radius);
    ui.run_steps(2);
    let now = aim(&mut ui);
    assert!(near(now, far), "{now:?}");
    ui.hover_at(middle);
    ui.run_steps(1);
    ui.drop_at(middle);
    ui.run_steps(2);
    let now = aim(&mut ui);
    assert!(near(now, Vec2::ZERO), "{now:?}");
    // Beyond the edge it stays on the edge.
    drag(&mut ui, middle, vec2(0.0, 1.4) * radius);
    assert!((aim(&mut ui).length() - 1.0).abs() < 0.01);

    let before = app(&mut ui).settings.focal_length;
    scroll(&mut ui, middle, 5.0);
    assert!(app(&mut ui).settings.focal_length > before);
}

#[test]
fn fits_the_smallest_window() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    ui.set_size(MIN_SIZE);
    ui.run_steps(4);
    advanced(&mut ui);
    let check = |ui: &mut Ui, name: &str| {
        settle(ui);
        screenshot(ui, name);
        let (photo, picture) = (ui.get_by_label("Round photo").rect(), ui.get_by_label("Picture").rect());
        assert!(photo.width() > 200.0 && picture.height() > 50.0, "{photo} {picture}");
        assert!(photo.right() < picture.left() && picture.right() < MIN_SIZE.x);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, MIN_SIZE);
        for label in ["Advanced", "Add Picture", "Reset All", "Adjust Circle", "Turn Photo", "Lens Covers", "Tilt", "Down"] {
            for widget in ui.query_all_by_label(label) {
                let rect = widget.rect();
                assert!(window.contains_rect(rect) && rect.top() > photo.bottom(), "{label} {rect}");
            }
        }
    };
    // With everything that takes space: several pictures, and the longest rows.
    ui.get_by_label("Add Picture").click();
    settle(&mut ui);
    ui.get_by_label("Keep Level").click();
    check(&mut ui, "26-smallest-level");
    ui.get_by_label("Keep Lines Upright").click();
    settle(&mut ui);
    drag_picture(&mut ui, vec2(0.0, 60.0));
    let last = ui.get_by_label("Top").rect();
    assert!(last.bottom() < MIN_SIZE.y && last.right() < MIN_SIZE.x, "{last}");
    ui.get_by_label("Touch Border");
    check(&mut ui, "23-smallest-upright");
    ui.get_by_label("Natural").click();
    settle(&mut ui);
    ui.get_by_label("AI Rectilinear Processing").click();
    check(&mut ui, "24-smallest-natural");
    ui.get_by_label("Panorama").click();
    check(&mut ui, "25-smallest-panorama");
}

/// A copy of a test photo that names its lens.
fn photo_taken_with(name: &str, file: &str) -> PathBuf {
    use exif::{Field, In, Tag, Value, experimental::Writer};
    let field = Field { tag: Tag::LensModel, ifd_num: In::PRIMARY, value: Value::Ascii(vec![name.into()]) };
    let (mut writer, mut details) = (Writer::new(), std::io::Cursor::new(Vec::new()));
    writer.push_field(&field);
    writer.write(&mut details, false).unwrap();
    let photo = import::load(&root().join("tests/fixtures/source.png")).unwrap();
    let path = root().join("target/interface").join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    export::save(&photo, Format::Png, Some(details.into_inner()), &path).unwrap();
    path
}

#[test]
fn the_lens_comes_from_the_photo_or_is_remembered() {
    let folder = root().join("target/interface/remembered-lens");
    let _ = std::fs::remove_dir_all(&folder);
    let unnamed = root().join("tests/fixtures/source.png");
    let canon = photo_taken_with("EF8-15mm f/4L FISHEYE USM", "canon.png");
    let other = photo_taken_with("Some 8mm Lens", "other.png");
    let launch = || {
        let mut ui = start();
        app(&mut ui).remember_in(folder.clone());
        ui
    };
    let lens = |ui: &mut Ui| app(ui).settings.lens;
    let choose = |ui: &mut Ui, lens: Lens| {
        app(ui).settings.lens = lens;
        settle(ui);
    };

    let mut ui = launch();
    open(&mut ui, &unnamed);
    assert_eq!(lens(&mut ui), Lens::Equidistant);
    let before = screenshot(&mut ui, "17-lens-usual");
    choose(&mut ui, Lens::Orthographic);
    assert_ne!(before, screenshot(&mut ui, "18-lens-orthographic"));
    advanced(&mut ui);
    ui.get_by_label("Reset All").click();
    settle(&mut ui);
    assert_eq!(lens(&mut ui), Lens::Orthographic);
    advanced(&mut ui);

    // A known lens is right from the start, whatever was chosen for others.
    open(&mut ui, &canon);
    assert_eq!(lens(&mut ui), Lens::Equisolid);
    advanced(&mut ui);
    ui.get_by_label("Right for the EF8-15mm f/4L FISHEYE USM");
    // An unknown one starts with the last choice, then has its own.
    open(&mut ui, &other);
    assert_eq!(lens(&mut ui), Lens::Orthographic);
    app(&mut ui).settings.covers = 200.0;
    choose(&mut ui, Lens::Stereographic);

    let mut ui = launch();
    for (photo, expected) in [
        (&unnamed, Lens::Orthographic),
        (&other, Lens::Stereographic),
        (&canon, Lens::Equisolid),
    ] {
        open(&mut ui, photo);
        assert_eq!(lens(&mut ui), expected, "{photo:?}");
        let covers = if photo == &other { 200.0 } else { 180.0 };
        assert_eq!(app(&mut ui).settings.covers, covers, "{photo:?}");
    }
    // The user knows better.
    choose(&mut ui, Lens::Equidistant);
    let mut ui = launch();
    open(&mut ui, &canon);
    assert_eq!(lens(&mut ui), Lens::Equidistant);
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
    drag_picture(&mut ui, vec2(100.0, 0.0));
    wait_for_undo_step(&mut ui);
    let aimed = app(&mut ui).settings;
    advanced(&mut ui);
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

fn press(ui: &mut Ui, modifiers: egui::Modifiers, key: egui::Key) {
    ui.key_press_modifiers(modifiers, key);
    ui.run_steps(3);
}

#[test]
fn several_pictures_from_one_photo() {
    let folder = root().join("target/interface/exports-all");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let source = root().join("tests/fixtures/source.png");
    let mut ui = start();
    open(&mut ui, &source);
    assert!(ui.query_by_label("Export All").is_none());
    drag_picture(&mut ui, vec2(150.0, 0.0));
    let first = app(&mut ui).settings;
    for (by, name) in [(vec2(-300.0, 100.0), "Picture 2"), (vec2(100.0, 150.0), "Picture 3")] {
        ui.get_by_label("Add Picture").click();
        settle(&mut ui);
        ui.get_by_label(name);
        drag_picture(&mut ui, by);
        wait_for_undo_step(&mut ui);
    }
    let third = app(&mut ui).settings;
    screenshot(&mut ui, "27-three-pictures");
    assert_eq!(app(&mut ui).pictures().len(), 3);

    // Each keeps its own view, and they share the photo's settings.
    app(&mut ui).settings.covers = 190.0;
    ui.run_steps(2);
    ui.get_by_label("Picture 1").click();
    ui.run_steps(3);
    let shown = app(&mut ui).settings;
    assert_eq!((shown.rotation, shown.covers), (first.rotation, 190.0));
    ui.get_by_label("Panorama").click();
    settle(&mut ui);
    ui.get_by_label("Picture 3").click();
    ui.run_steps(3);
    let shown = app(&mut ui).settings;
    assert_eq!((shown.rotation, shown.mode), (third.rotation, Mode::VirtualCamera));

    let options = Options { format: Format::Png, location: false };
    std::fs::write(folder.join("source_panorama_1.png"), "mine").unwrap();
    app(&mut ui).export_all(&folder, options);
    settle(&mut ui);
    assert!(matches!(app(&mut ui).notice(), Some(Ok(text)) if text.contains("3 pictures")), "{:?}", app(&mut ui).notice());
    let mut saved: Vec<String> = std::fs::read_dir(&folder).unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    saved.sort();
    println!("{saved:?}");
    assert_eq!(saved.len(), 4);
    assert_eq!(std::fs::read(folder.join("source_panorama_1.png")).unwrap(), b"mine");
    let pictures: Vec<_> = saved.iter().filter_map(|f| import::load(&folder.join(f)).ok()).collect();
    assert_eq!(pictures.len(), 3);
    assert!(pictures[0] != pictures[1] && pictures[1] != pictures[2]);

    // Removing one can be undone.
    ui.get_by_label("Remove").click();
    wait_for_undo_step(&mut ui);
    assert_eq!(app(&mut ui).pictures().len(), 2);
    press(&mut ui, egui::Modifiers::COMMAND, egui::Key::Z);
    assert_eq!(app(&mut ui).pictures().len(), 3);
    assert_eq!(app(&mut ui).settings.rotation, third.rotation);
    // A new photo starts again with one.
    open(&mut ui, &source);
    assert_eq!(app(&mut ui).pictures().len(), 1);
}

#[test]
fn a_correction_goes_to_the_picture_it_was_made_for() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    app(&mut ui).settings.projection = Projection::Natural;
    ui.run_steps(2);
    ui.get_by_label("Add Picture").click();
    ui.run_steps(2);
    app(&mut ui).settings.correct = true;
    ui.run_steps(1);
    ui.get_by_label("Picture 1").click();
    settle(&mut ui);
    let pictures = app(&mut ui).pictures().to_vec();
    assert!(!pictures[0].settings.correct && pictures[0].distortion.is_none());
    assert!(pictures[1].settings.correct);
    ui.get_by_label("Picture 2").click();
    settle(&mut ui);
    assert!(app(&mut ui).pictures()[1].distortion.is_some());
}

#[test]
fn larger_view_and_arrow_keys() {
    use egui::{Key, Modifiers};
    let mut ui = start();
    // Nothing to enlarge yet.
    press(&mut ui, Modifiers::NONE, Key::Space);
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let small = ui.get_by_label("Picture").rect();
    press(&mut ui, Modifiers::NONE, Key::Space);
    settle(&mut ui);
    let large = ui.get_by_label("Picture").rect();
    assert!(large.area() > small.area() * 1.5, "{small} {large}");
    assert!(ui.query_by_label("Round photo").is_none() && ui.query_by_label("Zoom").is_none());
    screenshot(&mut ui, "28-larger");

    // Aiming works there too: right shows what is on the right.
    let before = app(&mut ui).settings.camera_view();
    press(&mut ui, Modifiers::NONE, Key::ArrowRight);
    let after = app(&mut ui).settings.camera_view();
    let small_step = before.project_dome_point(after.dome_point_at([0.0; 2])).unwrap();
    assert!(small_step[0] > 0.005 && small_step[1].abs() < 1e-3, "{small_step:?}");
    press(&mut ui, Modifiers::SHIFT, Key::ArrowUp);
    let up = after.project_dome_point(app(&mut ui).settings.camera_view().dome_point_at([0.0; 2])).unwrap();
    assert!(up[1] > small_step[0] * 5.0 && up[0].abs() < 1e-3, "{up:?}");

    press(&mut ui, Modifiers::NONE, Key::Escape);
    assert!(ui.query_by_label("Round photo").is_some());
    // The keys still aim after using the controls.
    for control in ["Zoom", "Keep Level", "3:2", "Grid"] {
        let at = ui.query_all_by_label(control).last().unwrap().rect().center();
        drag(&mut ui, at, Vec2::ZERO);
        let (before, aim) = (app(&mut ui).settings, app(&mut ui).settings.rotation);
        press(&mut ui, Modifiers::NONE, Key::ArrowLeft);
        let after = app(&mut ui).settings;
        assert!(after.rotation != aim && after.focal_length == before.focal_length, "{control}");
    }
    ui.get_by_label("Larger").click();
    ui.run_steps(3);
    assert!(ui.query_by_label("Round photo").is_none());
    press(&mut ui, Modifiers::NONE, Key::Space);
    assert!(ui.query_by_label("Round photo").is_some());

    ui.get_by_label("Panorama").click();
    settle(&mut ui);
    press(&mut ui, Modifiers::SHIFT, Key::ArrowUp);
    assert!(app(&mut ui).settings.panorama_tilt > 1.0);
}

#[test]
fn keeps_level() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    app(&mut ui).settings.rotation = [0.6, 0.5];
    settle(&mut ui);
    let before = screenshot(&mut ui, "29-not-level");
    ui.get_by_label("Keep Level").click();
    settle(&mut ui);
    let s = app(&mut ui).settings;
    assert!(s.level);
    assert_ne!(before, screenshot(&mut ui, "30-level"));
    // Up is above the middle, whichever way the camera turns.
    let upright = |ui: &mut Ui| {
        let s = app(ui).settings;
        let up = s.zenith;
        let view = s.camera_view();
        let middle = view.dome_point_at([0.0; 2]);
        let step = std::array::from_fn(|i| middle[i] + 0.05 * up[i]);
        let [x, y] = view.project_dome_point(fisheye_processor::geometry::normalize(step)).unwrap();
        assert!(x.abs() < 1e-3 && y > 0.0, "{x} {y}");
    };
    upright(&mut ui);
    drag_picture(&mut ui, vec2(-60.0, 40.0));
    upright(&mut ui);
    ui.get_by_label("Up").click();
    settle(&mut ui);
    assert!(app(&mut ui).settings.zenith[1] > 0.8);
    screenshot(&mut ui, "31-level-up");
}

#[test]
fn lenses_wider_than_half_a_sphere() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let before = screenshot(&mut ui, "32-covers-180");
    app(&mut ui).settings.covers = 220.0;
    settle(&mut ui);
    assert_ne!(before, screenshot(&mut ui, "33-covers-220"));
    // The camera can look behind itself, up to the circle's edge.
    let photo = ui.get_by_label("Round photo").rect();
    drag(&mut ui, photo.center(), vec2(photo.width() * 0.7, 0.0));
    let s = app(&mut ui).settings;
    let direction = s.camera_view().dome_point_at([0.0; 2]);
    assert!((direction[1].acos().to_degrees() - 110.0).abs() < 1.0, "{direction:?}");
    screenshot(&mut ui, "34-looking-behind");
    // This kind of lens cannot be that wide.
    app(&mut ui).settings.lens = Lens::Orthographic;
    advanced(&mut ui);
    settle(&mut ui);
    assert_eq!(app(&mut ui).settings.covers, 180.0);
}

#[test]
fn circle_editor() {
    let mut ui = start();
    open(&mut ui, &root().join("tests/fixtures/source.png"));
    let found = app(&mut ui).settings.circle.unwrap();
    advanced(&mut ui);
    ui.get_by_label("Adjust Circle").click();
    settle(&mut ui);
    // The photo is 900 x 600 pixels; its middle is the editor's.
    let editor = ui.get_by_label("Circle editor").rect();
    let scale = ((editor.width() - 80.0) / 900.0).min((editor.height() - 80.0) / 600.0);
    let on_screen = |p: [f32; 2]| editor.center() + (vec2(p[0], p[1]) - vec2(450.0, 300.0)) * scale;
    drag(&mut ui, on_screen([480.0, 300.0]), vec2(50.0, -20.0) * scale);
    let moved = app(&mut ui).settings.circle.unwrap();
    assert!((moved.center[0] - found.center[0] - 50.0).abs() < 2.0, "{moved:?}");
    assert!((moved.center[1] - found.center[1] + 20.0).abs() < 2.0, "{moved:?}");
    assert_eq!(moved.radius, found.radius);
    drag(&mut ui, on_screen([moved.center[0] + moved.radius, moved.center[1]]), vec2(-50.0, 0.0) * scale);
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

    // The picture is 60 degrees tall.
    let expected = 60.0 * 60.0 / ui.get_by_label("Picture").rect().height();
    drag_picture(&mut ui, vec2(0.0, 60.0));
    settle(&mut ui);
    let tilt = app(&mut ui).settings.panorama_tilt;
    assert!((tilt - expected).abs() < 0.5, "{tilt} {expected}");
    screenshot(&mut ui, "13-panorama-up");
    scroll_picture(&mut ui, 5.0);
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
