//! `augur --check [folder]`: is Windows OCR ready, is a League game open, and does Augur read the
//! screenshots in a folder? `capture_from_image` is Hexsight's `shot_from_image`. Adapted from
//! Hexsight (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use crate::report::describe;
use augur_core::geometry::{Rect, capture_rect};
use augur_core::localapi::Response;
use augur_core::matcher::Matcher;
use augur_core::pack::DataPack;
use augur_core::presence::cards_visible;
use augur_core::reader::{Ocr, read_cards};
use augur_core::riot::parse_session;
use std::path::Path;

#[cfg_attr(not(windows), allow(dead_code))]
pub const NO_ENGLISH_OCR: &str = "English OCR is not installed. Add English (United States) in Windows Settings \
     > Time & language > Language & region, then run augur.exe --check again.";

/// Open a screenshot file (PNG or JPEG) as RGBA.
pub fn load_screenshot(path: &Path) -> Result<image::RgbaImage, String> {
    image::open(path).map(|i| i.to_rgba8()).map_err(|e| format!("can't open: {e}"))
}

/// The capture rect of a full-screen screenshot, as BGRA.
pub fn capture_from_image(img: &image::RgbaImage) -> (Vec<u8>, u32, u32) {
    let (iw, ih) = img.dimensions();
    let c = capture_rect(Rect { x: 0, y: 0, w: iw as i32, h: ih as i32 });
    let mut bgra = Vec::with_capacity((c.w * c.h * 4) as usize);
    for y in c.y..c.y + c.h {
        for x in c.x..c.x + c.w {
            let p = img.get_pixel(x as u32, y as u32).0;
            bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    (bgra, c.w as u32, c.h as u32)
}

/// What one screenshot came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Two or more cards read.
    Pass,
    /// Read, but no two cards, or the OCR engine failed.
    Fail,
    /// Not a usable screenshot: it didn't open, or it's too small.
    Unreadable,
    /// No OCR on this computer: only the pixel check ran.
    NotRead,
}

/// Screenshots by verdict, for the last line of `--check`.
#[derive(Debug, Default, PartialEq)]
pub struct Tally {
    pub pass: usize,
    pub fail: usize,
    pub unreadable: usize,
    pub not_read: usize,
}

impl Tally {
    pub fn add(&mut self, v: Verdict) {
        match v {
            Verdict::Pass => self.pass += 1,
            Verdict::Fail => self.fail += 1,
            Verdict::Unreadable => self.unreadable += 1,
            Verdict::NotRead => self.not_read += 1,
        }
    }

    pub fn line(&self) -> String {
        let total = self.pass + self.fail + self.unreadable + self.not_read;
        let mut parts = vec![format!("{} passed", self.pass), format!("{} failed", self.fail)];
        if self.unreadable > 0 {
            parts.push(format!("{} unreadable", self.unreadable));
        }
        if self.not_read > 0 {
            parts.push(format!("{} not read (no OCR)", self.not_read));
        }
        format!("{total} screenshot(s): {}", parts.join(", "))
    }

    /// `Err` (so the exit code is 1) when a screenshot failed or couldn't be used, and when none
    /// was read at all (an empty folder, or no OCR), so a script never takes that for a pass.
    pub fn result(&self) -> Result<(), String> {
        let bad = self.fail + self.unreadable;
        if bad > 0 {
            Err(format!("{bad} screenshot(s) didn't pass"))
        } else if self.pass == 0 {
            Err("no screenshot was read".into())
        } else {
            Ok(())
        }
    }
}

/// One line about one screenshot: what OCR read, and what the pixel check said. With OCR the
/// screenshot is always read, so a pixel check that is wrong shows up here.
pub fn check_image(
    img: &image::RgbaImage,
    ocr: Option<&dyn Ocr>,
    m: &Matcher,
    pack: &DataPack,
) -> (Verdict, String) {
    if img.width() < 640 || img.height() < 360 {
        return (
            Verdict::Unreadable,
            format!("too small for a game screenshot ({}x{})", img.width(), img.height()),
        );
    }
    let (bgra, w, h) = capture_from_image(img);
    let pixels = if cards_visible(&bgra, w, h) { "yes" } else { "no" };
    let Some(ocr) = ocr else {
        return (Verdict::NotRead, format!("pixel check: {pixels} (no OCR on this computer)"));
    };
    let t = std::time::Instant::now();
    let r = read_cards(ocr, m, &bgra, w, h);
    let ms = t.elapsed().as_millis();
    if r.cards_up() {
        (Verdict::Pass, format!("PASS {} in {ms} ms (pixel check: {pixels})", describe(&r, pack)))
    } else if r.engine_failed {
        (Verdict::Fail, format!("FAIL the OCR engine failed in {ms} ms (pixel check: {pixels})"))
    } else {
        let texts: Vec<&str> = r.lines.iter().map(|l| l.text.as_str()).take(6).collect();
        (
            Verdict::Fail,
            format!("FAIL no two names read; OCR saw {texts:?} in {ms} ms (pixel check: {pixels})"),
        )
    }
}

/// What the client's gameflow session answered: "answers: phase InGame, queue 2400", or the error.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn session_line(answer: Result<Response, String>) -> String {
    match answer {
        Ok(r) if r.status == 404 => "answers: no lobby or game".into(),
        Ok(r) if r.status == 200 => match parse_session(&r.text()) {
            Some(s) => {
                let queue = s.queue.map(|q| format!(", queue {q}")).unwrap_or_default();
                format!("answers: phase {:?}{queue}", s.phase)
            }
            None => "answers, but not with a gameflow session".into(),
        },
        Ok(r) => format!("answers HTTP {}", r.status),
        Err(e) => e,
    }
}

