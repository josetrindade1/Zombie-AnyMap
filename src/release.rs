//! Pure part of the update check: versions and GitHub's "latest release" answer. No engine, no network.

pub const DOWNLOAD_PREFIX: &str = "https://github.com/josetrindade1/Zombie-AnyMap/releases/download/";
pub const ASSET: &str = "zombie_anymap.dll";

pub type Version = (u32, u32, u32);

pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let mut parts = s.split(['-', '+']).next()?.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Text right after `"key":` for every occurrence of the key.
fn values<'a>(json: &'a str, key: &str) -> impl Iterator<Item = (usize, &'a str)> + 'a {
    let needle = format!("\"{key}\"");
    let mut at = 0;
    std::iter::from_fn(move || loop {
        let found = at + json[at..].find(&needle)?;
        at = found + needle.len();
        if let Some(v) = json[at..].trim_start().strip_prefix(':') {
            return Some((found, v.trim_start()));
        }
    })
}

/// A JSON string without escapes (tags, file names and URLs have none).
fn text(v: &str) -> Option<&str> {
    let v = v.strip_prefix('"')?;
    let s = &v[..v.find('"')?];
    (!s.contains('\\')).then_some(s)
}

#[derive(Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// download address and size of the mod DLL, when the release has it as a loose file
    pub dll: Option<(String, u64)>,
}

pub fn parse_release(json: &str) -> Option<Release> {
    let version = parse_version(text(values(json, "tag_name").next()?.1)?)?;
    let dll = values(json, "name").find(|(_, v)| text(v) == Some(ASSET)).and_then(|(pos, _)| {
        let rest = &json[pos..];
        let size: u64 = values(rest, "size").next()?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
        let url = text(values(rest, "browser_download_url").next()?.1)?;
        (url.starts_with(DOWNLOAD_PREFIX) && url.ends_with(ASSET)).then(|| (url.to_string(), size))
    });
    Some(Release { version, dll })
}

/// Does this look like the whole Windows DLL that was announced?
pub fn valid_download(data: &[u8], size: u64) -> bool {
    data.len() as u64 == size && data.len() > 100_000 && data.starts_with(b"MZ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.10.2"), Some((1, 10, 2)));
        assert_eq!(parse_version("1.3"), Some((1, 3, 0)));
        assert_eq!(parse_version("latest"), None);
        assert!(parse_version("v1.10.0") > parse_version("v1.9.9"));
    }

    #[test]
    fn reads_a_release() {
        let url = format!("{DOWNLOAD_PREFIX}v1.4.0/zombie_anymap.dll");
        let json = format!(
            r#"{{"tag_name": "v1.4.0", "name": "Zombie AnyMap v1.4.0", "assets": [
            {{"name":"ZombieAnyMap-v1.4.0-windows.zip","size":10,"browser_download_url":"x"}},
            {{"name": "zombie_anymap.dll", "uploader": {{"login": "a"}}, "size": 2500000, "browser_download_url": "{url}"}}]}}"#
        );
        assert_eq!(parse_release(&json), Some(Release { version: (1, 4, 0), dll: Some((url, 2_500_000)) }));
        let foreign = json.replace("josetrindade1", "someone");
        assert_eq!(parse_release(&foreign).unwrap().dll, None);
        assert_eq!(parse_release(r#"{"message": "Not Found"}"#), None);
    }

    #[test]
    fn rejects_bad_downloads() {
        let mut d = vec![0u8; 200_000];
        assert!(!valid_download(&d, 200_000));
        d[..2].copy_from_slice(b"MZ");
        assert!(valid_download(&d, 200_000));
        assert!(!valid_download(&d, 200_001));
    }
}
