//! The app's files: which version is installed, a download checked against its manifest, the swap
//! that replaces the app in place, and the way back when a new app won't start.
//!
//! Errors name files by their file name only, so the log never holds the user's folder.

use crate::check::app_url;
use crate::layout::Layout;
use crate::net::Net;
use augur_sign::{Manifest, Version};
use ring::digest::{Context, SHA256};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

/// The installed app's version: None without an app; `Version::ZERO` for an app whose manifest is
/// missing or unreadable, or whose size isn't the manifest's (a file cut short), so any release
/// replaces it.
pub fn installed(layout: &Layout) -> Option<Version> {
    installed_noted(layout).0
}

/// `installed`, and a line for the log when the app's size isn't its manifest's. One look at the
/// file, as before: its metadata says both that it's there and how big it is. No hash: that would
/// read the whole app at every start.
pub fn installed_noted(layout: &Layout) -> (Option<Version>, Option<String>) {
    let size = match fs::metadata(layout.app()) {
        Ok(m) if m.is_file() => m.len(),
        _ => return (None, None),
    };
    let Some(manifest) = fs::read(layout.manifest()).ok().and_then(|bytes| Manifest::parse(&bytes).ok())
    else {
        return (Some(Version::ZERO), None);
    };
    if size != manifest.size {
        let note = format!(
            "the installed app is {size} bytes, not the {} its manifest says, so it's installed again",
            manifest.size
        );
        return (Some(Version::ZERO), Some(note));
    }
    (Some(manifest.version), None)
}

/// How long a version that failed to start is left alone before it's tried again.
pub const SKIP_FOR: u64 = 24 * 60 * 60;

/// The skip file's version, and whether it's still left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skipped {
    /// Less than `SKIP_FOR` since the skip file was written (either way, for a clock set back).
    Holds(Version),
    /// Longer: the version is tried again.
    Over(Version),
}

impl Skipped {
    /// The version, either way.
    pub fn version(self) -> Version {
        match self {
            Skipped::Holds(v) | Skipped::Over(v) => v,
        }
    }
}

/// The version that failed to start here, if any, at `now` (Unix seconds). The skip file holds the
/// version on one line, as older launchers write and read it, and its modified time says when. A file
/// whose time can't be read holds, as a skip always did.
pub fn skipped(layout: &Layout, now: u64) -> Option<Skipped> {
    let path = layout.skip();
    let version = Version::parse(fs::read_to_string(&path).ok()?.trim()).ok()?;
    let written = fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    Some(match written {
        Some(at) if now.abs_diff(at) >= SKIP_FOR => Skipped::Over(version),
        _ => Skipped::Holds(version),
    })
}

/// Clear up after a launcher that was cut off: a leftover download and a half-written manifest go,
/// and an app moved aside by a swap that never finished comes back. Returns lines for the log.
pub fn tidy(layout: &Layout) -> Vec<String> {
    let mut said = Vec::new();
    for (path, what) in
        [(layout.download(), "a leftover download"), (layout.new_manifest(), "a half-written manifest")]
    {
        if path.exists() {
            match fs::remove_file(&path) {
                Ok(()) => said.push(format!("removed {what}")),
                Err(e) => said.push(format!("couldn't remove {what}: {e}")),
            }
        }
    }
    if !layout.app().exists() && layout.old_app().exists() {
        match put_back(layout) {
            Ok(()) => said.push("put the old app back, as an update was cut off".to_string()),
            Err(e) => said.push(format!("couldn't put the old app back: {e}")),
        }
    }
    said
}

