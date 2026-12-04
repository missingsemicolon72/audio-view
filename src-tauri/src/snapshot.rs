//! Dev check (`--snapshot-dir`): saves PNG pictures the page made of its own canvases, so a
//! run can be looked at afterwards. The page draws the bass glow and the HUD onto a dark
//! stand-in background; the desktop is never captured. Only the folder named on the command
//! line is written to, and only under names made of lowercase letters, digits and hyphens.

use std::path::{Path, PathBuf};

/// Largest picture accepted, in bytes. A 4K canvas of flat colour compresses far below this.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Longest name accepted, in characters, without the `.png` extension.
const MAX_NAME_CHARS: usize = 40;

/// Whether `name` is a plain file stem we are willing to write.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_CHARS
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Writes `bytes` to `<dir>/<name>.png` and returns the path.
pub fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err(format!(
            "snapshot name {name:?}: use 1 to {MAX_NAME_CHARS} lowercase letters, digits or hyphens"
        ));
    }
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(format!(
            "snapshot {name}: {} bytes is outside 1 to {MAX_BYTES}",
            bytes.len()
        ));
    }
    // Every PNG starts with these eight bytes; anything else is not a picture from the page.
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Err(format!("snapshot {name}: not a PNG"));
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("snapshot: could not create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{name}.png"));
    std::fs::write(&path, bytes)
        .map_err(|e| format!("snapshot: could not write {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_HEADER: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "audioview-snapshot-test-{}-{tag}",
            std::process::id()
        ))
    }

    #[test]
    fn accepts_plain_names_only() {
        assert!(valid_name("peak"));
        assert!(valid_name("frame-02"));
        for bad in [
            "",
            "Peak",
            "../peak",
            "a/b",
            "a\\b",
            "a.png",
            "a b",
            &"x".repeat(41),
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn writes_a_png_into_the_folder() {
        let dir = scratch("ok");
        let mut bytes = PNG_HEADER.to_vec();
        bytes.extend_from_slice(b"rest of the file");
        let path = write(&dir, "peak", &bytes).unwrap();
        assert_eq!(path, dir.join("peak.png"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_bad_names_sizes_and_content() {
        let dir = scratch("bad");
        let mut png = PNG_HEADER.to_vec();
        png.push(0);
        assert!(write(&dir, "../escape", &png).is_err());
        assert!(write(&dir, "peak", &[]).is_err());
        assert!(write(&dir, "peak", b"GIF89a not a png").is_err());
        let mut huge = PNG_HEADER.to_vec();
        huge.resize(MAX_BYTES + 1, 0);
        assert!(write(&dir, "peak", &huge).is_err());
        assert!(!dir.exists(), "nothing is created for a refused snapshot");
    }
}
