//! `augur --check [folder]`: is Windows OCR ready, is a League game open, and does Augur read the
//! screenshots in a folder?

use crate::report::describe;
use augur_core::geometry::{Rect, capture_rect};
use augur_core::matcher::Matcher;
use augur_core::pack::DataPack;
use augur_core::presence::cards_visible;
use augur_core::reader::{Ocr, read_cards};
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

/// One line about one screenshot: whether the cards are up, and what OCR read.
pub fn check_image(img: &image::RgbaImage, ocr: Option<&dyn Ocr>, m: &Matcher, pack: &DataPack) -> String {
    if img.width() < 640 || img.height() < 360 {
        return format!("too small for a game screenshot ({}x{})", img.width(), img.height());
    }
    let (bgra, w, h) = capture_from_image(img);
    if !cards_visible(&bgra, w, h) {
        return "no augment cards on screen".into();
    }
    let Some(ocr) = ocr else {
        return "cards on screen (no OCR on this computer)".into();
    };
    let t = std::time::Instant::now();
    let r = read_cards(ocr, m, &bgra, w, h);
    let ms = t.elapsed().as_millis();
    if r.cards_up() {
        format!("PASS {} in {ms} ms", describe(&r, pack))
    } else if r.engine_failed {
        "FAIL the OCR engine failed".into()
    } else {
        let texts: Vec<&str> = r.lines.iter().map(|l| l.text.as_str()).take(6).collect();
        format!("FAIL cards on screen, but no two names read; OCR saw {texts:?}")
    }
}

pub fn run(folder: Option<&Path>, pack: &DataPack) -> Result<(), String> {
    #[cfg(windows)]
    let engine = crate::win::ocr::WinOcr::english();
    #[cfg(windows)]
    {
        match &engine {
            Some(e) => println!("OCR: ready ({})", e.language()),
            None => println!("OCR: {NO_ENGLISH_OCR}"),
        }
        match crate::win::capture::game_window() {
            Some(r) => println!("League game window: {}x{} at {},{}", r.w, r.h, r.x, r.y),
            None => println!("League game window: not open"),
        }
    }
    #[cfg(windows)]
    let ocr: Option<&dyn Ocr> = engine.as_ref().map(|e| e as &dyn Ocr);
    #[cfg(not(windows))]
    let ocr: Option<&dyn Ocr> = {
        println!("OCR: not available on this OS (Windows only)");
        None
    };
    let Some(folder) = folder else { return Ok(()) };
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
    for f in files {
        let line = match load_screenshot(&f) {
            Ok(img) => check_image(&img, ocr, &m, pack),
            Err(e) => e,
        };
        println!(
            "{}: {line}",
            f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into_owned())
        );
    }
    Ok(())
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
        }
    }

    #[test]
    fn reports_each_screenshot() {
        let p = pack();
        let m = Matcher::from_pack(&p);
        let ok = FakeOcr(Some(vec![
            line("Mystic Punch", 0.2),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.8),
        ]));
        assert!(
            check_image(&screen_with_cards(true), Some(&ok), &m, &p)
                .starts_with("PASS Mystic Punch · Sneakerhead · Symphony of War")
        );
        assert_eq!(check_image(&screen_with_cards(false), Some(&ok), &m, &p), "no augment cards on screen");
        assert_eq!(
            check_image(&screen_with_cards(true), None, &m, &p),
            "cards on screen (no OCR on this computer)"
        );
        let blank = FakeOcr(Some(vec![line("Shop", 0.5)]));
        assert!(
            check_image(&screen_with_cards(true), Some(&blank), &m, &p).starts_with("FAIL cards on screen")
        );
        assert_eq!(
            check_image(&screen_with_cards(true), Some(&FakeOcr(None)), &m, &p),
            "FAIL the OCR engine failed"
        );
        let tiny = image::RgbaImage::new(272, 90);
        assert_eq!(check_image(&tiny, Some(&ok), &m, &p), "too small for a game screenshot (272x90)");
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
    fn the_capture_of_a_screenshot_is_its_middle() {
        let (bgra, w, h) = capture_from_image(&screen_with_cards(false));
        assert_eq!((w, h), (1536, 712));
        assert_eq!(bgra.len(), 1536 * 712 * 4);
    }
}
