//! What the app remembers between launches: the kind of lens, and whether to
//! check for updates.

use crate::geometry::Lens;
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

/// The usual lens if nothing readable was saved.
pub fn lens(folder: &Path) -> Lens {
    let saved = std::fs::read_to_string(folder.join(LENS)).unwrap_or_default();
    Lens::ALL.into_iter().find(|lens| format!("{lens:?}") == saved.trim()).unwrap_or_default()
}

pub fn save_lens(folder: &Path, lens: Lens) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(LENS), format!("{lens:?}\n"))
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
    fn the_lens_is_remembered() {
        let folder = empty_folder("preferences-lens");
        assert_eq!(lens(&folder), Lens::Equidistant);
        for kind in Lens::ALL {
            save_lens(&folder, kind).unwrap();
            assert_eq!(lens(&folder), kind);
        }
        std::fs::write(folder.join(LENS), "nonsense").unwrap();
        assert_eq!(lens(&folder), Lens::Equidistant);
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