/// The League client and game, as the game watcher sees them.
#[cfg(windows)]
fn report_league() {
    use augur_core::localapi::{LIVE_PORT, LocalApi, SLOW};
    use augur_core::riot::parse_window_mode;
    let api = LocalApi::new();
    match crate::win::client::league_dir() {
        None => println!("League client: not running"),
        Some(dir) => {
            println!("League client: running from {}", dir.display());
            match crate::win::client::lockfile() {
                None => println!("League Client API: no lockfile in that folder"),
                Some(lock) => {
                    let session = api.get(lock.port, "/lol-gameflow/v1/session", Some(&lock.password), SLOW);
                    println!("League Client API: {}", session_line(session));
                    let mode = api
                        .get(lock.port, "/lol-game-settings/v1/game-settings", Some(&lock.password), SLOW)
                        .ok()
                        .filter(|r| r.status == 200)
                        .and_then(|r| parse_window_mode(&r.text()));
                    println!(
                        "Window mode: {}",
                        mode.map_or_else(|| "unknown".to_string(), |m| format!("{m:?}"))
                    );
                }
            }
        }
    }
    match api.get(LIVE_PORT, "/liveclientdata/gamestats", None, SLOW) {
        Ok(r) => println!("Live Client API: answers (HTTP {})", r.status),
        Err(e) => println!("Live Client API: no answer, normal outside a game ({e})"),
    }
}

pub fn run(folder: Option<&Path>, pack: &DataPack) -> Result<(), String> {
    // The engine's own lines (stuck, answering again) go nowhere: each screenshot's line says
    // what it gave.
    #[cfg(windows)]
    let engine = crate::win::ocr::WinOcr::english(std::sync::mpsc::channel().0);
    #[cfg(windows)]
    {
        match &engine {
            Some(e) => println!("OCR: ready ({})", e.language()),
            None => println!("OCR: {NO_ENGLISH_OCR}"),
        }
        match crate::win::capture::game_window() {
            Some(g) => println!(
                "League game window: {}x{} at {},{} ({})",
                g.rect.w,
                g.rect.h,
                g.rect.x,
                g.rect.y,
                if g.foreground { "in front" } else { "in the background" }
            ),
            None => println!("League game window: not open"),
        }
        report_league();
    }
    #[cfg(windows)]
    let ocr: Option<&dyn Ocr> = engine.as_ref().map(|e| e as &dyn Ocr);
    #[cfg(not(windows))]
    let ocr: Option<&dyn Ocr> = {
        println!("OCR: not available on this OS (Windows only)");
        None
    };
    let Some(folder) = folder else { return Ok(()) };
    check_folder(folder, ocr, pack)
}

