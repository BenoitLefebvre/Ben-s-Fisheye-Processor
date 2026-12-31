//! What the app remembers between launches: the kind of lens.

use crate::geometry::Lens;
use std::path::{Path, PathBuf};

/// Where this system keeps settings, if it says.
pub fn file() -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let folder = if cfg!(target_os = "macos") {
        from("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        from("APPDATA")?
    } else {
        from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")))?
    };
    Some(folder.join("Bens-Fisheye-Processor/lens.txt"))
}

/// The usual lens if nothing readable was saved.
pub fn load(file: &Path) -> Lens {
    let saved = std::fs::read_to_string(file).unwrap_or_default();
    Lens::ALL.into_iter().find(|lens| format!("{lens:?}") == saved.trim()).unwrap_or_default()
}

pub fn save(file: &Path, lens: Lens) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, format!("{lens:?}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lens_is_remembered() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-output/preferences/lens.txt");
        let _ = std::fs::remove_file(&file);
        assert_eq!(load(&file), Lens::Equidistant);
        for lens in Lens::ALL {
            save(&file, lens).unwrap();
            assert_eq!(load(&file), lens);
        }
        std::fs::write(&file, "nonsense").unwrap();
        assert_eq!(load(&file), Lens::Equidistant);
    }
}