/// Download the app `manifest` names into the download file, and check its size and SHA-256.
/// `progress` hears the bytes so far and returns false to stop. On any failure nothing is left.
pub fn download(
    net: &dyn Net,
    layout: &Layout,
    manifest: &Manifest,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<(), String> {
    fs::create_dir_all(layout.app_dir()).map_err(|e| format!("can't make the app folder: {e}"))?;
    let result = fetch_checked(net, layout, manifest, progress);
    if result.is_err() {
        let _ = fs::remove_file(layout.download());
    }
    result
}

fn fetch_checked(
    net: &dyn Net,
    layout: &Layout,
    manifest: &Manifest,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<(), String> {
    let file = File::create(layout.download()).map_err(|e| format!("augur-app.download: {e}"))?;
    let mut out = Hashing { file, hash: Context::new(&SHA256), size: 0 };
    net.download(&app_url(manifest.version), manifest.size, &mut out, progress)?;
    out.file.sync_all().map_err(|e| format!("augur-app.download: {e}"))?;
    if !manifest.matches(out.size, out.hash.finish().as_ref()) {
        return Err("the download doesn't match its manifest (size or sha256)".into());
    }
    Ok(())
}

/// A file that hashes and counts what is written to it.
struct Hashing {
    file: File,
    hash: Context,
    size: u64,
}

impl Write for Hashing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.file.write(buf)?;
        self.hash.update(&buf[..n]);
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Put the checked download in the app's place. The app it replaces becomes the old app, unless an
/// old app is already there: then the current one never started, and the old one, the last known
/// to start, is kept. `manifest` is the manifest file as signed. On any failure, the old app, if
/// there is one, is put back in the app's place; if that fails too, the error says so.
pub fn swap(layout: &Layout, manifest: &[u8]) -> Result<(), String> {
    let result = move_in(layout, manifest);
    if let Err(e) = &result
        && layout.old_app().exists()
    {
        let _ = remove(&layout.app());
        if let Err(back) = put_back(layout) {
            return Err(format!("{e}; putting the old app back failed too: {back}"));
        }
    }
    result
}

fn move_in(layout: &Layout, manifest: &[u8]) -> Result<(), String> {
    if layout.old_app().exists() {
        remove(&layout.app())?;
        remove(&layout.manifest())?;
    } else if layout.app().exists() {
        // An old manifest without an old app is left from an earlier update. It goes first, so an old
        // manifest is only ever the one moved aside with the old app, and only that one is put back.
        // (With no app, nothing reads it: putting back needs an old app.)
        remove(&layout.old_manifest())?;
        rename(&layout.app(), &layout.old_app())?;
        if layout.manifest().exists() {
            rename(&layout.manifest(), &layout.old_manifest())?;
        }
    }
    rename(&layout.download(), &layout.app())?;
    write_manifest(layout, manifest)
}

/// The new app has started once: the old one isn't needed, and nothing is skipped any more.
pub fn confirm(layout: &Layout) -> Result<(), String> {
    remove(&layout.old_app())?;
    remove(&layout.old_manifest())?;
    remove(&layout.skip())
}

/// The new app, `failed`, didn't start: the old one takes its place again, and `failed` is skipped
/// for a day (`SKIP_FOR`, from the skip file's modified time). The skip is written first: if moving
/// the files fails, the next start still converges, because it skips `failed`.
pub fn roll_back(layout: &Layout, failed: Version) -> Result<(), String> {
    if !layout.old_app().exists() {
        return Err("there's no old app to go back to".into());
    }
    fs::write(layout.skip(), format!("{failed}\n")).map_err(|e| format!("augur-app.skip: {e}"))?;
    remove(&layout.app())?;
    remove(&layout.manifest())?;
    put_back(layout)
}

/// The old app (and its manifest, if any) back in the app's place.
fn put_back(layout: &Layout) -> Result<(), String> {
    rename(&layout.old_app(), &layout.app())?;
    if layout.old_manifest().exists() {
        rename(&layout.old_manifest(), &layout.manifest())?;
    }
    Ok(())
}

/// Written beside it first, and on the disk before it's renamed, so neither a cut-off write nor a
/// power cut leaves half a manifest.
fn write_manifest(layout: &Layout, manifest: &[u8]) -> Result<(), String> {
    let temp = layout.new_manifest();
    File::create(&temp)
        .and_then(|mut file| {
            file.write_all(manifest)?;
            file.sync_all()
        })
        .map_err(|e| format!("augur-app.json.new: {e}"))?;
    rename(&temp, &layout.manifest())
}

/// Tries this often, this far apart: an antivirus scan can hold a fresh file for a moment.
const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_millis(200);

fn rename(from: &Path, to: &Path) -> Result<(), String> {
    retry(|| fs::rename(from, to)).map_err(|e| format!("can't move {} to {}: {e}", name(from), name(to)))
}

/// Gone already is fine.
fn remove(path: &Path) -> Result<(), String> {
    retry(|| match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    })
    .map_err(|e| format!("can't remove {}: {e}", name(path)))
}

fn retry(mut step: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut tries = 1;
    loop {
        match step() {
            Err(_) if tries < TRIES => {
                tries += 1;
                std::thread::sleep(PAUSE);
            }
            other => return other,
        }
    }
}

fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| "?".into(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::STOPPED;
    use crate::testkit::{FakeNet, TempDir, now_secs, signed, temp_dir, v, written_at};
    use augur_sign::key::generate;

    /// A test's layout in a folder of its own, which goes when this drops.
    struct Laid {
        layout: Layout,
        _dir: TempDir,
    }

    impl std::ops::Deref for Laid {
        type Target = Layout;
        fn deref(&self) -> &Layout {
            &self.layout
        }
    }

    fn layout(name: &str) -> Laid {
        let dir = temp_dir(name);
        let layout = Layout::new(dir.to_path_buf());
        fs::create_dir_all(layout.app_dir()).unwrap();
        Laid { layout, _dir: dir }
    }

    /// The app as installed by `version`'s release.
    fn put(layout: &Layout, version: &str, app: &[u8]) {
        fs::write(layout.app(), app).unwrap();
        fs::write(layout.manifest(), Manifest::for_app(app, v(version)).to_json()).unwrap();
    }

    fn read(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap()
    }

    #[test]
    fn the_installed_version_comes_from_the_manifest() {
        let l = layout("installed");
        assert_eq!(installed(&l), None);
        fs::write(l.app(), b"MZ app").unwrap();
        assert_eq!(installed(&l), Some(Version::ZERO), "an app without its manifest");
        fs::write(l.manifest(), "garbage").unwrap();
        assert_eq!(installed(&l), Some(Version::ZERO));
        put(&l, "0.4.1", b"MZ app");
        assert_eq!(installed(&l), Some(v("0.4.1")));
    }

    #[test]
    fn an_app_whose_size_isnt_its_manifest_s_counts_as_unknown() {
        let l = layout("install-cut-short");
        put(&l, "0.4.1", b"MZ app 0.4.1");
        assert_eq!(installed_noted(&l), (Some(v("0.4.1")), None));
        fs::write(l.app(), b"MZ app").unwrap();
        let (version, note) = installed_noted(&l);
        assert_eq!(version, Some(Version::ZERO));
        let said = "the installed app is 6 bytes, not the 12 its manifest says, so it's installed again";
        assert_eq!(note.as_deref(), Some(said));
        fs::write(l.app(), b"MZ app 0.4.1 and more").unwrap();
        assert_eq!(installed_noted(&l).0, Some(Version::ZERO), "a grown file too");
        assert_eq!(installed(&l), Some(Version::ZERO));
    }

    #[test]
    fn a_skip_holds_for_a_day_from_when_its_file_was_written() {
        let l = layout("skip");
        let t = 1_000_000;
        assert_eq!(skipped(&l, t), None);
        fs::write(l.skip(), "0.5.0\n").unwrap();
        written_at(&l.skip(), t);
        assert_eq!(skipped(&l, t), Some(Skipped::Holds(v("0.5.0"))));
        assert_eq!(skipped(&l, t + SKIP_FOR - 1), Some(Skipped::Holds(v("0.5.0"))));
        assert_eq!(skipped(&l, t + SKIP_FOR), Some(Skipped::Over(v("0.5.0"))));
        // The clock was set back: it holds until the two are a day apart.
        assert_eq!(skipped(&l, t - SKIP_FOR + 1), Some(Skipped::Holds(v("0.5.0"))));
        assert_eq!(skipped(&l, t - SKIP_FOR), Some(Skipped::Over(v("0.5.0"))));
        fs::write(l.skip(), "nonsense").unwrap();
        assert_eq!(skipped(&l, t), None);
    }

    #[test]
    fn tidy_removes_a_leftover_download_and_puts_a_moved_app_back() {
        let l = layout("tidy");
        assert!(tidy(&l).is_empty(), "nothing to do");
        fs::write(l.download(), b"half").unwrap();
        fs::write(l.old_app(), b"MZ old").unwrap();
        fs::write(l.old_manifest(), Manifest::for_app(b"MZ old", v("0.4.1")).to_json()).unwrap();
        let said = tidy(&l);
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(!l.download().exists());
        assert_eq!(read(&l.app()), b"MZ old");
        assert_eq!(installed(&l), Some(v("0.4.1")));
        assert!(!l.old_app().exists());
    }

    #[test]
    fn tidy_removes_a_half_written_manifest_and_keeps_the_real_one() {
        let l = layout("tidy-new-manifest");
        put(&l, "0.4.1", b"MZ app");
        // A manifest write cut off before its rename leaves the temporary file.
        fs::write(l.new_manifest(), b"{\"format\":1,").unwrap();
        assert_eq!(tidy(&l), ["removed a half-written manifest"]);
        assert!(!l.new_manifest().exists());
        assert_eq!(installed(&l), Some(v("0.4.1")));
        assert!(tidy(&l).is_empty(), "nothing left to do");
    }

    #[test]
    fn tidy_leaves_an_unconfirmed_update_alone() {
        let l = layout("tidy-unconfirmed");
        put(&l, "0.5.0", b"MZ new");
        fs::write(l.old_app(), b"MZ old").unwrap();
        assert!(tidy(&l).is_empty());
        assert_eq!(read(&l.app()), b"MZ new");
        assert!(l.old_app().exists());
    }

    #[test]
    fn tidy_leaves_the_options_file_alone() {
        // The app's options sit in Augur's folder, beside `app`.
        let root = temp_dir("tidy-settings");
        let l = Layout::new(root.clone());
        fs::create_dir_all(l.app_dir()).unwrap();
        let options = ["settings.json", "settings.bad.json", "settings.json.tmp"];
        for name in options {
            fs::write(root.join(name), name).unwrap();
        }
        // Everything tidy does, at once.
        fs::write(l.download(), b"half").unwrap();
        fs::write(l.new_manifest(), b"{\"format\":1,").unwrap();
        fs::write(l.old_app(), b"MZ old").unwrap();
        let said = tidy(&l);
        assert_eq!(said.len(), 3, "{said:?}");
        for name in options {
            assert_eq!(read(&root.join(name)), name.as_bytes(), "{name}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_download_that_matches_its_manifest_is_kept() {
        let l = layout("download");
        let pair = generate().unwrap();
        let net = FakeNet::release(&pair, "0.5.0", b"MZ new app");
        let manifest = Manifest::for_app(b"MZ new app", v("0.5.0"));
        let mut seen = Vec::new();
        download(&net, &l, &manifest, &mut |done| {
            seen.push(done);
            true
        })
        .unwrap();
        assert_eq!(read(&l.download()), b"MZ new app");
        assert_eq!(seen, [4, 8, 10], "progress after each piece");
        assert_eq!(net.asked(), [app_url(v("0.5.0"))]);
    }

    #[test]
    fn a_wrong_size_a_wrong_hash_a_stop_or_a_404_leaves_nothing() {
        let l = layout("download-bad");
        let pair = generate().unwrap();
        let tampered = FakeNet::release(&pair, "0.5.0", b"MZ other!!");
        let manifest = Manifest::for_app(b"MZ new app", v("0.5.0"));
        let err = download(&tampered, &l, &manifest, &mut |_| true).unwrap_err();
        assert!(err.contains("doesn't match"), "{err}");
        assert!(!l.download().exists());

        let bigger = FakeNet::release(&pair, "0.5.0", b"MZ new app and more");
        assert!(download(&bigger, &l, &manifest, &mut |_| true).unwrap_err().contains("over"));
        assert!(!l.download().exists());

        let good = FakeNet::release(&pair, "0.5.0", b"MZ new app");
        assert_eq!(download(&good, &l, &manifest, &mut |done| done < 8), Err(STOPPED.into()));
        assert!(!l.download().exists());

        assert!(download(&FakeNet::new(), &l, &manifest, &mut |_| true).unwrap_err().contains("404"));
        assert!(!l.download().exists());
    }

    #[test]
    fn a_first_install_puts_the_app_and_its_manifest_in_place() {
        let l = layout("swap-first");
        let pair = generate().unwrap();
        let (manifest, _) = signed(&pair, "0.5.0", b"MZ new");
        fs::write(l.download(), b"MZ new").unwrap();
        swap(&l, &manifest).unwrap();
        assert_eq!(read(&l.app()), b"MZ new");
        assert_eq!(read(&l.manifest()), manifest);
        assert!(!l.old_app().exists() && !l.download().exists());
        assert_eq!(installed(&l), Some(v("0.5.0")));
    }

    #[test]
    fn an_update_keeps_the_app_it_replaces_as_the_old_one() {
        let l = layout("swap-update");
        let pair = generate().unwrap();
        put(&l, "0.4.1", b"MZ old");
        let (manifest, _) = signed(&pair, "0.5.0", b"MZ new");
        fs::write(l.download(), b"MZ new").unwrap();
        swap(&l, &manifest).unwrap();
        assert_eq!(read(&l.app()), b"MZ new");
        assert_eq!(read(&l.old_app()), b"MZ old");
        assert_eq!(Manifest::parse(&read(&l.old_manifest())).unwrap().version, v("0.4.1"));
        assert_eq!(installed(&l), Some(v("0.5.0")));
    }

    #[test]
    fn an_update_over_an_unconfirmed_one_keeps_the_old_app_that_last_started() {
        let l = layout("swap-unconfirmed");
        let pair = generate().unwrap();
        put(&l, "0.5.0", b"MZ never started");
        fs::write(l.old_app(), b"MZ old").unwrap();
        fs::write(l.old_manifest(), Manifest::for_app(b"MZ old", v("0.4.1")).to_json()).unwrap();
        let (manifest, _) = signed(&pair, "0.5.1", b"MZ newer");
        fs::write(l.download(), b"MZ newer").unwrap();
        swap(&l, &manifest).unwrap();
        assert_eq!(read(&l.app()), b"MZ newer");
        assert_eq!(read(&l.old_app()), b"MZ old");
        assert_eq!(Manifest::parse(&read(&l.old_manifest())).unwrap().version, v("0.4.1"));
    }

    #[test]
    fn a_swap_that_can_t_clear_the_old_manifest_s_place_leaves_the_app_as_it_was() {
        let l = layout("swap-manifest-move");
        let pair = generate().unwrap();
        put(&l, "0.4.1", b"MZ old");
        // The old manifest's path is taken by a folder, which can't be removed as a leftover.
        fs::create_dir_all(l.old_manifest().join("taken")).unwrap();
        fs::write(l.download(), b"MZ new").unwrap();
        let (manifest, _) = signed(&pair, "0.5.0", b"MZ new");
        assert!(swap(&l, &manifest).unwrap_err().starts_with("can't remove augur-app.old.json"));
        assert_eq!(read(&l.app()), b"MZ old");
        assert_eq!(installed(&l), Some(v("0.4.1")));
        assert!(!l.old_app().exists(), "nothing moved");
    }

    #[test]
    fn a_leftover_old_manifest_is_never_put_back_with_the_app() {
        let l = layout("swap-leftover-old-manifest");
        let pair = generate().unwrap();
        // An app with no manifest of its own, and an old manifest left from an earlier update.
        fs::write(l.app(), b"MZ old").unwrap();
        fs::write(l.old_manifest(), Manifest::for_app(b"MZ older", v("0.3.0")).to_json()).unwrap();
        // No download in place, so the swap fails after the app has moved aside.
        let (manifest, _) = signed(&pair, "0.5.0", b"MZ new");
        assert!(swap(&l, &manifest).is_err());
        assert_eq!(read(&l.app()), b"MZ old");
        assert_eq!(installed(&l), Some(Version::ZERO), "the leftover isn't this app's manifest");
        assert!(!l.old_manifest().exists());
    }

    #[test]
    fn a_first_install_doesn_t_mind_a_leftover_old_manifest() {
        let l = layout("first-install-leftover");
        // Left from an earlier install whose app has since gone, and not removable: a folder.
        fs::create_dir_all(l.old_manifest().join("taken")).unwrap();
        fs::write(l.download(), b"MZ new").unwrap();
        let (manifest, _) = signed(&generate().unwrap(), "0.5.0", b"MZ new");
        swap(&l, &manifest).unwrap();
        assert_eq!(read(&l.app()), b"MZ new");
        assert_eq!(installed(&l), Some(v("0.5.0")));
    }

    #[test]
    fn a_swap_that_can_t_put_the_old_app_back_says_so_too() {
        let l = layout("swap-no-way-back");
        // The app's and the old app's places are both taken by folders: nothing can move.
        fs::create_dir_all(l.app().join("taken")).unwrap();
        fs::create_dir_all(l.old_app().join("taken")).unwrap();
        fs::write(l.download(), b"MZ new").unwrap();
        let (manifest, _) = signed(&generate().unwrap(), "0.5.0", b"MZ new");
        let e = swap(&l, &manifest).unwrap_err();
        assert!(e.starts_with("can't remove augur-app.exe"), "{e}");
        assert!(e.contains("; putting the old app back failed too: can't move augur-app.old.exe"), "{e}");
    }

    #[test]
    fn a_swap_whose_manifest_write_fails_puts_the_old_app_back() {
        let l = layout("swap-manifest-write");
        let pair = generate().unwrap();
        put(&l, "0.4.1", b"MZ old");
        // The temporary manifest's path is taken by a folder, so writing it fails.
        fs::create_dir_all(l.new_manifest().join("taken")).unwrap();
        fs::write(l.download(), b"MZ new").unwrap();
        let (manifest, _) = signed(&pair, "0.5.0", b"MZ new");
        assert!(swap(&l, &manifest).is_err());
        assert_eq!(read(&l.app()), b"MZ old");
        assert_eq!(installed(&l), Some(v("0.4.1")));
        assert!(!l.old_app().exists());
    }

    #[test]
    fn a_swap_without_a_download_puts_everything_back() {
        let l = layout("swap-fail");
        put(&l, "0.4.1", b"MZ old");
        let err = swap(&l, b"{}").unwrap_err();
        assert!(err.contains("augur-app.download"), "{err}");
        assert!(!err.contains(&l.app_dir().display().to_string()), "file names only: {err}");
        assert_eq!(read(&l.app()), b"MZ old");
        assert_eq!(installed(&l), Some(v("0.4.1")));
        assert!(!l.old_app().exists());
    }

    #[test]
    fn confirming_removes_the_old_app_and_the_skip() {
        let l = layout("confirm");
        put(&l, "0.5.1", b"MZ new");
        fs::write(l.old_app(), b"MZ old").unwrap();
        fs::write(l.old_manifest(), "{}").unwrap();
        fs::write(l.skip(), "0.5.0").unwrap();
        confirm(&l).unwrap();
        assert!(!l.old_app().exists() && !l.old_manifest().exists() && !l.skip().exists());
        assert_eq!(read(&l.app()), b"MZ new");
        confirm(&l).unwrap();
    }

    #[test]
    fn rolling_back_restores_the_old_app_and_skips_the_new_version() {
        let l = layout("rollback");
        put(&l, "0.5.0", b"MZ broken");
        fs::write(l.old_app(), b"MZ old").unwrap();
        fs::write(l.old_manifest(), Manifest::for_app(b"MZ old", v("0.4.1")).to_json()).unwrap();
        roll_back(&l, v("0.5.0")).unwrap();
        assert_eq!(read(&l.app()), b"MZ old");
        assert_eq!(installed(&l), Some(v("0.4.1")));
        assert_eq!(skipped(&l, now_secs()), Some(Skipped::Holds(v("0.5.0"))));
        assert!(!l.old_app().exists() && !l.old_manifest().exists());
        assert!(roll_back(&l, v("0.4.1")).unwrap_err().contains("no old app"));
    }

    #[test]
    fn a_failed_rollback_still_records_the_skip() {
        let l = layout("rollback-blocked");
        put(&l, "0.5.0", b"MZ broken");
        fs::write(l.old_app(), b"MZ old").unwrap();
        // The manifest's path is taken by a folder, so it can't be replaced.
        fs::remove_file(l.manifest()).unwrap();
        fs::create_dir_all(l.manifest().join("taken")).unwrap();
        assert!(roll_back(&l, v("0.5.0")).is_err());
        assert_eq!(skipped(&l, now_secs()), Some(Skipped::Holds(v("0.5.0"))));
    }
}
