//! Finding out whether a newer version has been published on GitHub.

use std::time::Duration;

/// Always leads to the newest release.
pub const PAGE: &str = "https://github.com/BenoitLefebvre/Ben-s-Fisheye-Processor/releases/latest";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml has a plain version")
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| part.parse().ok());
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Asks GitHub for the newest version. Nothing about the user or their photos
/// is sent: the page redirects to an address that ends with the version.
pub fn latest() -> Result<Version, String> {
    let answer = ureq::head(PAGE)
        .config()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    let address = answer.headers().get("location").and_then(|a| a.to_str().ok());
    address.and_then(version_in).ok_or_else(|| "GitHub's answer has no version".into())
}

fn version_in(address: &str) -> Option<Version> {
    Version::parse(address.rsplit_once("/releases/tag/v")?.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_versions() {
        let page = "https://github.com/someone/app/releases/tag/";
        assert_eq!(version_in(&format!("{page}v1.12.3")), Some(Version(1, 12, 3)));
        for wrong in ["v1.2", "v1.2.3.4", "v1.2.x", "1.2.3", "v1.2.3-beta", ""] {
            assert_eq!(version_in(&format!("{page}{wrong}")), None, "{wrong}");
        }
        assert_eq!(version_in("https://github.com/login"), None);
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn compares_numbers_and_not_text() {
        assert!(Version(1, 10, 0) > Version(1, 9, 9));
        assert!(Version(2, 0, 0) > Version(1, 99, 99));
        assert!(Version(1, 4, 0) <= Version(1, 4, 0));
    }

    /// Needs the internet: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn asks_github() {
        assert!(latest().unwrap() >= Version(1, 3, 1));
    }
}
