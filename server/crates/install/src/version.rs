//! Version numbers: three plain numbers, as in "1.12.0".

/// This program's version.
#[cfg(not(any(test, feature = "testing")))]
pub fn version() -> &'static str {
    env!("DOTDASH_VERSION")
}

/// Tests turn one program into many versions by adding text to the end of the file.
#[cfg(any(test, feature = "testing"))]
pub fn version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| trailer("version").unwrap_or_else(|| env!("DOTDASH_VERSION").into()))
}

/// `name=value;` in the text added to the end of this program.
#[cfg(feature = "testing")]
pub fn trailer(name: &str) -> Option<String> {
    let file = std::fs::read(std::env::current_exe().ok()?).ok()?;
    let text = String::from_utf8_lossy(&file[file.len().saturating_sub(200)..]).into_owned();
    let text = text.rsplit_once("DOTDASH-TRIAL ")?.1;
    text.split(';').find_map(|part| part.strip_prefix(name)?.strip_prefix('=')).map(str::to_string)
}
#[cfg(all(test, not(feature = "testing")))]
fn trailer(_name: &str) -> Option<String> {
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    /// Strict, because the text also ends up in web addresses and file checks. Test versions such as "1.0.0-beta" are
    /// not for automatic updates, so they are refused.
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.split('.').map(|part| {
            let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) && (part == "0" || !part.starts_with('0'));
            plain.then(|| part.parse::<u32>().ok()).flatten()
        });
        let version = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_numbers_not_letters() {
        let v = |text| Version::parse(text).unwrap();
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("1.2.3") == v("1.2.3"));
        assert_eq!(v("1.20.3").to_string(), "1.20.3");
    }

    #[test]
    fn refuses_anything_unusual() {
        for text in ["", "1", "1.2", "1.2.3.4", "1.2.3-beta", "1.02.3", "+1.2.3", "1.2.x", "1..3", " 1.2.3", "1.2.99999999999", "../1.2.3"] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }

    #[test]
    fn this_version_is_one() {
        assert!(Version::parse(env!("DOTDASH_VERSION")).is_some());
    }
}
