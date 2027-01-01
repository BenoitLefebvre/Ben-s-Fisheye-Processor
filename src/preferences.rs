//! What the app remembers between launches: the kind of each lens, and whether
//! to check for updates.

use crate::geometry::{COVERS_MAX, COVERS_MIN, Lens};
use std::path::{Path, PathBuf};

const LENS: &str = "lens.txt";
const UPDATES: &str = "check-for-updates.txt";

/// Where this system keeps settings, if it says.
pub fn folder() -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let folder = if cfg!(target_os = "macos") {
        from("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        from("APPDATA")?
    } else {
        from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")))?
    };
    Some(folder.join("Bens-Fisheye-Processor"))
}

/// A lens and what it covers from edge to edge, in degrees.
pub type Choice = (Lens, f32);
/// Left out of the file, as most lenses cover this.
const USUAL: f32 = 180.0;

fn read(text: &str) -> Option<Choice> {
    let mut words = text.split_whitespace();
    let kind = words.next()?;
    let lens = Lens::ALL.into_iter().find(|lens| format!("{lens:?}") == kind)?;
    let covers = words.next().and_then(|w| w.parse().ok()).filter(|c| (COVERS_MIN..=COVERS_MAX).contains(c));
    Some((lens, covers.unwrap_or(USUAL)))
}

fn write((lens, covers): Choice) -> String {
    if covers == USUAL { format!("{lens:?}") } else { format!("{lens:?} {covers}") }
}

/// The choice made for a lens. The first line is the last choice made for photos
/// that don't name their lens; the others are a choice, a tab and a name.
pub fn lens(folder: &Path, name: Option<&str>) -> Option<Choice> {
    let saved = std::fs::read_to_string(folder.join(LENS)).ok()?;
    read(match name {
        None => saved.lines().next()?,
        Some(name) => saved.lines().skip(1).filter_map(|l| l.split_once('\t')).find(|l| l.1 == name)?.0,
    })
}

pub fn save_lens(folder: &Path, name: Option<&str>, choice: Choice) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let saved = std::fs::read_to_string(folder.join(LENS)).unwrap_or_default();
    let mut lines = saved.lines();
    let mut first = lines.next().unwrap_or_default().to_owned();
    let mut others: Vec<String> = lines
        .filter(|line| line.split_once('\t').is_some_and(|(_, other)| Some(other) != name))
        .map(str::to_owned)
        .collect();
    match name {
        None => first = write(choice),
        Some(name) => others.push(format!("{}\t{name}", write(choice))),
    }
    others.insert(0, first);
    std::fs::write(folder.join(LENS), others.join("\n") + "\n")
}

/// Yes, unless the user turned it off.
pub fn check_updates(folder: &Path) -> bool {
    !std::fs::read_to_string(folder.join(UPDATES)).is_ok_and(|saved| saved.trim() == "off")
}

pub fn save_check_updates(folder: &Path, check: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(UPDATES), if check { "on\n" } else { "off\n" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_folder(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-output").join(name);
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn lenses_are_remembered_by_name() {
        let folder = empty_folder("preferences-lens");
        assert_eq!(lens(&folder, None), None);
        for choice in Lens::ALL.map(|kind| (kind, 180.0)) {
            save_lens(&folder, None, choice).unwrap();
            assert_eq!(lens(&folder, None), Some(choice));
        }
        let (first, second) = ((Lens::Equisolid, 180.0), (Lens::Stereographic, 220.0));
        for (name, choice) in [("A 8mm", first), ("B", (Lens::Equidistant, 195.0)), ("A 8mm", second)] {
            save_lens(&folder, Some(name), choice).unwrap();
            assert_eq!(lens(&folder, Some(name)), Some(choice));
        }
        assert_eq!(lens(&folder, Some("B")), Some((Lens::Equidistant, 195.0)));
        assert_eq!(lens(&folder, Some("C")), None);
        assert_eq!(lens(&folder, None), Some((Lens::Orthographic, 180.0)));
        // Versions before 1.5 wrote a single word.
        std::fs::write(folder.join(LENS), "Equisolid\n").unwrap();
        assert_eq!(lens(&folder, None), Some(first));
        std::fs::write(folder.join(LENS), "nonsense").unwrap();
        assert_eq!(lens(&folder, None), None);
        // A name alone does not change the choice for other photos.
        let folder = empty_folder("preferences-lens-named");
        save_lens(&folder, Some("A"), first).unwrap();
        assert_eq!((lens(&folder, None), lens(&folder, Some("A"))), (None, Some(first)));
    }

    #[test]
    fn checking_for_updates_is_remembered() {
        let folder = empty_folder("preferences-updates");
        assert!(check_updates(&folder));
        for check in [false, true] {
            save_check_updates(&folder, check).unwrap();
            assert_eq!(check_updates(&folder), check);
        }
    }
}