/// Every screenshot in `folder`, one line each, then the tally. `Err` when any didn't pass.
fn check_folder(folder: &Path, ocr: Option<&dyn Ocr>, pack: &DataPack) -> Result<(), String> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
        })
        .collect();
    files.sort();
    let m = Matcher::from_pack(pack);
    let mut tally = Tally::default();
    for f in files {
        let (verdict, line) = match load_screenshot(&f) {
            Ok(img) => check_image(&img, ocr, &m, pack),
            Err(e) => (Verdict::Unreadable, e),
        };
        tally.add(verdict);
        println!(
            "{}: {line}",
            f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into_owned())
        );
    }
    println!("{}", tally.line());
    tally.result()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::tests::{FakeOcr, line, screen_with_cards};
    use augur_core::pack::{Augment, Rarity};

    fn pack() -> DataPack {
        let aug = |id, name: &str| Augment { id, name: name.into(), rarity: Rarity::Gold, tags: vec![] };
        DataPack {
            patch: "16.22".into(),
            aramhex_seq: 18,
            augments: vec![aug(1, "Mystic Punch"), aug(2, "Sneakerhead"), aug(3, "Symphony of War")],
            champions: vec![],
            tiers: Default::default(),
            rates: Default::default(),
            spells: Default::default(),
        }
    }

    #[test]
    fn reports_each_screenshot() {
        let p = pack();
        let m = Matcher::from_pack(&p);
        let ok = FakeOcr(Some(vec![
            line("Mystic Punch", 0.26),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.74),
        ]));
        let (v, up) = check_image(&screen_with_cards(true), Some(&ok), &m, &p);
        assert_eq!(v, Verdict::Pass);
        assert!(up.starts_with("PASS Mystic Punch · Sneakerhead · Symphony of War (title band) in "), "{up}");
        assert!(up.ends_with(" ms (pixel check: yes)"), "{up}");
        // The pixel check says no, but OCR is available, so the screenshot is read anyway.
        let (_, down) = check_image(&screen_with_cards(false), Some(&ok), &m, &p);
        assert!(down.starts_with("PASS Mystic Punch"), "{down}");
        assert!(down.ends_with(" ms (pixel check: no)"), "{down}");
        assert_eq!(
            check_image(&screen_with_cards(true), None, &m, &p),
            (Verdict::NotRead, "pixel check: yes (no OCR on this computer)".to_string())
        );
        assert_eq!(
            check_image(&screen_with_cards(false), None, &m, &p).1,
            "pixel check: no (no OCR on this computer)"
        );
        let blank = FakeOcr(Some(vec![line("Shop", 0.5)]));
        let (v, fail) = check_image(&screen_with_cards(true), Some(&blank), &m, &p);
        assert_eq!(v, Verdict::Fail);
        assert!(fail.starts_with("FAIL no two names read; OCR saw [\"Shop\"] in "), "{fail}");
        assert!(fail.ends_with(" ms (pixel check: yes)"), "{fail}");
        let (v, broken) = check_image(&screen_with_cards(false), Some(&FakeOcr(None)), &m, &p);
        assert_eq!(v, Verdict::Fail);
        assert!(broken.starts_with("FAIL the OCR engine failed in "), "{broken}");
        assert!(broken.ends_with(" ms (pixel check: no)"), "{broken}");
        let tiny = image::RgbaImage::new(272, 90);
        assert_eq!(
            check_image(&tiny, Some(&ok), &m, &p),
            (Verdict::Unreadable, "too small for a game screenshot (272x90)".to_string())
        );
    }

    #[test]
    fn opens_png_and_jpeg_screenshots() {
        let dir = std::env::temp_dir().join(format!("augur-test-shots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = screen_with_cards(true);
        img.save(dir.join("shot.png")).unwrap();
        image::DynamicImage::ImageRgba8(img).to_rgb8().save(dir.join("shot.jpg")).unwrap();
        std::fs::write(dir.join("bad.png"), b"not an image").unwrap();
        for name in ["shot.png", "shot.jpg"] {
            let shot = load_screenshot(&dir.join(name)).unwrap();
            assert_eq!((shot.width(), shot.height()), (1920, 1080), "{name}");
        }
        let err = load_screenshot(&dir.join("bad.png")).unwrap_err();
        assert!(err.starts_with("can't open"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tally_counts_each_verdict_and_fails_on_a_failed_or_unusable_shot() {
        let mut t = Tally::default();
        for v in [Verdict::Pass, Verdict::Pass, Verdict::NotRead] {
            t.add(v);
        }
        assert_eq!(t.line(), "3 screenshot(s): 2 passed, 0 failed, 1 not read (no OCR)");
        assert_eq!(t.result(), Ok(()));
        assert_eq!(Tally::default().result(), Err("no screenshot was read".to_string()), "an empty folder");
        let only_pixels = Tally { not_read: 2, ..Tally::default() };
        assert_eq!(only_pixels.result(), Err("no screenshot was read".to_string()), "no OCR");
        t.add(Verdict::Fail);
        t.add(Verdict::Unreadable);
        assert_eq!(t.line(), "5 screenshot(s): 2 passed, 1 failed, 1 unreadable, 1 not read (no OCR)");
        assert_eq!(t.result(), Err("2 screenshot(s) didn't pass".to_string()));
    }

    #[test]
    fn a_folder_with_a_broken_file_gives_an_error_for_the_exit_code() {
        let dir = std::env::temp_dir().join(format!("augur-test-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        screen_with_cards(true).save(dir.join("a.png")).unwrap();
        assert_eq!(check_folder(&dir, None, &pack()), Err("no screenshot was read".to_string()), "no OCR");
        std::fs::write(dir.join("b.png"), b"not an image").unwrap();
        assert_eq!(check_folder(&dir, None, &pack()), Err("1 screenshot(s) didn't pass".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_capture_of_a_screenshot_is_its_middle() {
        let (bgra, w, h) = capture_from_image(&screen_with_cards(false));
        assert_eq!((w, h), (1536, 712));
        assert_eq!(bgra.len(), 1536 * 712 * 4);
    }

    #[test]
    fn says_what_the_client_answered() {
        let answer = |status: u16, body: &str| Ok(Response { status, body: body.as_bytes().to_vec() });
        assert_eq!(
            session_line(answer(
                200,
                r#"{"phase":"InProgress","gameData":{"gameId":7,"queue":{"id":2400}}}"#
            )),
            "answers: phase InGame, queue 2400"
        );
        assert_eq!(session_line(answer(200, r#"{"phase":"Lobby"}"#)), "answers: phase Lobby");
        assert_eq!(session_line(answer(404, "{}")), "answers: no lobby or game");
        assert_eq!(session_line(answer(401, "")), "answers HTTP 401");
        assert_eq!(session_line(answer(200, "<html>")), "answers, but not with a gameflow session");
        assert_eq!(session_line(Err("127.0.0.1:5/x: refused".into())), "127.0.0.1:5/x: refused");
    }
}
