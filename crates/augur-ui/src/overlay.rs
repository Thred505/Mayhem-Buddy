//! The overlay, marked in ink, in one of three looks (`CardLook`). Red pen: on each card a scrim
//! rising from its bottom edge, a pen stroke, the brush grade at −3° with its win rate at its foot
//! and a margin note in the sans. Clean: the same scrim, an upright sans letter with its rate,
//! and the note. Minimal: the rate alone and a smaller note. Above the cards, two lines in Caveat on an
//! edgeless shade, or beside them, where it fits, the pick block (`combo::paint_pick`); without
//! cards, the combo tracker at the left edge (`combo`); in champion select,
//! a win rate in the sans under each bench portrait. Every effect is plain egui: meshes with vertex
//! colors, triangle strips and offset copies of the text, no blur. `paint` draws an `Overlay` on
//! the overlay window's painter.

use crate::combo::{StarOutline, star};
use crate::place::{
    self, GRADE_CELL, GRADE_TYPE, LINE_TYPE, NOTE_ROW, NOTE_TYPE, RATE_SIZE, RATE_TYPE, SANS_LINE, Scale,
};
use crate::theme::{FADED, FAR, INK, LOW_TIER, NEAR, OUTLINE, QUIET, REACHED, SCRIM, TEXT};
use crate::{brand, fonts};
use augur_core::bench::Label;
use augur_core::geometry;
use augur_core::icons::Icons;
use augur_core::notes;
use augur_core::overlay::{Card, Grade, Overlay};
use augur_core::pack::percent;
use augur_core::settings::CardLook;
use egui::epaint::{Mesh, RectShape, TextShape};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Color32, ColorImage, Context, FontFamily, FontId, Galley, Id, Painter, Pos2, Rect, Shape,
    TextureHandle, TextureId, TextureOptions, Vec2, pos2, vec2,
};
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

/// The grade's tilt, in degrees.
const TILT: f32 = -3.0;
/// The scrim's alpha down the strip: (fraction of its height, alpha), top to bottom.
const SCRIM_RAMP: [(f32, f32); 5] =
    [(0.0, 0.0), (12.8 / 107.0, 0.14), (26.8 / 107.0, 0.38), (48.2 / 107.0, 0.62), (1.0, 0.72)];
/// The edgeless shades' alpha in their middle.
const SHADE: f32 = 0.55;

/// A hard outline: a black drop copy `drop` below, then 8 dark copies `axial` and `diagonal` away.
#[derive(Clone, Copy)]
pub(crate) struct Outline {
    pub(crate) axial: f32,
    pub(crate) diagonal: f32,
    pub(crate) drop: f32,
    pub(crate) drop_alpha: u8,
}

/// Around a grade: 2 and 1.5 px, and a drop at 4 px, 55 %.
const GRADE_OUTLINE: Outline = Outline { axial: 2.0, diagonal: 1.5, drop: 4.0, drop_alpha: 140 };
/// Around every line of handwriting: 1.5 and 1 px, and a drop at 3 px, 50 %.
pub(crate) const HAND_OUTLINE: Outline = Outline { axial: 1.5, diagonal: 1.0, drop: 3.0, drop_alpha: 128 };
/// Around every line in the sans (the rate, the note, the tracker): 8 dark copies 1 px away and a
/// drop 2 px below, at 50 %.
pub(crate) const SANS_OUTLINE: Outline = Outline { axial: 1.0, diagonal: 1.0, drop: 2.0, drop_alpha: 128 };
/// The ✦ before a unique style's note: 12 px across at the note's 16 px type, its text 4 px after
/// it (so it takes the type's own width), centred on the line's middle and moved by
/// `NOTE_STAR_DY`; set off as the note's sans is (`SANS_OUTLINE`: its 1 px underlay and its 2 px
/// drop; `star` draws every drop at 50 %, as the sans's is).
const NOTE_STAR: f32 = 12.0;
const NOTE_STAR_GAP: f32 = 4.0;
const NOTE_STAR_DY: f32 = 0.0;
const NOTE_STAR_OUTLINE: StarOutline =
    StarOutline { grow: SANS_OUTLINE.axial, drop: SANS_OUTLINE.drop, drop_grow: 0.0 };

/// Clean's letter: the sans, upright, 48 px at 1080p, from the grade cell's left; its rate starts
/// `CLEAN_GAP` after the widest of `LETTERS`, so it sits at one place on every card.
const CLEAN_TYPE: f32 = 48.0;
const CLEAN_GAP: f32 = 8.0;
const LETTERS: [char; 6] = ['S', 'A', 'B', 'C', 'D', '?'];
/// Minimal's rate alone, as (type, row): 28 px on a 32 px row, from the grade cell's left. Its note
/// is smaller: 14 px on 19 px rows.
const MINIMAL_RATE: (f32, f32) = (28.0, 32.0);
const MINIMAL_NOTE: (f32, f32) = (14.0, 19.0);
/// Weapon of Destiny's candidates in its note's place, on one note row: each item's icon (the row
/// less 1 px, its top `DESTINY_ICON_DROP` down, `DESTINY_ICON_CORNER` corners), its win rate quiet
/// `DESTINY_RATE_GAP` after it, and the next item `DESTINY_NEXT_GAP` after that.
const DESTINY_ICON_DROP: f32 = 0.5;
const DESTINY_ICON_CORNER: f32 = 3.0;
const DESTINY_RATE_GAP: f32 = 4.0;
const DESTINY_NEXT_GAP: f32 = 16.0;

impl Outline {
    /// The 8 dark copies' offsets. Outlines keep their size whatever the part's (`Scale::fixed`).
    fn offsets(self, s: Scale) -> [Vec2; 8] {
        let (a, d) = (s.fixed(self.axial), s.fixed(self.diagonal));
        [
            vec2(a, 0.0),
            vec2(-a, 0.0),
            vec2(0.0, a),
            vec2(0.0, -a),
            vec2(d, d),
            vec2(-d, d),
            vec2(d, -d),
            vec2(-d, -d),
        ]
    }
}

/// An icon's largest side: anything bigger isn't one of ours, and isn't decoded.
const MAX_ICON_SIDE: u32 = 256;

/// The item and summoner-spell icons as textures, each decoded from its PNG the first time it
/// shows, then kept.
#[derive(Default)]
pub struct ItemIcons {
    png: BTreeMap<i64, Vec<u8>>,
    /// `None`: no icon, or one that doesn't decode. Either way the name shows alone.
    loaded: BTreeMap<i64, Option<TextureHandle>>,
}

impl ItemIcons {
    pub fn new(icons: Icons) -> ItemIcons {
        ItemIcons { png: icons.png, loaded: BTreeMap::new() }
    }

    /// Icon `id`'s texture on `ctx` (an item's, or a summoner spell's), decoded on first use.
    pub(crate) fn texture(&mut self, ctx: &Context, id: i64) -> Option<TextureId> {
        let png = &self.png;
        let handle = self.loaded.entry(id).or_insert_with(|| {
            let mut reader =
                image::ImageReader::with_format(std::io::Cursor::new(png.get(&id)?), image::ImageFormat::Png);
            let mut limits = image::Limits::default();
            (limits.max_image_width, limits.max_image_height) = (Some(MAX_ICON_SIDE), Some(MAX_ICON_SIDE));
            reader.limits(limits);
            let img = reader.decode().ok()?.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let image = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            Some(ctx.load_texture(format!("item-{id}"), image, TextureOptions::LINEAR))
        });
        handle.as_ref().map(TextureHandle::id)
    }
}

/// Paint `overlay` on `painter`, the overlay window's, which covers League's client area, at its
/// look (`Overlay::look`): the card notes in their look and size with the lines above them (or the
/// pick block beside them, `Overlay::pick`), the tracker at its size and spot. The cards win: with
/// card marks up, the tracker isn't drawn.
pub fn paint(painter: &Painter, overlay: &Overlay, icons: &mut ItemIcons) {
    paint_with(painter, overlay, icons, true);
}

/// `overlay` as `paint` draws it, but the lines above the cards without their shade: the Options
/// window's sample, on the window's plain ground, where the shade's soft edges would read as a box.
pub fn paint_sample(painter: &Painter, overlay: &Overlay, icons: &mut ItemIcons) {
    paint_with(painter, overlay, icons, false);
}

fn paint_with(painter: &Painter, overlay: &Overlay, icons: &mut ItemIcons, shaded: bool) {
    let base = Scale::new(overlay.client.h, painter.pixels_per_point());
    let look = overlay.look;
    let s = base.sized(look.cards);
    // In champion select the overlay holds the bench's win rates alone, at their own size.
    for label in &overlay.bench {
        paint_bench(painter, label, base);
    }
    for card in &overlay.cards {
        paint_card(painter, card, s, look.card_look, icons);
    }
    // Where the pick block fits beside the cards, it stands in for the lines above them.
    if let Some(block) = &overlay.pick {
        crate::combo::paint_pick(painter, block, base.sized(look.tracker), icons);
    } else if let Some(row) = overlay.row
        && !overlay.cards.is_empty()
        && !overlay.under.is_empty()
    {
        paint_lines(painter, row, &overlay.under, s, look.card_look, shaded);
    }
    if overlay.cards.is_empty()
        && let Some(combo) = &overlay.combo
    {
        crate::combo::paint_at(painter, combo, base.sized(look.tracker), look.tracker_at, icons);
    }
}

/// `galley` at `pos`, outlined: its drop copy, its 8 dark copies, then the ink. A nonzero `angle`
/// turns every copy about its own center.
fn outlined(
    painter: &Painter,
    galley: &Arc<Galley>,
    pos: Pos2,
    color: Color32,
    outline: Outline,
    angle: f32,
    s: Scale,
) {
    outlined_at(painter, galley, pos, Some(color), outline, (angle, Align2::CENTER_CENTER), s);
}

/// `galley` at `pos`, outlined: its drop copy, its 8 dark copies, then the ink, in `ink` or, with
/// `None`, in each section's own color. Every copy turns by `turn`'s angle about its anchor.
pub(crate) fn outlined_at(
    painter: &Painter,
    galley: &Arc<Galley>,
    pos: Pos2,
    ink: Option<Color32>,
    outline: Outline,
    turn: (f32, Align2),
    s: Scale,
) {
    let turned =
        |t: TextShape| Shape::Text(if turn.0 == 0.0 { t } else { t.with_angle_and_anchor(turn.0, turn.1) });
    let copy =
        |at: Pos2, c: Color32| turned(TextShape::new(at, galley.clone(), c).with_override_text_color(c));
    painter.add(copy(pos + vec2(0.0, s.fixed(outline.drop)), Color32::from_black_alpha(outline.drop_alpha)));
    for offset in outline.offsets(s) {
        painter.add(copy(pos + offset, OUTLINE));
    }
    painter.add(match ink {
        Some(c) => copy(pos, c),
        None => turned(TextShape::new(pos, galley.clone(), INK)),
    });
}

/// How wide a text is in `font`, for `cut` and `balance`.
pub(crate) fn measure<'a>(painter: &'a Painter, font: &'a FontId) -> impl Fn(&str) -> f32 + 'a {
    move |text| painter.layout_no_wrap(text.to_string(), font.clone(), INK).size().x
}

/// The sans a card's note is drawn in, at the card notes' size (never under `place::TYPE_FLOOR`):
/// the Red pen's, as the painter draws it.
pub(crate) fn note_font(s: Scale) -> FontId {
    note_type(CardLook::RedPen, s).0
}

/// A note without its ✦, and whether it had one. A unique style's note draws the ✦ at its first
/// line's start and lays the rest out after it.
fn split_star(note: &str) -> (&str, bool) {
    match note.strip_prefix(notes::STAR) {
        Some(rest) => (rest, true),
        None => (note, false),
    }
}

/// How far a note's text starts after its ✦; 0 without one.
fn star_indent(starred: bool, s: Scale) -> f32 {
    if starred { s.len(NOTE_STAR + NOTE_STAR_GAP) } else { 0.0 }
}

/// A card's note as it's drawn in a note box `width` wide: whether it has a ✦, and the
/// rest on one or two lines beside it (`balance`), with "…" only where no split fits. A note that
/// ends in a count keeps it whole: its name is cut at a word instead (`keep_count`).
pub(crate) fn lettered_note(
    note: &str,
    width: f32,
    s: Scale,
    measure: impl Fn(&str) -> f32,
) -> (bool, String) {
    let (text, starred) = split_star(note);
    (starred, keep_count(text, width - star_indent(starred, s), measure))
}

/// The sans a card's note is drawn in, and its rows, in `look`: Minimal's smaller.
pub(crate) fn note_type(look: CardLook, s: Scale) -> (FontId, f32) {
    let (size, row) = if look == CardLook::Minimal { MINIMAL_NOTE } else { (NOTE_TYPE, NOTE_ROW) };
    (fonts::strong(s.text(size)), s.row(row, size))
}

/// `text` on one line of `max`: whole if it fits, else cut after the last whole word that fits,
/// with "…" right after it. A first word too long for the line is cut inside.
pub(crate) fn cut(text: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let fits = |head: &str| width(&format!("{head}…")) <= max;
    let mut words = text.match_indices(' ').map(|(i, _)| text[..i].trim_end()).rev();
    let head = words.find(|h| !h.is_empty() && fits(h)).or_else(|| {
        // The longest start that fits, found by halving, then measured once more: halving takes a
        // longer start to be never narrower, true in practice, and the last check keeps the cut
        // inside `max` even where it isn't.
        let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let fitting = ends.partition_point(|i| fits(&text[..*i]));
        fitting.checked_sub(1).map(|k| &text[..ends[k]]).filter(|h| fits(h))
    });
    format!("{}…", head.unwrap_or(""))
}

/// `text` as a note shows it, in at most two lines of `max`: one line if it fits; else broken at
/// the space that makes its two lines the most even, when both then fit; else as many words as
/// fit on line 1, and the rest cut on line 2.
pub(crate) fn balance(text: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let splits = || text.match_indices(' ').map(|(i, _)| (text[..i].trim_end(), text[i + 1..].trim_start()));
    let even = splits()
        .map(|(a, b)| (width(a).max(width(b)), a, b))
        .filter(|(w, _, _)| *w <= max)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    if let Some((_, a, b)) = even {
        return format!("{a}\n{b}");
    }
    match splits().filter(|(a, _)| !a.is_empty() && width(a) <= max).last() {
        Some((a, b)) => format!("{a}\n{}", cut(b, max, &width)),
        None => cut(text, max, width),
    }
}

/// `text` as `balance` shows it, except that a count it ends in is never cut: when the whole
/// won't fit, its name is cut after the last whole word that leaves room for "…" and the count,
/// the count whole on the last row ("Courage of the / Colossus… (2 of 2)"), keeping two words at
/// least, the last with a letter or number in it. With no count, or no such cut, `balance`'s own.
pub(crate) fn keep_count(text: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    // Shown whole: every word there, whatever the spaces between them.
    let whole = |shown: &str, text: &str| shown.split_whitespace().eq(text.split_whitespace());
    let shown = balance(text, max, &width);
    let Some(name) = notes::without_count(text).filter(|_| !whole(&shown, text)) else {
        return shown;
    };
    let count = &text[name.len()..];
    name.match_indices(' ')
        .map(|(i, _)| name[..i].trim_end())
        .rev()
        // Two words at least, the last a word ("Mystic Punch +…" says nothing more than without it).
        .filter(|head| {
            head.contains(' ')
                && head.rsplit(' ').next().is_some_and(|w| w.chars().any(char::is_alphanumeric))
        })
        .map(|head| format!("{head}…{count}"))
        .find_map(|short| {
            let lines = balance(&short, max, &width);
            let count_whole = lines.lines().last().is_some_and(|row| row.ends_with(count.trim_start()));
            (whole(&lines, &short) && count_whole).then_some(lines)
        })
        .unwrap_or(shown)
}

/// The card notes laid out so far, kept in egui's memory: a note is measured once, not every pass
/// (a long one that's cut tries a cut a word at a time).
#[derive(Clone, Default)]
struct Notes(HashMap<NoteKey, String>);

/// A note's text (its ✦ taken off), its room, its type's size and face, and the window's scale.
type NoteKey = (String, u32, u32, FontFamily, u32);

/// The most notes kept; one more clears them all.
const NOTES: usize = 64;

/// Where `Notes` is kept.
fn notes_id() -> Id {
    Id::unique("augur-card-notes")
}

/// `lettered_note` as `paint_card` draws it in `font`: kept in egui's memory by the note, its room,
/// its type and the window's scale, cleared whole past `NOTES`.
fn card_note(painter: &Painter, note: &str, width: f32, s: Scale, font: &FontId) -> (bool, String) {
    let (text, starred) = split_star(note);
    let room = width - star_indent(starred, s);
    let key: NoteKey = (
        text.to_owned(),
        room.to_bits(),
        font.size.to_bits(),
        font.family.clone(),
        painter.pixels_per_point().to_bits(),
    );
    let ctx = painter.ctx();
    if let Some(kept) = ctx.data_mut(|d| d.get_temp_mut_or_default::<Notes>(notes_id()).0.get(&key).cloned())
    {
        return (starred, kept);
    }
    // Laid out outside the memory's lock: the fonts take the context's.
    let laid = lettered_note(note, width, s, measure(painter, font)).1;
    ctx.data_mut(|d| {
        let kept = &mut d.get_temp_mut_or_default::<Notes>(notes_id()).0;
        if kept.len() >= NOTES {
            kept.clear();
        }
        kept.insert(key, laid.clone());
    });
    (starred, laid)
}

/// One card's marks in `look`. Every look draws the same marks on every card, in the same places.
fn paint_card(painter: &Painter, card: &Card, s: Scale, look: CardLook, icons: &mut ItemIcons) {
    let m = place::card(card.frame, s);
    painter.add(Shape::mesh(scrim(m.scrim, m.corner)));
    // A lettered grade is underlined in its own color; the "?" gets no stroke.
    let (letter, color, stroke) = match card.grade {
        Grade::Letter(l) => (l, grade_color(l), true),
        Grade::FewGames => ('?', FADED, false),
    };
    // The grade cell's left, where Clean's letter and Minimal's rate start, and the rate's baseline,
    // which they sit on.
    let cell = m.grade.x - s.len(GRADE_CELL.x / 2.0);
    let base = || {
        m.rate.y + baseline(&painter.layout_job(LayoutJob::single_section("0".into(), rate_format(s, QUIET))))
    };
    // Minimal's mark in the rate's place: the rate, or "?" with few games. Where it ends.
    let minimal = |galley: Arc<Galley>| {
        let at = pos2(cell, base() - baseline(&galley));
        outlined_at(painter, &galley, at, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
        at.x + galley.size().x
    };
    let mut rate_at = m.rate;
    match look {
        CardLook::RedPen => {
            if stroke {
                brand::pen_stroke_in(painter, m.stroke, s.len(1.0), color);
            }
            let grade = painter.layout_no_wrap(letter.to_string(), fonts::brush(s.text(GRADE_TYPE)), color);
            let at = m.grade - grade.size() / 2.0;
            outlined(painter, &grade, at, color, GRADE_OUTLINE, TILT.to_radians(), s);
        }
        CardLook::Clean => {
            let font = fonts::strong(s.text(CLEAN_TYPE));
            let widest =
                LETTERS.iter().map(|c| painter.layout_no_wrap(c.to_string(), font.clone(), color).size().x);
            rate_at.x = cell + widest.fold(0.0, f32::max) + s.len(CLEAN_GAP);
            let grade = painter.layout_no_wrap(letter.to_string(), font, color);
            let at = pos2(cell, base() - baseline(&grade));
            outlined_at(painter, &grade, at, Some(color), GRADE_OUTLINE, (0.0, Align2::LEFT_TOP), s);
        }
        CardLook::Minimal => match (card.grade, card.win_rate) {
            (Grade::Letter(_), Some(_)) => {}
            // Few games: a faded "?" in the rate's place, "few games" after it. A letter with no
            // number (fewer games, or a pack before win rates): the letter there.
            _ => rate_at.x = minimal(mark_line(painter, &letter.to_string(), color, s)) + s.len(CLEAN_GAP),
        },
    }
    let (font, row) = note_type(look, s);
    let width = m.note.width();
    let measure = measure(painter, &font);
    let sans = |text: String, color: Color32| {
        let format =
            TextFormat { font_id: font.clone(), color, line_height: Some(row), ..Default::default() };
        painter.layout_job(LayoutJob::single_section(text, format))
    };
    let at = |pos: Pos2, galley: &Arc<Galley>, color: Color32| {
        outlined_at(painter, galley, pos, Some(color), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    };
    let mark = |top: f32| {
        let center = pos2(m.note.left() + s.len(NOTE_STAR / 2.0), top + row / 2.0 + s.len(NOTE_STAR_DY));
        star(painter, center, NOTE_STAR, QUIET, NOTE_STAR_OUTLINE, s);
    };
    // Weapon of Destiny's candidates stand in for its note once every icon is there.
    let textures: Option<Vec<TextureId>> =
        card.destiny.iter().map(|c| icons.texture(painter.ctx(), c.item.id)).collect();
    let destiny = textures.filter(|t| !t.is_empty());
    let destiny_row = |top: f32, textures: &[TextureId]| {
        let (side, mut x) = (row - s.len(1.0), m.note.left());
        for (choice, texture) in card.destiny.iter().zip(textures) {
            let pic = Rect::from_min_size(pos2(x, top + s.len(DESTINY_ICON_DROP)), vec2(side, side));
            icon(painter, pic, *texture, DESTINY_ICON_CORNER, s);
            x = pic.right() + s.len(DESTINY_RATE_GAP);
            if let Some(rate) = choice.rate {
                let galley = sans(percent(f32::from(rate) / 100.0), QUIET);
                at(pos2(x, top), &galley, QUIET);
                x += galley.size().x;
            }
            x += s.len(DESTINY_NEXT_GAP);
        }
    };
    match card.grade {
        // "few games" where a lettered card's rate goes, on its baseline: after Minimal's "?",
        // which holds that place there.
        Grade::FewGames => {
            let few = sans(cut("few games", m.note.right() - rate_at.x, &measure), FADED);
            at(pos2(rate_at.x, base() - baseline(&few)), &few, FADED);
        }
        Grade::Letter(letter) => {
            if let Some(rate) = card.win_rate {
                if look == CardLook::Minimal {
                    let (size, row) = MINIMAL_RATE;
                    minimal(number_line(painter, letter, rate, s.text(size), s.row(row, size)));
                } else {
                    let line = rate_line(painter, letter, rate, s);
                    outlined_at(painter, &line, rate_at, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
                }
            }
        }
    }
    // The note in its box on one or two rows, or Weapon of Destiny's icons on row 1, on every card.
    if let Some(textures) = &destiny {
        destiny_row(m.note.top(), textures);
    } else if let Some(note) = card.note.as_deref() {
        let (starred, text) = card_note(painter, note, width, s, &font);
        if starred {
            mark(m.note.top());
        }
        at(m.note.min + vec2(star_indent(starred, s), 0.0), &sans(text, QUIET), QUIET);
    }
}

/// "54.2%" in the sans on the rate's line box: the number in its tier's color, the "%" quiet.
fn rate_line(painter: &Painter, letter: char, rate: f32, s: Scale) -> Arc<Galley> {
    number_line(painter, letter, rate, s.text(RATE_TYPE), s.row(RATE_SIZE, RATE_TYPE))
}

/// The rate's type in `color`, on its line box.
fn rate_format(s: Scale, color: Color32) -> TextFormat {
    TextFormat {
        font_id: fonts::strong(s.text(RATE_TYPE)),
        color,
        line_height: Some(s.row(RATE_SIZE, RATE_TYPE)),
        ..Default::default()
    }
}

/// "54.2%" in the sans at `size` points on `row` point rows: the number in its tier's color, the
/// "%" quiet.
fn number_line(painter: &Painter, letter: char, rate: f32, size: f32, row: f32) -> Arc<Galley> {
    let text = percent(rate);
    let format = |color| TextFormat {
        font_id: fonts::strong(size),
        color,
        line_height: Some(row),
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.append(text.trim_end_matches('%'), 0.0, format(tier_color(letter)));
    job.append("%", 0.0, format(QUIET));
    painter.layout_job(job)
}

/// Minimal's mark when there's no rate to show: `text` ("?", or a letter) in `color`, in the
/// rate's type there.
fn mark_line(painter: &Painter, text: &str, color: Color32, s: Scale) -> Arc<Galley> {
    let (size, row) = MINIMAL_RATE;
    let format = TextFormat {
        font_id: fonts::strong(s.text(size)),
        color,
        line_height: Some(s.row(row, size)),
        ..Default::default()
    };
    painter.layout_job(LayoutJob::single_section(text.into(), format))
}

/// Where `galley`'s first line sits, from its top: its first glyph's baseline.
pub(crate) fn baseline(galley: &Galley) -> f32 {
    let first = galley.rows.first().and_then(|r| r.row.glyphs.first().map(|g| r.pos.y + g.pos.y));
    first.unwrap_or(galley.size().y)
}

/// "52.6%" in the sans under a bench portrait: the number in the window text and the "%" quiet,
/// every label alike, with the sans outline and drop never thinner than at 1080p. No plate.
fn paint_bench(painter: &Painter, label: &Label, s: Scale) {
    let m = place::bench(label.slot, s);
    let format = |color| TextFormat {
        font_id: fonts::strong(m.size),
        color,
        line_height: Some(m.line.height()),
        ..Default::default()
    };
    let text = percent(label.rate);
    let mut job = LayoutJob::default();
    job.append(text.trim_end_matches('%'), 0.0, format(TEXT));
    job.append("%", 0.0, format(QUIET));
    let line = painter.layout_job(job);
    let at = pos2(m.line.center().x - line.size().x / 2.0, m.line.top());
    outlined_at(painter, &line, at, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), m.scale);
}

/// A grade letter's color, which its pen stroke shares: S and A in the red ink, B amber, C and D a
/// low grey. The win rate beside it keeps its own colors (`tier_color`).
fn grade_color(letter: char) -> Color32 {
    match letter {
        'S' | 'A' => INK,
        'B' => NEAR,
        _ => LOW_TIER,
    }
}

/// A win rate's number takes its card's tier color, read from the letter alone (the tracker's
/// three colors): S and A teal, B amber, C and D red.
fn tier_color(letter: char) -> Color32 {
    match letter {
        'S' | 'A' => REACHED,
        'B' => NEAR,
        _ => FAR,
    }
}

/// The lines above the cards: in Caveat at `LINE_TYPE`'s sizes in Red pen, in the sans at
/// `SANS_LINE`'s in the other looks; on their edgeless shade when `shaded`.
fn paint_lines(
    painter: &Painter,
    row: geometry::Rect,
    lines: &[String],
    s: Scale,
    look: CardLook,
    shaded: bool,
) {
    let place = place::lines(row, lines.len(), s);
    if shaded {
        painter.add(Shape::mesh(shade(place.shade)));
    }
    for ((text, (top, height)), (hand_size, sans_size)) in
        lines.iter().zip(&place.rows).zip(LINE_TYPE.into_iter().zip(SANS_LINE))
    {
        let (font, outline) = match look {
            CardLook::RedPen => (fonts::hand(s.text(hand_size)), HAND_OUTLINE),
            CardLook::Clean | CardLook::Minimal => (fonts::strong(s.text(sans_size)), SANS_OUTLINE),
        };
        let text = cut(text, place.width, measure(painter, &font));
        let format =
            TextFormat { font_id: font, color: INK, line_height: Some(*height), ..Default::default() };
        let line = painter.layout_job(LayoutJob::single_section(text, format));
        let at = pos2(place.center - line.size().x / 2.0, *top);
        outlined(painter, &line, at, INK, outline, 0.0, s);
    }
}

/// An item icon in `rect`: its `corner` px corners (at 1080p), a 2 px dark outline and a 3 px
/// drop below. The outline and the drop keep their size whatever the tracker's.
pub(crate) fn icon(painter: &Painter, rect: Rect, texture: TextureId, corner: f32, s: Scale) {
    let (corner, ring) = (s.len(corner), s.fixed(2.0));
    let around = rect.expand(ring);
    let drop = Color32::from_black_alpha(128);
    painter.add(RectShape::filled(around.translate(vec2(0.0, s.fixed(3.0))), corner + ring, drop));
    painter.add(RectShape::filled(around, corner + ring, OUTLINE));
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    painter.add(RectShape::filled(rect, corner, Color32::WHITE).with_texture(texture, whole));
}

pub(crate) fn scrim_color(alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(SCRIM.r(), SCRIM.g(), SCRIM.b(), (alpha * 255.0).round() as u8)
}

/// The scrim in `rect`: 5 rows of vertex colors down `SCRIM_RAMP`, clear at the top, with its two
/// lower corners rounded by `corner` (a short fan of extra vertices at the bottom).
fn scrim(rect: Rect, corner: f32) -> Mesh {
    // A rect with no height (upside down, flat or NaN; no real client gives one) draws nothing.
    if rect.height().is_nan() || rect.height() <= 0.0 {
        return Mesh::default();
    }
    let alpha = |y: f32| {
        let f = ((y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let k = SCRIM_RAMP.windows(2).position(|w| f <= w[1].0).unwrap_or(3);
        let ((f0, a0), (f1, a1)) = (SCRIM_RAMP[k], SCRIM_RAMP[k + 1]);
        a0 + (a1 - a0) * (f - f0) / (f1 - f0)
    };
    let corner = corner.clamp(0.0, rect.height() * (1.0 - SCRIM_RAMP[3].0));
    let mut ys: Vec<f32> = SCRIM_RAMP[..4].iter().map(|(f, _)| rect.top() + f * rect.height()).collect();
    ys.push(rect.bottom() - corner);
    let mut mesh = Mesh::default();
    for y in &ys {
        mesh.colored_vertex(pos2(rect.left(), *y), scrim_color(alpha(*y)));
        mesh.colored_vertex(pos2(rect.right(), *y), scrim_color(alpha(*y)));
    }
    for k in (0..2 * (ys.len() as u32 - 1)).step_by(2) {
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    // The bottom band, round one corner, along the bottom and round the other, as a fan from the
    // band's top-left vertex (the band is convex).
    let (first, last) = (2 * (ys.len() as u32 - 1), 2 * (ys.len() as u32 - 1) + 1);
    let steps = 4;
    let arc = |i: usize| i as f32 / steps as f32 * FRAC_PI_2;
    let left = (1..=steps).map(|i| {
        pos2(rect.left() + corner * (1.0 - arc(i).cos()), rect.bottom() - corner * (1.0 - arc(i).sin()))
    });
    let right = (0..steps).map(|i| {
        pos2(rect.right() - corner * (1.0 - arc(i).sin()), rect.bottom() - corner * (1.0 - arc(i).cos()))
    });
    let mut ids = Vec::new();
    for p in left.chain(right) {
        ids.push(mesh.vertices.len() as u32);
        mesh.colored_vertex(p, scrim_color(alpha(p.y)));
    }
    ids.push(last);
    for w in ids.windows(2) {
        mesh.add_triangle(first, w[0], w[1]);
    }
    mesh
}

/// An edgeless shade in `rect`: a 3 × 3 mesh of vertex colors, clear on every edge and `SHADE` in
/// the middle. Every triangle touches the middle, so it fades evenly to each edge.
fn shade(rect: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    for j in 0..3 {
        for i in 0..3 {
            let p = pos2(
                rect.left() + rect.width() * i as f32 / 2.0,
                rect.top() + rect.height() * j as f32 / 2.0,
            );
            mesh.colored_vertex(p, scrim_color(if (i, j) == (1, 1) { SHADE } else { 0.0 }));
        }
    }
    for [a, b] in [[0, 1], [1, 2], [2, 5], [5, 8], [8, 7], [7, 6], [6, 3], [3, 0]] {
        mesh.add_triangle(4, a, b);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::UiFaces;
    use crate::place::{BENCH_FLOOR, BENCH_TYPE, RATE_TYPE};
    use crate::theme::{FAR, NEAR, QUIET, REACHED};
    use augur_core::bench::LABEL_GAP;
    use augur_core::combo::Combo;
    use augur_core::geometry::{Layout, card_frames};
    use augur_core::notes::DestinyChoice;
    use augur_core::overlay::Item;
    use augur_core::settings::{CARD_SIZES, CardLook, STEP};
    use egui::{Context, FontId, RawInput, ViewportId};

    const CLIENT: geometry::Rect = geometry::Rect { x: 0, y: 0, w: 1920, h: 1080 };

    fn frames(layout: Layout) -> Vec<geometry::Rect> {
        card_frames(CLIENT, layout)
    }

    fn one_card(grade: Grade, note: Option<&str>) -> Overlay {
        let frame = frames(Layout::Three)[1];
        Overlay {
            client: CLIENT,
            cards: vec![Card { frame, grade, win_rate: None, note: note.map(String::from), destiny: vec![] }],
            row: Some(geometry::Rect { x: 443, w: 1034, ..frame }),
            ..Overlay::default()
        }
    }

    fn rated(grade: Grade, rate: f32, note: Option<&str>) -> Overlay {
        let mut o = one_card(grade, note);
        o.cards[0].win_rate = Some(rate);
        o
    }

    /// A `side` × `side` PNG of one color.
    fn png(side: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 120, 40, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn icons() -> ItemIcons {
        ItemIcons::new(Icons { version: 1, png: BTreeMap::from([(4629, png(48)), (3118, png(48))]) })
    }

    /// What `paint` adds, at `ppp` pixels per point, on a 1920 × 1080 client.
    fn painted(overlay: &Overlay, ppp: f32) -> Vec<Shape> {
        painted_with(overlay, ppp, &mut icons())
    }

    fn painted_with(overlay: &Overlay, ppp: f32, icons: &mut ItemIcons) -> Vec<Shape> {
        painted_by(overlay, ppp, icons, paint)
    }

    /// What `by` (`paint` or `paint_sample`) adds, at `ppp` pixels per point, on a 1920 × 1080 client.
    fn painted_by(
        overlay: &Overlay,
        ppp: f32,
        icons: &mut ItemIcons,
        by: fn(&Painter, &Overlay, &mut ItemIcons),
    ) -> Vec<Shape> {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0) / ppp)),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| by(ui.painter(), overlay, icons));
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        shapes
    }

    fn texts(shapes: &[Shape]) -> Vec<&TextShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    fn chars(text: &str) -> f32 {
        text.chars().count() as f32
    }

    /// The text a galley shows, row by row.
    fn shown(galley: &Galley) -> Vec<String> {
        galley.rows.iter().map(|r| r.glyphs.iter().map(|g| g.chr).collect()).collect()
    }

    /// The text of each outlined galley, once (the ink copy is every 10th shape), and its ink: the
    /// copy's color, or its first section's when each part keeps its own.
    fn inked(shapes: &[Shape]) -> Vec<(String, Color32)> {
        outlined(shapes)
            .iter()
            .map(|o| {
                let ink = o.ink.override_text_color.unwrap_or(o.ink.galley.job.sections[0].format.color);
                (o.ink.galley.text().to_string(), ink)
            })
            .collect()
    }

    /// One outlined text as the painter draws it: its drop copy, 8 outline copies, then its ink.
    struct Outlined<'a> {
        drop: &'a TextShape,
        outlines: Vec<&'a TextShape>,
        ink: &'a TextShape,
    }

    impl Outlined<'_> {
        /// Every copy, in paint order.
        fn copies(&self) -> impl Iterator<Item = &TextShape> {
            std::iter::once(self.drop).chain(self.outlines.iter().copied()).chain(std::iter::once(self.ink))
        }
    }

    /// Each outlined text in paint order. On a card: the grade, its win rate when shown, then its
    /// note (one text, however many rows); on a few-games card: the "?", "few games", then its fit.
    fn outlined(shapes: &[Shape]) -> Vec<Outlined<'_>> {
        let t = texts(shapes);
        assert_eq!(t.len() % 10, 0, "every text with a drop and 8 outline copies");
        t.chunks(10).map(|c| Outlined { drop: c[0], outlines: c[1..9].to_vec(), ink: c[9] }).collect()
    }

    #[test]
    fn a_rate_is_the_sans_its_number_in_the_tier_s_color_and_its_percent_quiet() {
        for (letter, color) in [('S', REACHED), ('A', REACHED), ('B', NEAR), ('C', FAR), ('D', FAR)] {
            let shapes = painted(&rated(Grade::Letter(letter), 54.2, None), 1.0);
            let number = &outlined(&shapes)[1];
            let rate = number.ink;
            assert_eq!(rate.galley.text(), "54.2%", "{letter}");
            let parts: Vec<(&str, Color32, FontId)> = rate
                .galley
                .job
                .sections
                .iter()
                .map(|s| {
                    (
                        &rate.galley.job.text[s.byte_range.start.0..s.byte_range.end.0],
                        s.format.color,
                        s.format.font_id.clone(),
                    )
                })
                .collect();
            let font = fonts::strong(RATE_TYPE);
            assert_eq!(parts, vec![("54.2", color, font.clone()), ("%", QUIET, font)], "{letter}");
            assert_eq!(rate.override_text_color, None, "each part keeps its own color");
            assert_eq!(rate.galley.job.sections[0].format.line_height, Some(RATE_SIZE));
            // The sans outline: a drop 2 px below at 50 %, then 8 copies 1 px away.
            assert_eq!(number.drop.override_text_color, Some(Color32::from_black_alpha(128)));
            assert!((number.drop.pos - rate.pos - vec2(0.0, 2.0)).length() < 1e-4);
            assert!(number.outlines.iter().all(|c| c.override_text_color == Some(OUTLINE)));
            assert!(number.outlines.iter().all(|c| (c.pos - rate.pos).length() <= 1.5));
        }
    }

    /// The letter's color, its pen stroke's ink and its rate's number color, for a rated card with
    /// `letter`. The card's meshes are the scrim, the stroke's dark underlay and its ink, in that order.
    fn grade_colors(letter: char) -> (Color32, Color32, Color32) {
        let shapes = painted(&rated(Grade::Letter(letter), 50.0, None), 1.0);
        let meshes: Vec<&Mesh> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Mesh(m) => Some(&**m),
                _ => None,
            })
            .collect();
        let firsts: Vec<Color32> = meshes.iter().map(|m| m.vertices[0].color).collect();
        let clear = Color32::from_rgba_unmultiplied(SCRIM.r(), SCRIM.g(), SCRIM.b(), 0);
        assert_eq!(firsts[..2], [clear, OUTLINE], "{letter}: the scrim, then the stroke's dark underlay");
        assert_eq!(meshes.len(), 3, "{letter}: then the stroke's ink, and no other mesh");
        assert!(matches!(&shapes[2], Shape::Mesh(_)), "{letter}: the stroke comes before the grade's text");
        let stroke = meshes[2];
        assert!(stroke.vertices.iter().all(|v| v.color == stroke.vertices[0].color), "one ink");
        let lines = inked(&shapes);
        (lines[0].1, stroke.vertices[0].color, lines[1].1)
    }

    #[test]
    fn an_s_or_a_grade_and_its_stroke_stay_in_red_ink() {
        for letter in ['S', 'A'] {
            assert_eq!(grade_colors(letter), (INK, INK, REACHED), "{letter}: the rate keeps its own color");
        }
    }

    #[test]
    fn a_b_grade_and_its_stroke_are_amber() {
        assert_eq!(grade_colors('B'), (NEAR, NEAR, NEAR));
    }

    #[test]
    fn a_c_or_d_grade_and_its_stroke_are_grey() {
        for letter in ['C', 'D'] {
            assert_eq!(
                grade_colors(letter),
                (LOW_TIER, LOW_TIER, FAR),
                "{letter}: the rate keeps its own color"
            );
        }
    }

    #[test]
    fn a_lettered_card_with_a_rate_writes_it_at_the_grades_foot() {
        let shapes = painted(&rated(Grade::Letter('S'), 54.2, Some("Fits Back To Basics")), 1.0);
        assert_eq!(
            inked(&shapes),
            vec![("S".into(), INK), ("54.2%".into(), REACHED), ("Fits Back To Basics".into(), QUIET)],
            "grade, its number, then the note"
        );
        let number = &outlined(&shapes)[1];
        let rate = number.ink;
        let m = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0));
        assert!((rate.pos - m.rate).length() < 0.01, "{:?} {:?}", rate.pos, m.rate);
        assert_eq!(rate.angle, 0.0);
        assert_eq!(number.drop.override_text_color, Some(Color32::from_black_alpha(128)), "the sans drop");
        let box_ = Rect::from_min_size(rate.pos, rate.galley.size());
        assert!(box_.width() < 80.0 && box_.top() >= m.note.bottom(), "{box_:?}");
    }

    #[test]
    fn few_games_and_no_rate_write_no_number() {
        let few = painted(&rated(Grade::FewGames, 54.2, None), 1.0);
        assert!(inked(&few).iter().all(|(t, _)| !t.contains('%')), "few games never shows a number");
        let old = painted(&one_card(Grade::Letter('B'), None), 1.0);
        assert_eq!(inked(&old), vec![("B".into(), NEAR)], "a pack without rates: the letter alone");
    }

    #[test]
    fn a_lettered_card_paints_scrim_stroke_grade_then_note() {
        let shapes = painted(&one_card(Grade::Letter('S'), Some("Fits Back To Basics")), 1.0);
        let first = |s: &Shape| match s {
            Shape::Mesh(m) => Some(m.vertices[0].color),
            _ => None,
        };
        let meshes: Vec<_> = shapes[..3].iter().map(first).collect();
        let clear = Color32::from_rgba_unmultiplied(SCRIM.r(), SCRIM.g(), SCRIM.b(), 0);
        assert_eq!(meshes, vec![Some(clear), Some(OUTLINE), Some(INK)], "scrim, stroke underlay, stroke ink");
        let groups = outlined(&shapes);
        assert_eq!(groups.len(), 2, "the grade and the note, each with a drop and 8 outline copies");
        let (grade, note) = (&groups[0], &groups[1]);
        assert_eq!(grade.drop.override_text_color, Some(Color32::from_black_alpha(140)));
        assert!(grade.outlines.iter().all(|c| c.override_text_color == Some(OUTLINE)));
        assert_eq!(grade.ink.override_text_color, Some(INK));
        assert!(grade.copies().all(|t| (t.angle - TILT.to_radians()).abs() < 1e-6));
        assert!(note.copies().all(|t| t.angle == 0.0));
        assert_eq!(note.drop.override_text_color, Some(Color32::from_black_alpha(128)));
        assert_eq!(inked(&shapes), vec![("S".into(), INK), ("Fits Back To Basics".into(), QUIET)]);
    }

    #[test]
    fn the_note_is_the_quiet_sans_on_its_rows() {
        let shapes = painted(&one_card(Grade::Letter('B'), Some("Builds Archmage loop (2 of 3)")), 1.0);
        let note = outlined(&shapes)[1].ink;
        let format = &note.galley.job.sections[0].format;
        assert_eq!(note.override_text_color, Some(QUIET));
        assert_eq!((format.font_id.clone(), format.line_height), (fonts::strong(NOTE_TYPE), Some(NOTE_ROW)));
        let m = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0));
        assert!((note.pos - m.note.min).length() < 0.01);
        assert!(note.galley.size().x <= m.note.width() + 0.01);
        assert_eq!(
            outlined(&shapes)[1].drop.override_text_color,
            Some(Color32::from_black_alpha(128)),
            "the sans drop"
        );
    }

    #[test]
    fn the_grade_turns_about_the_middle_of_its_cell() {
        let shapes = painted(&one_card(Grade::Letter('B'), None), 1.0);
        let grade = &outlined(&shapes)[0];
        let ink = grade.ink;
        let center =
            ink.pos + egui::emath::Rot2::from_angle(ink.angle) * (ink.galley.rect.center().to_vec2());
        let cell = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0)).grade;
        assert!((center - cell).length() < 0.01, "{center:?} {cell:?}");
        assert_eq!(ink.galley.job.sections[0].format.font_id, fonts::brush(76.0), "the mocks' 76 px brush");
        // The drop copy sits 4 px straight below the ink.
        assert!((grade.drop.pos - ink.pos - vec2(0.0, 4.0)).length() < 1e-4);
    }

    #[test]
    fn a_few_games_card_says_few_games_in_the_rate_s_place_and_its_note_on_two_rows() {
        let note = "Fits Upgrade Sword of Blossoming Dawn";
        // 65 %: Minimal's type is floored there, the nearest "few games" comes to the note box.
        for (look, size) in CardLook::ALL.into_iter().flat_map(|l| [65, 100].map(move |k| (l, k))) {
            let s = Scale::new(1080, 1.0).sized(size);
            let m = place::card(frames(Layout::Three)[1], s);
            let few = painted(&looked(one_card(Grade::FewGames, Some(note)), look, size), 1.0);
            let lettered = painted(&looked(rated(Grade::Letter('B'), 50.1, Some(note)), look, size), 1.0);
            let at = format!("{look:?} {size} %");
            assert_eq!(few.iter().filter(|s| matches!(s, Shape::Mesh(_))).count(), 1, "the scrim only");
            let lines = inked(&few);
            assert_eq!((lines[0].0.as_str(), lines[0].1), ("?", FADED), "{at}");
            assert_eq!((lines[1].0.as_str(), lines[1].1), ("few games", FADED), "{at}");
            let label = galley_of(&few, "few games").expect("few games");
            let rate = galley_of(&lettered, "50.1%").expect("the rate");
            assert_eq!(
                label.galley.job.sections[0].format.font_id,
                note_type(look, s).0,
                "{at}: the note's type"
            );
            assert!((base_of(label) - base_of(rate)).abs() < 0.01, "{at}: on the rate's baseline");
            assert!(label.pos.y >= m.note.bottom(), "{at}: under the note box");
            if look == CardLook::Minimal {
                let mark = galley_of(&few, "?").expect("?");
                let after = mark.pos.x + mark.galley.size().x + s.len(CLEAN_GAP);
                assert!((label.pos.x - after).abs() < 0.01, "{at}: after Minimal's ?");
            } else {
                assert!((label.pos.x - rate.pos.x).abs() < 0.01, "{at}: where the rate starts");
            }
            // The note: both rows, as the lettered card draws it.
            let (a, b) = (outlined(&few).pop().unwrap().ink, outlined(&lettered).pop().unwrap().ink);
            assert_eq!(a.override_text_color, Some(QUIET));
            assert_eq!((shown(&a.galley), a.pos), (shown(&b.galley), b.pos), "{at}");
            assert_eq!(shown(&a.galley).len(), 2, "{at}: two rows");
        }
        let alone = painted(&one_card(Grade::FewGames, None), 1.0);
        assert_eq!(inked(&alone).iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["?", "few games"]);
    }

    #[test]
    fn a_long_note_balances_onto_two_lines_and_is_cut_after_the_second_keeping_its_count() {
        let s = painted(&one_card(Grade::Letter('B'), Some("Fits Upgrade Sword of Blossoming Dawn")), 1.0);
        let note = outlined(&s)[1].ink;
        assert_eq!(shown(&note.galley), vec!["Fits Upgrade Sword", "of Blossoming Dawn"]);
        assert!((note.galley.rows[1].pos.y - NOTE_ROW).abs() < 0.6, "rows a note row apart");
        let long = "Builds Spellblade and every other style it starts on the way (2 of 3)";
        let s = painted(&one_card(Grade::Letter('B'), Some(long)), 1.0);
        let note = outlined(&s)[1].ink;
        let rows = shown(&note.galley);
        // The name is cut after a whole word, and the count stays whole on row 2.
        let head = rows.join(" ");
        let head = head.strip_suffix("… (2 of 3)");
        assert!(rows.len() == 2 && head.is_some_and(|h| long.starts_with(&format!("{h} "))), "{rows:?}");
        assert!(rows[1].ends_with("(2 of 3)"), "the count on row 2: {rows:?}");
        assert!(note.galley.size().x <= 170.0);
    }

    #[test]
    fn cut_ends_after_the_last_whole_word_that_fits() {
        assert_eq!(cut("Fits Heavy Hitter", 17.0, chars), "Fits Heavy Hitter");
        assert_eq!(cut("Fits Upgrade Sword of Blossoming Dawn", 20.0, chars), "Fits Upgrade Sword…");
        assert_eq!(
            cut("Unlocks Archmage loop", 18.0, chars),
            "Unlocks Archmage…",
            "no space before the dots"
        );
        assert_eq!(
            cut("Supercalifragilistic", 8.0, chars),
            "Superca…",
            "a first word too long is cut inside"
        );
    }

    #[test]
    fn balance_breaks_at_the_most_even_space_that_fits() {
        assert_eq!(balance("Fits Heavy Hitter", 20.0, chars), "Fits Heavy Hitter", "fits on one line");
        assert_eq!(balance("Builds Archmage loop (2 of 3)", 16.0, chars), "Builds Archmage\nloop (2 of 3)");
        assert_eq!(
            balance("+60 haste → 145 / 220", 12.0, chars),
            "+60 haste\n→ 145 / 220",
            "the first of a tie"
        );
        let long = "Builds Spellblade and every other style it starts (2 of 3)";
        assert_eq!(
            balance(long, 20.0, chars),
            "Builds Spellblade\nand every other…",
            "too long for two lines"
        );
        assert_eq!(balance("Unbreakable everlasting", 10.0, chars), "Unbreakab…", "no word fits");
    }

    #[test]
    fn a_card_note_is_kept_in_egui_s_memory_by_text_room_type_and_scale_and_cleared_past_64() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let kept = |ctx: &Context| ctx.data_mut(|d| d.get_temp::<Notes>(notes_id())).map_or(0, |n| n.0.len());
        let (s, note) = (Scale::new(1080, 1.0), "Builds Spellblade and every other style it starts (2 of 3)");
        for frame in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                let painter = ui.painter();
                if frame == 0 {
                    return;
                }
                let font = note_font(s);
                let first = card_note(painter, note, 150.0, s, &font);
                assert_eq!(first, lettered_note(note, 150.0, s, measure(painter, &font)), "as laid out");
                assert_eq!(kept(painter.ctx()), 1);
                // Found, not laid out again: a note planted under its key comes back as it is.
                painter.ctx().data_mut(|d| {
                    let kept = &mut d.get_temp_mut_or_default::<Notes>(notes_id()).0;
                    *kept.values_mut().next().expect("one kept") = "planted".into();
                });
                assert_eq!(card_note(painter, note, 150.0, s, &font), (false, "planted".into()));
                // Each of these is another entry: the text, the room, the size, the face. A ✦ is
                // drawn, not laid out: its note is the same text in less room.
                card_note(painter, "Archmage loop (2 of 3)", 150.0, s, &font);
                card_note(painter, note, 149.0, s, &font);
                card_note(painter, note, 150.0, s, &fonts::strong(15.0));
                card_note(painter, note, 150.0, s, &fonts::ui(16.0));
                let (star, _) = card_note(painter, &format!("{}{note}", notes::STAR), 150.0, s, &font);
                assert!(star);
                assert_eq!(kept(painter.ctx()), 6);
                for k in 6..NOTES {
                    card_note(painter, &format!("{note} {k}"), 150.0, s, &font);
                }
                assert_eq!(kept(painter.ctx()), NOTES, "64 kept");
                card_note(painter, "one more", 150.0, s, &font);
                assert_eq!(kept(painter.ctx()), 1, "past 64, cleared whole");
            });
            out.textures_delta.clear();
        }
        // The window's scale is the last part of the key: the same note at 1.5 is another entry.
        ctx.set_pixels_per_point(1.5);
        for frame in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                let painter = ui.painter();
                if frame == 1 {
                    assert_eq!(painter.pixels_per_point(), 1.5);
                    card_note(painter, "one more", 150.0, s, &note_font(s));
                    assert_eq!(kept(painter.ctx()), 2, "another scale, another entry");
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn the_count_keeping_cut_keeps_a_whole_note_whole_its_count_on_one_row_and_ends_at_a_word() {
        let s = Scale::new(1080, 1.0);
        // Whole on two rows, split at a double space: not a cut, so no "…" comes in.
        let spaced = "Aa Bb Cc  (2 of 3)";
        assert_eq!(balance(spaced, 17.0, chars), "Aa Bb Cc\n(2 of 3)");
        assert_eq!(lettered_note(spaced, 17.0, s, chars).1, "Aa Bb Cc\n(2 of 3)");
        // A cut that fits only with its count split over the rows isn't taken: `balance`'s stands.
        let narrow = "A B C D (2 of 3)";
        assert_eq!(lettered_note(narrow, 7.0, s, chars).1, balance(narrow, 7.0, chars));
        // A cut never ends on a word with no letter or number in it ("Mystic Punch +…").
        assert_eq!(lettered_note("Aa Bb + Cccccccccc (2 of 3)", 8.0, s, chars).1, "Aa Bb…\n(2 of 3)");
    }

    #[test]
    fn a_note_that_won_t_fit_two_lines_keeps_its_count_and_cuts_its_name_at_a_word() {
        let s = Scale::new(1080, 1.0);
        let note = "Courage of the Colossus chain (2 of 2)";
        // No space splits it into two lines of 20: `balance` cuts inside the count.
        assert_eq!(balance(note, 20.0, chars), "Courage of the\nColossus chain (2…");
        assert_eq!(lettered_note(note, 20.0, s, chars).1, "Courage of the\nColossus… (2 of 2)");
        // A note that fits, or ends in no count, is `balance`'s.
        let whole = "Archmage loop (2 of 3)";
        assert_eq!(lettered_note(whole, 20.0, s, chars).1, balance(whole, 20.0, chars));
        let plain = "Builds From Beginning To End chain";
        assert_eq!(lettered_note(plain, 20.0, s, chars).1, balance(plain, 20.0, chars));
        // Two words at least: a head that fits only as one word keeps `balance`'s cut.
        let long = "Supercalifragilistic expialidocious (2 of 3)";
        assert_eq!(lettered_note(long, 22.0, s, chars).1, balance(long, 22.0, chars));
        // After a ✦, the count is kept in the room the star leaves.
        let starred = format!("{}{note}", notes::STAR);
        let (star, shown) = lettered_note(&starred, 20.0 + star_indent(true, s), s, chars);
        assert!(star && shown == "Courage of the\nColossus… (2 of 2)", "{shown:?}");
    }

    #[test]
    fn the_scrim_ramps_down_its_rows_and_rounds_its_lower_corners() {
        let rect = Rect::from_min_max(pos2(815.0, 580.0), pos2(1105.0, 687.0));
        let m = scrim(rect, 8.0);
        assert!(m.is_valid());
        let rows: Vec<(f32, u8)> =
            m.vertices.iter().step_by(2).take(4).map(|v| (v.pos.y, v.color.a())).collect();
        assert_eq!(rows, vec![(580.0, 0), (592.8, 36), (606.8, 97), (628.2, 158)]);
        assert!(m.vertices.iter().all(|v| rect.expand(1e-3).contains(v.pos)));
        let bottom: Vec<_> = m.vertices.iter().filter(|v| (v.pos.y - 687.0).abs() < 1e-3).collect();
        assert!(bottom.len() >= 2 && bottom.iter().all(|v| v.color.a() == 184), "0.72 at the bottom");
        // The lower corners are cut round: nothing at the rect's own bottom corners.
        assert!(m.vertices.iter().all(|v| (v.pos - rect.left_bottom()).length() > 2.0));
        for v in m.vertices.iter().filter(|v| v.pos.y > 679.0 && v.pos.x < 823.0) {
            assert!(((v.pos - pos2(823.0, 679.0)).length() - 8.0).abs() < 1e-3, "{:?}", v.pos);
        }
    }

    #[test]
    fn the_shade_is_clear_on_every_edge_and_darkest_in_the_middle() {
        let rect = Rect::from_center_size(pos2(960.0, 800.0), vec2(1120.0, 112.0));
        let m = shade(rect);
        assert_eq!((m.vertices.len(), m.indices.len()), (9, 24));
        let edge = m.vertices.iter().filter(|v| v.pos != rect.center());
        assert!(edge.clone().count() == 8 && edge.into_iter().all(|v| v.color.a() == 0));
        assert_eq!(m.vertices[4].color.a(), 140);
        assert!(m.indices.chunks(3).all(|t| t.contains(&4)));
    }

    #[test]
    fn the_lines_above_the_cards_center_on_the_row_one_line_each() {
        let mut o = one_card(Grade::Letter('A'), None);
        o.under = vec![
            "Archmage loop: Alternate your two loop spells; keep the others ready so every refund lands on \
             the loop, and buy the haste items first."
                .into(),
            "haste 85 / 220 · E 4.9 s, Q 5.4 s".into(),
        ];
        let s = painted(&o, 1.0);
        let meshes = s.iter().filter(|s| matches!(s, Shape::Mesh(_))).count();
        assert_eq!(meshes, 4, "scrim, two stroke strips, then the shade");
        let lines = outlined(&s);
        let (one, two) = (lines[1].ink, lines[2].ink);
        let (cut_line, whole) = (shown(&one.galley), shown(&two.galley));
        assert!(
            cut_line.len() == 1 && cut_line[0].ends_with("and buy the…") && one.galley.size().x <= 1034.0
        );
        assert_eq!(whole, vec!["haste 85 / 220 · E 4.9 s, Q 5.4 s"]);
        for line in [one, two] {
            assert!((line.pos.x + line.galley.size().x / 2.0 - 960.0).abs() < 0.01);
        }
        assert!((one.pos.y - 93.5).abs() < 0.01 && (two.pos.y - 123.4).abs() < 0.01);
        // Nothing of the lines' reaches over a card: what starts above the cards' top edge ends on it.
        let above: Vec<Rect> = s
            .iter()
            .map(Shape::visual_bounding_rect)
            .filter(|r| r.is_positive() && r.min.y < 180.0)
            .collect();
        assert!(above.len() >= 3, "the shade and two lines: {above:?}");
        for r in above {
            assert!(r.max.y <= 180.0, "{r:?} over the cards");
        }
        o.cards.clear();
        assert!(painted(&o, 1.0).is_empty(), "no marks, no lines");
    }

    fn rects(shapes: &[Shape]) -> Vec<&RectShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    /// The overlay without cards: the tracker, compact or expanded.
    fn tracker(expanded: bool, items: &[(i64, &str)]) -> Overlay {
        let items = items.iter().map(|(id, name)| Item { id: *id, name: name.to_string() }).collect();
        let combo = Combo {
            title: "Archmage loop".into(),
            star: false,
            track: None,
            condition: None,
            tip: None,
            items,
            rows: vec![],
            expanded,
            destiny: false,
            counts: vec![],
            leads: vec![],
            destiny_ids: vec![],
        };
        Overlay { client: CLIENT, combo: Some(combo), ..Overlay::default() }
    }

    #[test]
    fn without_cards_the_tracker_is_painted() {
        let o = tracker(true, &[(4629, "Cosmic Drive"), (3118, "Malignance")]);
        let lines: Vec<String> = inked(&painted(&o, 1.0)).into_iter().map(|(t, _)| t).collect();
        assert_eq!(lines, vec!["Archmage loop", "Cosmic Drive", "Malignance"]);
        let compact: Vec<String> = inked(&painted(&tracker(false, &[(4629, "Cosmic Drive")]), 1.0))
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        assert_eq!(compact, vec!["Archmage loop"], "the compact names no items");
    }

    #[test]
    fn the_cards_win_over_the_tracker() {
        let mut o = one_card(Grade::Letter('S'), None);
        o.combo = tracker(true, &[(4629, "Cosmic Drive")]).combo;
        let lines: Vec<String> = inked(&painted(&o, 1.0)).into_iter().map(|(t, _)| t).collect();
        assert_eq!(lines, vec!["S"]);
    }

    #[test]
    fn an_icon_is_decoded_once_and_a_bad_or_huge_one_not_at_all() {
        let ctx = Context::default();
        let mut bad = png(48);
        bad.truncate(40);
        let icons = Icons { version: 1, png: BTreeMap::from([(1, png(48)), (2, bad), (3, png(300))]) };
        let mut icons = ItemIcons::new(icons);
        let first = icons.texture(&ctx, 1).expect("a 48 px icon decodes");
        assert_eq!(icons.texture(&ctx, 1), Some(first), "the same texture the next time");
        assert_eq!(ctx.tex_manager().read().num_allocated(), 2, "the font atlas and the one icon");
        assert_eq!(
            (icons.texture(&ctx, 2), icons.texture(&ctx, 3), icons.texture(&ctx, 9)),
            (None, None, None)
        );
        assert_eq!(icons.loaded.len(), 4, "the misses are kept too, so they're not tried again");
        let o = tracker(false, &[(1, "Cosmic Drive")]);
        let shapes = painted_with(&o, 1.0, &mut icons);
        assert!(rects(&shapes).iter().any(|r| r.brush.as_ref().is_some_and(|b| b.fill_texture_id == first)));
    }

    #[test]
    fn at_150_percent_everything_is_two_thirds_the_points() {
        let o = one_card(Grade::Letter('S'), Some("Fits Back To Basics"));
        let (px, pt) = (painted(&o, 1.0), painted(&o, 1.5));
        let (a, b) = (outlined(&px)[1].ink, outlined(&pt)[1].ink);
        assert!((b.pos - a.pos.to_vec2().to_pos2() / 1.5).length() < 0.01);
        let size = |t: &TextShape| t.galley.job.sections[0].format.font_id.size;
        assert!((size(b) - NOTE_TYPE / 1.5).abs() < 1e-4);
    }

    /// The ✦'s three fans in paint order (drop, underlay, ink): the meshes of 9 vertices.
    fn star_fans(shapes: &[Shape]) -> Vec<&Mesh> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Mesh(m) if m.vertices.len() == 9 => Some(&**m),
                _ => None,
            })
            .collect()
    }

    /// How far a fan reaches from its middle.
    fn reach(fan: &Mesh) -> f32 {
        fan.vertices.iter().map(|v| (v.pos - fan.vertices[0].pos).length()).fold(0.0, f32::max)
    }

    #[test]
    fn a_unique_style_s_note_starts_with_a_drawn_star_and_the_text_after_it() {
        for ppp in [1.0, 1.5] {
            let s = Scale::new(1080, ppp);
            let o = one_card(Grade::Letter('D'), Some("✦ Builds Bloodlust medic (2 of 3)"));
            let m = place::card(o.cards[0].frame, s);
            let shapes = painted(&o, ppp);
            let fans = star_fans(&shapes);
            let colors: Vec<Color32> = fans.iter().map(|f| f.vertices[0].color).collect();
            assert_eq!(colors, vec![Color32::from_black_alpha(128), OUTLINE, QUIET], "{ppp}");
            assert!(texts(&shapes).iter().all(|t| !t.galley.text().contains('✦')), "the ✦ is drawn, not set");
            let note =
                outlined(&shapes).into_iter().find(|o| o.ink.galley.text().starts_with("Builds")).unwrap();
            let advance = s.len(NOTE_STAR + NOTE_STAR_GAP);
            assert!((note.ink.pos.x - (m.note.left() + advance)).abs() < 0.01, "{ppp}");
            let (drop, under, ink) = (fans[0], fans[1], fans[2]);
            assert!((reach(ink) - s.len(NOTE_STAR / 2.0)).abs() < 1e-3, "{} px across, {ppp}", NOTE_STAR);
            assert!(
                (reach(under) - s.len(NOTE_STAR / 2.0 + SANS_OUTLINE.axial)).abs() < 1e-3,
                "the sans's underlay"
            );
            let fall = drop.vertices[0].pos - ink.vertices[0].pos;
            assert!((fall - vec2(0.0, s.len(SANS_OUTLINE.drop))).length() < 1e-3, "the sans's drop");
            assert!((reach(drop) - s.len(NOTE_STAR / 2.0)).abs() < 1e-3, "the drop isn't grown");
            let right = ink.vertices.iter().map(|v| v.pos.x).fold(f32::MIN, f32::max);
            assert!(right + s.len(NOTE_STAR_GAP) <= note.ink.pos.x + 0.01, "the ✦ never touches the text");
            let row = s.len(NOTE_ROW);
            let middle = ink.vertices[0].pos.y;
            assert!(middle > m.note.top() && middle < m.note.top() + row, "on line 1, {ppp}");
            let center = |top: f32| {
                pos2(m.note.left() + s.len(NOTE_STAR / 2.0), top + row / 2.0 + s.len(NOTE_STAR_DY))
            };
            assert!((ink.vertices[0].pos - center(m.note.top())).length() < 1e-3, "the ✦'s middle, {ppp}");
            // A few-games card: its note starts on line 1 as a lettered card's, the ✦ with it, the
            // words after it.
            let few = painted(&one_card(Grade::FewGames, Some("✦ Long-arm melee")), ppp);
            let ink = star_fans(&few)[2];
            let middle = ink.vertices[0].pos.y;
            assert!(middle > m.note.top() && middle < m.note.top() + row, "on line 1, {ppp}");
            assert!((ink.vertices[0].pos - center(m.note.top())).length() < 1e-3, "its middle, {ppp}");
            let words = outlined(&few).pop().expect("the note is the card's last text").ink;
            assert!((words.pos.x - (m.note.left() + advance)).abs() < 0.01, "after the ✦, {ppp}");
            let right = ink.vertices.iter().map(|v| v.pos.x).fold(f32::MIN, f32::max);
            assert!(right + s.len(NOTE_STAR_GAP) <= words.pos.x + 0.01, "never touching, {ppp}");
        }
        let plain = painted(&one_card(Grade::Letter('B'), Some("Unlocks Archmage loop")), 1.0);
        assert!(star_fans(&plain).is_empty(), "no ✦ on a plain note");
    }

    #[test]
    fn a_star_note_is_laid_out_in_the_width_the_star_leaves() {
        // Its words fit the note's line on a plain note, but not the line less the ✦'s advance.
        let rest = "Unlocks Walking statue";
        let note = |grade, text: &str| {
            let shapes = painted(&one_card(grade, Some(text)), 1.0);
            let last = outlined(&shapes).pop().expect("the note is the card's last text");
            last.ink.galley.clone()
        };
        let m = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0));
        let plain = note(Grade::Letter('B'), rest);
        let left = m.note.width() - NOTE_STAR - NOTE_STAR_GAP;
        assert_eq!(shown(&plain), [rest]);
        assert!(plain.size().x > left, "{} of {left}", plain.size().x);
        let star = format!("{}{rest}", notes::STAR);
        assert_eq!(
            shown(&note(Grade::Letter('B'), &star)),
            ["Unlocks", "Walking statue"],
            "two lines after the ✦"
        );
        // A few-games card's note comes shorter from augur-core and is laid out as a lettered
        // card's, in what the ✦ leaves: each of these fits the plain line, not that, so it takes
        // two lines, its count with it.
        let (counted, long) = ("Walking statue (2 of 3)", "Lethal juggernaut loop");
        for rest in [counted, long] {
            let w = note(Grade::Letter('B'), rest).size().x;
            assert!(w > left && w <= m.note.width(), "{rest}: {w} of {left}");
            let starred = format!("{}{rest}", notes::STAR);
            let few = shown(&note(Grade::FewGames, &starred));
            assert_eq!(few, shown(&note(Grade::Letter('B'), &starred)), "{rest}: as a lettered card's");
            assert_eq!((few.len(), few.join(" ")), (2, rest.to_string()), "{rest}: whole on two lines");
        }
    }

    #[test]
    fn a_few_games_star_note_keeps_its_count_on_two_rows() {
        let rows = |grade, note: &str| {
            let shapes = painted(&one_card(grade, Some(note)), 1.0);
            shown(&outlined(&shapes).pop().expect("the note is the card's last text").ink.galley)
        };
        let line = |note: &str| rows(Grade::FewGames, note);
        assert_eq!(line("✦ Kamikaze (2 of 3)"), ["Kamikaze (2 of 3)"], "it fits one line");
        assert_eq!(line("✦ Walking statue (2 of 3)").join(" "), "Walking statue (2 of 3)", "its count kept");
        assert_eq!(line("✦ Walking statue"), ["Walking statue"]);
        // Each laid out as a lettered card lays the same text out.
        for note in
            ["✦ Walking statue (2 of 3)", "✦ Builds Heartsteel Pantheon", "Builds Crit Culling (2 of 2)"]
        {
            assert_eq!(line(note), rows(Grade::Letter('B'), note), "{note}");
            assert!(line(note).iter().all(|r| !r.contains('…')), "{note}: whole");
        }
        let lettered = painted(&one_card(Grade::Letter('B'), Some("✦ Builds Walking statue (2 of 3)")), 1.0);
        let note = outlined(&lettered).pop().unwrap().ink.galley.clone();
        assert_eq!(
            shown(&note),
            ["Builds Walking", "statue (2 of 3)"],
            "a lettered card keeps the whole note"
        );
    }

    /// The widest drafted why (Durand shield's, 1012 of 1034 px), measured even before the list
    /// carries it.
    const WIDEST_WHY: &str = "Shield of Durand charges in place like a channel, so Don't Change the Channel adds \
                              shields; Bread And Jam brings W back.";
    /// A why a few words too long for row 2, so the check is seen to fail.
    const TOO_LONG_WHY: &str = "Shield of Durand charges in place like a channel, so Don't Change the Channel \
                                adds shields; Bread And Jam brings W back at once.";

    #[test]
    fn every_why_in_the_list_fits_the_second_line_above_three_cards_whole() {
        let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
            .expect("the shipped list loads");
        let mut whys: Vec<&str> =
            list.styles.iter().map(|s| s.why.as_str()).filter(|w| !w.is_empty()).collect();
        whys.extend([WIDEST_WHY, TOO_LONG_WHY]);
        let frames = frames(Layout::Three);
        let last = frames[2];
        let row = geometry::Rect { w: last.x + last.w - frames[0].x, ..frames[0] };
        let width = place::lines(row, 2, Scale::new(1080, 1.0)).width;
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut cut_whys = Vec::new();
        // The second frame, once the fonts are laid out.
        for frame in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                if frame == 1 {
                    let font = fonts::hand(LINE_TYPE[1]);
                    let row_two = measure(ui.painter(), &font);
                    cut_whys = whys.iter().filter(|w| cut(w, width, &row_two) != **w).copied().collect();
                }
            });
            // The font atlas's upload; egui panics on a dropped, unhandled one.
            out.textures_delta.clear();
        }
        assert_eq!(width, 1034.0);
        assert_eq!(cut_whys, [TOO_LONG_WHY], "cut on row 2: only the long one");
    }

    /// The widest drafted unique style's name and its size, measured even before the list carries it.
    const WIDEST_STYLE: (&str, u32) = ("Heartsteel Pantheon", 3);
    /// A chain name too long for a lettered card (measured 2026-12-09), so the check below is seen
    /// to fail.
    const TOO_LONG: &str = "Mystic Punch + The Boom and the Bass chain";

    #[test]
    fn every_style_s_notes_show_whole_on_a_lettered_card_and_on_a_few_games_card() {
        // Measured in egui's built-in sans (`UiFaces::default()`). Windows draws the notes in Segoe
        // UI Semibold, which isn't measured here: estimated between this sans and DejaVu Sans Bold,
        // nearer this one.
        // A lettered card: every style's Unlocks note and each Builds note, past full too. A
        // few-games card: every style's shorter Unlocks and Builds notes, laid out as a lettered
        // card's (a note past full keeps its "Builds").
        let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
            .expect("the shipped list loads");
        let pack = augur_core::pack::DataPack::from_json(include_str!("../../../data/starter.json"))
            .expect("the shipped pack loads");
        // Who a style is for, to name it in a failure: its champions, else "generic" and its roles.
        let whom = |s: &augur_core::styles::Style| {
            let name = |c: &i64| {
                pack.champions.iter().find(|p| p.id == *c).map_or(c.to_string(), |p| p.name.clone())
            };
            match s.champions.as_slice() {
                [] => format!("generic: {}", s.roles.join(", ")),
                ids => ids.iter().map(name).collect::<Vec<_>>().join(", "),
            }
        };
        let mut styles: Vec<(String, String, String, u32, bool)> =
            list.styles.iter().map(|s| (s.id.clone(), whom(s), s.name.clone(), s.full, s.fun)).collect();
        styles.push((
            "the widest draft".into(),
            "Pantheon".into(),
            WIDEST_STYLE.0.into(),
            WIDEST_STYLE.1,
            true,
        ));
        // Two names whose counted notes no card holds whole: the paint must cut those, and NoteFit
        // must say so too.
        for name in ["Ultimate Awakening chain", "Ultimate Unstoppable chain"] {
            styles.push((name.into(), "a name too long".into(), name.into(), 3, false));
        }
        let frame = frames(Layout::Three)[1];
        let card =
            |grade, note: String| Card { frame, grade, win_rate: None, note: Some(note), destiny: vec![] };
        // Each card, and the style it's for: its id and whom.
        let mut cards: Vec<(Card, String)> = Vec::new();
        for (id, whom, style, full, star) in &styles {
            let label = format!("{id} ({whom})");
            let unlocks = notes::Note::Unlocks { style: style.clone(), star: *star, target: None };
            let builds = |n| notes::Note::Builds { style: style.clone(), n, full: *full, star: *star };
            for note in std::iter::once(unlocks.clone()).chain((2..=full + 1).map(builds)) {
                cards.push((card(Grade::Letter('B'), note.text()), label.clone()));
            }
            for note in std::iter::once(unlocks).chain((2..=full + 1).map(builds)) {
                cards.push((card(Grade::FewGames, note.narrow_text()), label.clone()));
            }
        }
        let control = format!("Unlocks {TOO_LONG}");
        cards.push((card(Grade::Letter('B'), control.clone()), "the control".into()));
        let few_control = format!("{}Unlocks {TOO_LONG}", notes::STAR);
        cards.push((card(Grade::FewGames, few_control.clone()), "the few-games control".into()));
        let overlay = Overlay {
            client: CLIENT,
            cards: cards.iter().map(|(c, _)| c.clone()).collect(),
            ..Overlay::default()
        };
        let shapes = painted(&overlay, 1.0);
        let texts = outlined(&shapes);
        // A lettered card: its letter and its note; a few-games card: "?", "few games" and its note.
        let shown = |c: &Card| if c.grade == Grade::FewGames { 3 } else { 2 };
        assert_eq!(texts.len(), cards.iter().map(|(c, _)| shown(c)).sum::<usize>());
        let width = place::card(frame, Scale::new(1080, 1.0)).note.width();
        let mut at = 0;
        let mut cut = Vec::new();
        // The styles with a lettered card the paint cut.
        let mut cut_lettered = std::collections::BTreeSet::new();
        for (c, label) in &cards {
            // The note is each card's last text.
            at += shown(c);
            if !texts[at - 1].ink.galley.text().contains('…') {
                continue;
            }
            if c.grade != Grade::FewGames {
                cut_lettered.insert(label.clone());
            }
            let note = c.note.as_deref().unwrap_or_default();
            let room = width - if note.starts_with(notes::STAR) { NOTE_STAR + NOTE_STAR_GAP } else { 0.0 };
            cut.push(format!("{label}: \"{note}\": no split at one space fits {room} px"));
        }
        let long = |name: &str, n: u32| {
            let note = format!("Builds {name} ({n} of 3)");
            format!("{name} (a name too long): \"{note}\": no split at one space fits {width} px")
        };
        let room = width - NOTE_STAR - NOTE_STAR_GAP;
        let want = [
            long("Ultimate Awakening chain", 2),
            long("Ultimate Awakening chain", 3),
            long("Ultimate Unstoppable chain", 2),
            long("Ultimate Unstoppable chain", 3),
            format!("the control: \"{control}\": no split at one space fits {width} px"),
            format!("the few-games control: \"{few_control}\": no split at one space fits {room} px"),
        ];
        assert_eq!(cut, want, "only the two names too long and the two controls may be cut");
        // The data tool names chains with NoteFit, so it must say what the paint did, style by style.
        let fit = crate::note_fit::NoteFit::new();
        for (id, whom, style, full, star) in &styles {
            let label = format!("{id} ({whom})");
            assert_eq!(fit.style_fits(style, *full, *star), !cut_lettered.contains(&label), "{label}");
        }
        assert!(!fit.fits(&control), "the control");
    }

    #[test]
    fn a_word_too_wide_for_its_line_is_cut_inside_in_a_few_tries() {
        let tries = std::cell::Cell::new(0);
        let width = |t: &str| {
            tries.set(tries.get() + 1);
            t.chars().count() as f32
        };
        let long = "x".repeat(1000);
        assert_eq!(cut(&long, 10.0, width), format!("{}…", "x".repeat(9)));
        // 1 for the whole text, about 11 halvings and one last check; the old scan from the end
        // took 992.
        assert!(tries.get() <= 20, "{} tries", tries.get());
        assert_eq!(cut("Supercalifragilistic word", 8.0, width), "Superca…");
        assert_eq!(cut("ab", 0.5, width), "…", "not even the dots fit");
        // Cut between characters, never inside one.
        assert_eq!(cut(&"é".repeat(20), 10.0, width), format!("{}…", "é".repeat(9)));
    }

    #[test]
    fn the_cards_the_card_lines_and_the_tracker_paint_at_any_scale_without_a_panic() {
        use augur_core::combo::{Progress, Track};
        let f = frames(Layout::Three);
        let card = |i: usize, grade, win_rate, note: &str| Card {
            frame: f[i],
            grade,
            win_rate,
            note: Some(note.into()),
            destiny: vec![],
        };
        let overlay = Overlay {
            client: CLIENT,
            cards: vec![
                card(0, Grade::Letter('S'), Some(54.2), "✦ Builds Bloodlust medic (2 of 3)"),
                card(1, Grade::FewGames, None, "✦ Durand shield (2 of 3)"),
                card(
                    2,
                    Grade::Letter('D'),
                    Some(46.1),
                    "Wants autos; you cast spells, and this note runs long",
                ),
            ],
            row: Some(geometry::Rect { x: f[0].x, w: f[2].x + f[2].w - f[0].x, ..f[0] }),
            under: vec![
                "Archmage loop: alternate Q and E".into(),
                "Keep Q at rank 1 · haste 85 / 220".into(),
            ],
            combo: Some(Combo {
                title: "Archmage loop".into(),
                star: true,
                track: Some(Track::Stat {
                    label: "haste".into(),
                    now: "85".into(),
                    target: "220".into(),
                    progress: Progress::of(85.0, 220.0),
                }),
                condition: Some("Keep Q at rank 1".into()),
                tip: None,
                items: vec![Item { id: 3118, name: "Malignance".into() }],
                rows: vec![],
                expanded: true,
                destiny: false,
                counts: vec![],
                leads: vec![],
                destiny_ids: vec![],
            }),
            bench: Vec::new(),
            look: augur_core::overlay::Look::default(),
            pick: None,
        };
        // The tracker waits while cards are up, so it's painted on its own as well.
        let tracker = Overlay { cards: vec![], ..overlay.clone() };
        // From half a pixel a point to four: nothing divides by zero or goes off to infinity.
        for ppp in [0.5, 1.0, 2.0, 4.0] {
            for scene in [&overlay, &tracker] {
                let shapes = painted(scene, ppp);
                assert!(shapes.len() > 20, "{ppp}: {} shapes", shapes.len());
                if scene.cards.is_empty() {
                    let title = texts(&shapes).iter().any(|t| t.galley.text().contains("Archmage loop"));
                    assert!(title, "{ppp}: the tracker is painted");
                }
                for shape in &shapes {
                    match shape {
                        Shape::Mesh(m) => assert!(m.vertices.iter().all(|v| v.pos.is_finite()), "{ppp}"),
                        Shape::Text(t) => assert!(t.pos.is_finite() && t.galley.size().is_finite(), "{ppp}"),
                        other => assert!(!other.visual_bounding_rect().any_nan(), "{ppp}: {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn a_scrim_with_no_height_draws_nothing() {
        // No real client gives one; upside down, flat or NaN, it's an empty mesh, not a panic.
        for (top, bottom) in [(100.0, 0.0), (50.0, 50.0), (0.0, f32::NAN)] {
            let mesh = scrim(Rect::from_min_max(pos2(0.0, top), pos2(50.0, bottom)), 8.0);
            assert!(mesh.is_empty(), "{top} to {bottom}");
        }
    }

    fn benched(client: geometry::Rect, labels: &[(usize, f32)]) -> Overlay {
        let slots = augur_core::bench::slots(client);
        let bench = labels.iter().map(|&(i, rate)| Label { slot: slots[i], rate }).collect();
        Overlay { client, bench, ..Overlay::default() }
    }

    #[test]
    fn a_bench_label_is_a_window_text_number_and_a_quiet_percent_centred_under_its_portrait() {
        let shapes = painted(&benched(CLIENT, &[(0, 52.6), (2, 50.0)]), 1.0);
        let labels = outlined(&shapes);
        assert_eq!(labels.len(), 2, "one text per label, nothing else");
        let slots = augur_core::bench::slots(CLIENT);
        for (o, (slot, text)) in labels.iter().zip([(slots[0], "52.6%"), (slots[2], "50.0%")]) {
            let g = &o.ink.galley;
            assert_eq!(g.text(), text);
            let colors: Vec<Color32> = g.job.sections.iter().map(|s| s.format.color).collect();
            assert_eq!(colors, vec![TEXT, QUIET], "{text}: the same on every label");
            assert_eq!(g.job.sections[0].format.font_id, fonts::strong(BENCH_TYPE));
            let mid = o.ink.pos.x + g.size().x / 2.0;
            assert!((mid - (slot.x as f32 + slot.w as f32 / 2.0)).abs() < 0.5, "{text}: centred");
            assert!((o.ink.pos.y - ((slot.y + slot.h) as f32 + LABEL_GAP)).abs() < 1e-3, "{text}: under it");
            assert_eq!(o.drop.override_text_color, Some(Color32::from_black_alpha(128)), "the sans drop");
            assert!((o.drop.pos.y - o.ink.pos.y - 2.0).abs() < 1e-3, "2 px down at 1080p");
            assert!(o.outlines.iter().all(|c| c.override_text_color == Some(OUTLINE)));
        }
        assert!(rects(&shapes).is_empty(), "no plate, frame or keyline");
        assert!(!shapes.iter().any(|s| matches!(s, Shape::Mesh(_))), "no scrim or shade");
    }

    #[test]
    fn a_small_client_s_bench_labels_keep_to_the_floor_and_150_percent_is_two_thirds_the_points() {
        let size = |shapes: &[Shape]| outlined(shapes)[0].ink.galley.job.sections[0].format.font_id.size;
        let small = geometry::Rect { x: 0, y: 0, w: 1280, h: 720 };
        assert!((size(&painted(&benched(small, &[(9, 52.6)]), 1.0)) - BENCH_FLOOR).abs() < 1e-4);
        assert!((size(&painted(&benched(CLIENT, &[(0, 52.6)]), 1.5)) - BENCH_TYPE / 1.5).abs() < 1e-4);
        // At 1024x576 the outline and drop keep their 1080p size: a 2 px drop, not 1.07 (or 1.5).
        let tiny = geometry::Rect { x: 0, y: 0, w: 1024, h: 576 };
        let shapes = painted(&benched(tiny, &[(0, 52.6)]), 1.0);
        let o = &outlined(&shapes)[0];
        assert!((o.ink.galley.job.sections[0].format.font_id.size - BENCH_FLOOR).abs() < 1e-4);
        assert!((o.drop.pos.y - o.ink.pos.y - 2.0).abs() < 1e-3, "{}", o.drop.pos.y - o.ink.pos.y);
        assert!(
            o.outlines.iter().all(|c| ((c.pos - o.ink.pos).length() - 1.0).abs() < 1e-3
                || ((c.pos - o.ink.pos).length() - 2f32.sqrt()).abs() < 1e-3),
            "1 px axial and diagonal"
        );
    }

    #[test]
    fn on_a_1024x576_client_ten_bench_labels_keep_clear_of_each_other() {
        let tiny = geometry::Rect { x: 0, y: 0, w: 1024, h: 576 };
        let all: Vec<(usize, f32)> = (0..10).map(|i| (i, 48.0 + i as f32)).collect();
        let shapes = painted(&benched(tiny, &all), 1.0);
        // Each label's whole ink: its drop, its outline and its text.
        let inks: Vec<Rect> = outlined(&shapes)
            .iter()
            .map(|o| {
                o.copies().map(|t| Shape::Text(t.clone()).visual_bounding_rect()).reduce(Rect::union).unwrap()
            })
            .collect();
        assert_eq!(inks.len(), 10);
        for pair in inks.windows(2) {
            let gap = pair[1].left() - pair[0].right();
            assert!(gap >= 4.0, "{gap:.1} px between neighbours: {pair:?}");
        }
        for (ink, slot) in inks.iter().zip(augur_core::bench::slots(tiny)) {
            let mid = slot.x as f32 + slot.w as f32 / 2.0;
            assert!((ink.center().x - mid).abs() < 1.0, "centred on its portrait: {ink:?}, {slot:?}");
        }
    }

    #[test]
    fn the_bench_labels_are_drawn_the_same_at_any_look() {
        use augur_core::{overlay::Look, settings::CardLook};
        // The bench's win rates aren't card notes: no look or size moves or sizes them.
        let o = benched(CLIENT, &[(0, 52.6), (2, 50.0), (9, 47.1)]);
        let look =
            Look { cards: 65, card_look: CardLook::Minimal, tracker: 145, tracker_at: Some((37, 300)) };
        for ppp in [1.0, 1.5] {
            assert_eq!(painted(&Overlay { look, ..o.clone() }, ppp), painted(&o, ppp), "at {ppp}");
        }
    }

    #[test]
    fn at_65_percent_the_card_marks_shrink_and_their_outlines_and_drops_don_t() {
        let mut o = rated(Grade::Letter('S'), 54.2, Some("Fits Back To Basics"));
        o.look.cards = 65;
        let shapes = painted(&o, 1.0);
        let s = Scale::new(1080, 1.0).sized(65);
        let m = place::card(o.cards[0].frame, s);
        let groups = outlined(&shapes);
        let (grade, rate, note) = (&groups[0], &groups[1], &groups[2]);
        assert_eq!(grade.ink.galley.job.sections[0].format.font_id, fonts::brush(s.text(GRADE_TYPE)));
        assert_eq!(rate.ink.galley.job.sections[0].format.font_id, fonts::strong(s.text(RATE_TYPE)));
        let format = &note.ink.galley.job.sections[0].format;
        assert_eq!(format.line_height, Some(s.row(NOTE_ROW, NOTE_TYPE)));
        assert!((format.font_id.size - 10.4).abs() < 1e-4, "16 px at 65 %: not floored");
        assert!((rate.ink.pos - m.rate).length() < 0.01 && (note.ink.pos - m.note.min).length() < 0.01);
        // The outlines and drops keep their size: the grade's drop 4 px, the sans's 2 px, its copies 1 px.
        assert!((grade.drop.pos - grade.ink.pos - vec2(0.0, 4.0)).length() < 1e-4);
        for g in [rate, note] {
            assert!((g.drop.pos - g.ink.pos - vec2(0.0, 2.0)).length() < 1e-4);
            assert!(g.outlines.iter().all(|c| (c.pos - g.ink.pos).abs().max_elem() == 1.0));
        }
        // The scrim keeps the card's width; only its top comes down.
        let Shape::Mesh(scrim) = &shapes[0] else { panic!("the scrim first") };
        let xs = scrim.vertices.iter().map(|v| v.pos.x);
        let (left, right) = (xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max));
        let today = place::card(o.cards[0].frame, Scale::new(1080, 1.0)).scrim;
        assert_eq!((left, right), (today.left(), today.right()));
        assert!((m.scrim.height() - (111.0 * 0.65 - 4.0)).abs() < 0.01, "{:?}", m.scrim);
    }

    /// `o` with the card notes in `card_look` at `cards` percent.
    fn looked(mut o: Overlay, card_look: CardLook, cards: u32) -> Overlay {
        o.look = augur_core::overlay::Look { cards, card_look, ..o.look };
        o
    }

    /// Where `t`'s first line sits on the screen: its top plus its baseline.
    fn base_of(t: &TextShape) -> f32 {
        t.pos.y + baseline(&t.galley)
    }

    fn font_size(t: &TextShape) -> f32 {
        t.galley.job.sections[0].format.font_id.size
    }

    #[test]
    fn clean_writes_the_letter_upright_in_the_sans_and_the_rate_after_the_widest_letter() {
        let m = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0));
        let cell = m.grade.x - GRADE_CELL.x / 2.0;
        let mut rate_xs = Vec::new();
        let mut widths = Vec::new();
        for (letter, color) in [('S', INK), ('A', INK), ('B', NEAR), ('C', LOW_TIER), ('D', LOW_TIER)] {
            let shapes =
                painted(&looked(rated(Grade::Letter(letter), 54.2, None), CardLook::Clean, 100), 1.0);
            let groups = outlined(&shapes);
            let (grade, rate) = (&groups[0], &groups[1]);
            assert_eq!(grade.ink.galley.text(), letter.to_string());
            assert_eq!(grade.ink.galley.job.sections[0].format.font_id, fonts::strong(CLEAN_TYPE));
            assert_eq!(
                (grade.ink.angle, grade.ink.override_text_color),
                (0.0, Some(color)),
                "{letter}: upright"
            );
            assert!((grade.ink.pos.x - cell).abs() < 0.01, "{letter}: at the grade cell's left");
            assert_eq!(
                grade.drop.override_text_color,
                Some(Color32::from_black_alpha(140)),
                "the grade's outline"
            );
            assert!((grade.drop.pos - grade.ink.pos - vec2(0.0, 4.0)).length() < 1e-4);
            assert!((base_of(grade.ink) - base_of(rate.ink)).abs() < 0.01, "{letter}: one baseline");
            assert!((rate.ink.pos.y - m.rate.y).abs() < 0.01, "the rate's own line box");
            assert!(rate.ink.pos.x >= grade.ink.pos.x + grade.ink.galley.size().x + CLEAN_GAP - 0.01);
            rate_xs.push(rate.ink.pos.x);
            widths.push(grade.ink.galley.size().x);
        }
        assert!(
            rate_xs.iter().all(|x| (x - rate_xs[0]).abs() < 0.01),
            "one place on every card: {rate_xs:?}"
        );
        // The widest of S A B C D ?: the "?" from a few-games card, which draws it in the same type.
        let few = painted(&looked(one_card(Grade::FewGames, None), CardLook::Clean, 100), 1.0);
        widths.push(outlined(&few)[0].ink.galley.size().x);
        let widest = widths.iter().copied().fold(0.0, f32::max);
        assert!(
            (rate_xs[0] - (cell + widest + CLEAN_GAP)).abs() < 0.01,
            "{} px after the widest letter: {} vs {}",
            CLEAN_GAP,
            rate_xs[0],
            cell + widest + CLEAN_GAP
        );
    }

    #[test]
    fn clean_draws_no_pen_stroke_and_few_games_is_a_faded_question_mark_in_the_letter_s_place() {
        let shapes = painted(&looked(rated(Grade::Letter('S'), 54.2, None), CardLook::Clean, 100), 1.0);
        assert_eq!(shapes.iter().filter(|s| matches!(s, Shape::Mesh(_))).count(), 1, "the scrim only");
        let few = painted(
            &looked(one_card(Grade::FewGames, Some("Fits Back To Basics")), CardLook::Clean, 100),
            1.0,
        );
        let lines = inked(&few);
        assert_eq!(
            lines.iter().map(|(t, c)| (t.as_str(), *c)).collect::<Vec<_>>()[..2],
            [("?", FADED), ("few games", FADED)]
        );
        assert!(lines.iter().all(|(t, _)| !t.contains('%')), "no number");
        let m = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0));
        let mark = outlined(&few)[0].ink;
        assert!(
            (mark.pos.x - (m.grade.x - GRADE_CELL.x / 2.0)).abs() < 0.01 && font_size(mark) == CLEAN_TYPE
        );
    }

    #[test]
    fn minimal_writes_the_rate_alone_at_the_grade_cell_on_the_rate_s_baseline() {
        let note = "Fits Back To Basics";
        let red = painted(&rated(Grade::Letter('B'), 50.1, Some(note)), 1.0);
        let shapes =
            painted(&looked(rated(Grade::Letter('B'), 50.1, Some(note)), CardLook::Minimal, 100), 1.0);
        assert_eq!(inked(&shapes), vec![("50.1%".into(), NEAR), (note.into(), QUIET)], "no letter");
        assert_eq!(
            shapes.iter().filter(|s| matches!(s, Shape::Mesh(_))).count(),
            1,
            "the scrim only: no stroke"
        );
        let groups = outlined(&shapes);
        let (rate, text) = (groups[0].ink, groups[1].ink);
        let format = &rate.galley.job.sections[0].format;
        assert_eq!((format.font_id.clone(), format.line_height), (fonts::strong(28.0), Some(32.0)));
        let m = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0));
        assert!((rate.pos.x - (m.grade.x - GRADE_CELL.x / 2.0)).abs() < 0.01);
        assert!(
            (base_of(rate) - base_of(outlined(&red)[1].ink)).abs() < 0.01,
            "on Red pen's rate's baseline"
        );
        let format = &text.galley.job.sections[0].format;
        assert_eq!(
            (format.font_id.clone(), format.line_height),
            (fonts::strong(14.0), Some(19.0)),
            "the note smaller"
        );
        assert!((text.pos - m.note.min).length() < 0.01);
    }

    #[test]
    fn minimal_marks_few_games_with_a_faded_question_mark_in_the_rate_s_place() {
        let few = looked(one_card(Grade::FewGames, Some("✦ Durand shield (2 of 3)")), CardLook::Minimal, 100);
        let shapes = painted(&few, 1.0);
        let lines = inked(&shapes);
        let shown: Vec<(&str, Color32)> = lines.iter().map(|(t, c)| (t.as_str(), *c)).collect();
        assert_eq!(shown, [("?", FADED), ("few games", FADED), ("Durand shield (2 of 3)", QUIET)]);
        let lettered = painted(&looked(rated(Grade::Letter('B'), 50.1, None), CardLook::Minimal, 100), 1.0);
        let (mark, rate) = (outlined(&shapes)[0].ink, outlined(&lettered)[0].ink);
        assert!(
            (mark.pos.x - rate.pos.x).abs() < 0.01 && (base_of(mark) - base_of(rate)).abs() < 0.01,
            "the rate's place"
        );
        assert_eq!(font_size(mark), font_size(rate));
        let m = place::card(frames(Layout::Three)[1], Scale::new(1080, 1.0));
        // "few games" right after the "?", on its baseline; the note in its box, after its ✦.
        let label = outlined(&shapes)[1].ink;
        assert!((label.pos.x - (mark.pos.x + mark.galley.size().x + CLEAN_GAP)).abs() < 0.01, "after the ?");
        assert!((base_of(label) - base_of(mark)).abs() < 0.01, "on the ?'s baseline");
        let note = outlined(&shapes)[2].ink;
        assert!(
            (note.pos - (m.note.min + vec2(NOTE_STAR + NOTE_STAR_GAP, 0.0))).length() < 0.01,
            "the note's line 1"
        );
        // A letter with no number (fewer games, or a pack from before win rates): the letter takes
        // the rate's place, so no card goes bare.
        let old = painted(&looked(one_card(Grade::Letter('A'), None), CardLook::Minimal, 100), 1.0);
        assert_eq!(inked(&old), vec![("A".into(), INK)]);
        assert!((outlined(&old)[0].ink.pos.x - mark.pos.x).abs() < 0.01);
    }

    #[test]
    fn every_card_gets_the_same_marks_in_the_same_places_in_every_look() {
        let f = frames(Layout::Three);
        let card = |i: usize, grade, win_rate| Card {
            frame: f[i],
            grade,
            win_rate,
            note: Some("✦ Unlocks Kamikaze".into()),
            destiny: vec![],
        };
        let o = Overlay {
            client: CLIENT,
            cards: vec![
                card(0, Grade::Letter('S'), Some(54.2)),
                card(1, Grade::FewGames, None),
                card(2, Grade::Letter('D'), Some(46.0)),
            ],
            ..Overlay::default()
        };
        for look in CardLook::ALL {
            for size in [65, 100] {
                let shapes = painted(&looked(o.clone(), look, size), 1.0);
                let s = Scale::new(1080, 1.0).sized(size);
                let groups = outlined(&shapes);
                // Each card: its mark in the rate's place (Red pen: the brush letter), more marks, its note last.
                let mut at = 0;
                for (i, c) in o.cards.iter().enumerate() {
                    let n = match (look, c.grade) {
                        (CardLook::Minimal, Grade::Letter(_)) => 2,
                        _ => 3,
                    };
                    let (first, note) = (groups[at].ink, groups[at + n - 1].ink);
                    at += n;
                    let m = place::card(f[i], s);
                    let into = |x: f32| x - f[i].x as f32;
                    match look {
                        CardLook::RedPen => {
                            let center = first.pos
                                + egui::emath::Rot2::from_angle(first.angle)
                                    * first.galley.rect.center().to_vec2();
                            assert!((center - m.grade).length() < 0.01, "{look:?} {size} card {i}");
                        }
                        _ => assert!(
                            (into(first.pos.x) - into(m.grade.x - s.len(GRADE_CELL.x / 2.0))).abs() < 0.01,
                            "{look:?} {size} card {i}"
                        ),
                    }
                    assert!(
                        (note.pos.x - (m.note.left() + s.len(NOTE_STAR + NOTE_STAR_GAP))).abs() < 0.01,
                        "{look:?} {size} card {i}: its note"
                    );
                }
                assert_eq!(at, groups.len(), "{look:?} {size}: nothing else");
                assert_eq!(star_fans(&shapes).len(), 9, "{look:?} {size}: a ✦ on every card");
            }
        }
    }

    #[test]
    fn the_sans_looks_set_the_lines_above_in_the_sans_at_sans_line() {
        let mut o = one_card(Grade::Letter('A'), None);
        o.under = vec!["Durand shield".into(), WIDEST_WHY.into()];
        for look in [CardLook::Clean, CardLook::Minimal] {
            for size in [65, 100] {
                let shapes = painted(&looked(o.clone(), look, size), 1.0);
                let groups = outlined(&shapes);
                let (one, two) = (&groups[groups.len() - 2], &groups[groups.len() - 1]);
                for (line, px) in [(one, SANS_LINE[0]), (two, SANS_LINE[1])] {
                    let format = &line.ink.galley.job.sections[0].format;
                    let s = Scale::new(1080, 1.0).sized(size);
                    assert_eq!(format.font_id, fonts::strong(s.text(px)), "{look:?} {size}");
                    assert_eq!(line.ink.override_text_color, Some(INK));
                    assert_eq!(
                        line.drop.override_text_color,
                        Some(Color32::from_black_alpha(128)),
                        "the sans outline"
                    );
                    assert!((line.drop.pos - line.ink.pos - vec2(0.0, 2.0)).length() < 1e-4);
                    assert!(
                        (line.ink.pos.x + line.ink.galley.size().x / 2.0 - 960.0).abs() < 0.01,
                        "centred"
                    );
                }
                assert_eq!(shown(&two.ink.galley), [WIDEST_WHY], "{look:?} {size}: the widest why whole");
            }
        }
        assert!((SANS_LINE[0] - SANS_LINE[1] * 26.0 / 24.0).abs() < 1e-4, "a step up, as Caveat's 26 to 24");
    }

    #[test]
    fn sans_line_is_the_largest_half_pixel_where_every_why_fits_the_row_with_8_percent_spare() {
        let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
            .expect("the shipped list loads");
        let mut whys: Vec<&str> =
            list.styles.iter().map(|s| s.why.as_str()).filter(|w| !w.is_empty()).collect();
        whys.push(WIDEST_WHY);
        let f = frames(Layout::Three);
        let row = geometry::Rect { w: f[2].x + f[2].w - f[0].x, ..f[0] };
        // The row less 8 %: the spare NOTE_SPARE keeps for Segoe UI Semibold, wider than egui's sans.
        let room = place::lines(row, 2, Scale::new(1080, 1.0)).width * 0.92;
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let (mut fits_at, mut fits_above, mut too_long) = (false, true, true);
        for frame in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                if frame == 1 {
                    let fits = |px: f32| {
                        let font = fonts::strong(px);
                        let w = measure(ui.painter(), &font);
                        whys.iter().all(|why| w(why) <= room)
                    };
                    (fits_at, fits_above) = (fits(SANS_LINE[1]), fits(SANS_LINE[1] + 0.5));
                    let font = fonts::strong(SANS_LINE[1]);
                    too_long = measure(ui.painter(), &font)(TOO_LONG_WHY) > room;
                }
            });
            out.textures_delta.clear();
        }
        assert!(fits_at, "every why fits at {} px with 8 % spare", SANS_LINE[1]);
        assert!(!fits_above, "and not half a pixel up: {} is the largest", SANS_LINE[1]);
        assert!(too_long, "a why a few words longer doesn't: the check is seen to fail");
        assert_eq!(SANS_LINE[1] * 2.0, (SANS_LINE[1] * 2.0).round(), "a half pixel");
    }

    #[test]
    fn an_offered_archmage_loop_shows_whole_with_its_target_on_a_letter_and_by_name_on_few_games() {
        let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
            .expect("the shipped list loads");
        let archmage = list.style("archmage-loop").expect("the loop");
        // The widest number a card can say: the largest row target, or the fallback.
        let widest =
            archmage.targets.values().map(|t| t.value).fold(augur_core::goals::LOOP_FALLBACK, f64::max);
        let note = notes::Note::Unlocks {
            style: archmage.name.clone(),
            star: false,
            target: Some(("haste".into(), widest)),
        };
        assert_eq!(note.narrow_text(), archmage.name, "the name alone");
        let (text, ctx) = (note.text(), Context::default());
        fonts::install(&ctx, UiFaces::default());
        let mut checked = 0;
        // The few-games card's note, where it's cut: each height, look and size.
        let mut few_cut: Vec<String> = Vec::new();
        for (w, h) in [(1920, 1080), (1024, 576)] {
            let client = geometry::Rect { x: 0, y: 0, w, h };
            let frame = card_frames(client, Layout::Three)[1];
            for pass in 0..2 {
                let mut out = ctx.run_ui(RawInput::default(), |ui| {
                    for look in CardLook::ALL.into_iter().filter(|_| pass == 1) {
                        for size in (65..=100).step_by(5) {
                            let s = Scale::new(h, 1.0).sized(size);
                            let (font, _) = note_type(look, s);
                            let m = measure(ui.painter(), &font);
                            // With 8 % kept free: Windows draws the notes a little wider.
                            let width = place::card(frame, s).note.width() * 0.92;
                            let (_, shown) = lettered_note(&text, width, s, &m);
                            assert!(!shown.contains('…'), "{h}p {} {size} %: {shown:?}", look.key());
                            let few = lettered_note(&note.narrow_text(), width, s, &m).1;
                            if few.contains('…') {
                                few_cut.push(format!("{h}p {} {size} %: {few:?}", look.key()));
                            }
                            checked += 1;
                        }
                    }
                });
                out.textures_delta.clear();
            }
        }
        assert_eq!(checked, 2 * CardLook::ALL.len() * 8);
        assert!(few_cut.is_empty(), "few games, cut in {} of {checked}: {few_cut:#?}", few_cut.len());
        // The check is seen to fail: the note is cut in half the box, its few-games form (the name
        // alone, which half the box holds on two rows) in a quarter.
        let s = Scale::new(1080, 1.0);
        let mut cut_in = (false, false);
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let (font, _) = note_type(CardLook::ALL[0], s);
            let width = place::card(frames(Layout::Three)[1], s).note.width();
            let cut = |note: &str, k: f32| {
                lettered_note(note, width * k, s, measure(ui.painter(), &font)).1.contains('…')
            };
            cut_in = (cut(&text, 0.5), cut(&note.narrow_text(), 0.25));
        });
        out.textures_delta.clear();
        assert_eq!(cut_in, (true, true), "{text:?} in half the box, its few-games form in a quarter");
    }

    #[test]
    fn every_look_at_every_size_shows_whole_every_note_red_pen_shows_whole_at_100() {
        let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
            .expect("the shipped list loads");
        // Every note a style gives, on a lettered card and on a few-games card.
        let mut notes: Vec<(Grade, String)> = Vec::new();
        let names = list.styles.iter().map(|s| (s.name.clone(), s.full, s.fun)).chain([
            (WIDEST_STYLE.0.into(), WIDEST_STYLE.1, true),
            ("Ultimate Awakening chain".into(), 3, false),
        ]);
        for (name, full, star) in names {
            let unlocks = notes::Note::Unlocks { style: name.clone(), star, target: None };
            let builds = |n| notes::Note::Builds { style: name.clone(), n, full, star };
            for note in std::iter::once(unlocks).chain((2..=full + 1).map(builds)) {
                notes.push((Grade::Letter('B'), note.text()));
                notes.push((Grade::FewGames, note.narrow_text()));
            }
        }
        let frame = frames(Layout::Three)[1];
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        // The notes cut in `look` at `size`, laid out as `paint_card` lays them out.
        let mut cut_at = BTreeMap::new();
        for pass in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                for look in CardLook::ALL.into_iter().filter(|_| pass == 1) {
                    for size in (65..=100).step_by(5) {
                        let s = Scale::new(1080, 1.0).sized(size);
                        let (font, _) = note_type(look, s);
                        let (width, measure) =
                            (place::card(frame, s).note.width(), measure(ui.painter(), &font));
                        let cut: Vec<&str> = notes
                            .iter()
                            .filter(|(_, note)| {
                                let shown = lettered_note(note, width, s, &measure).1;
                                shown.contains('…')
                            })
                            .map(|(_, note)| note.as_str())
                            .collect();
                        cut_at.insert((look.key(), size), cut);
                    }
                }
            });
            out.textures_delta.clear();
        }
        let today = cut_at[&("red-pen", 100)].clone();
        assert!(!today.is_empty(), "the long chain name is cut: the check is seen to work");
        for ((look, size), cut) in &cut_at {
            let more: Vec<&&str> = cut.iter().filter(|n| !today.contains(n)).collect();
            assert!(more.is_empty(), "{look} at {size} %: cut where Red pen at 100 % isn't: {more:?}");
        }
        // The painter draws what's measured here: a lettered and a few-games note, each look at 65 %.
        let o = Overlay {
            client: CLIENT,
            cards: vec![
                Card {
                    frame,
                    grade: Grade::Letter('B'),
                    win_rate: Some(50.1),
                    note: Some("Builds Ultimate Awakening chain (2 of 3)".into()),
                    destiny: vec![],
                },
                Card {
                    frame,
                    grade: Grade::FewGames,
                    win_rate: None,
                    note: Some("✦ Walking statue (2 of 3)".into()),
                    destiny: vec![],
                },
            ],
            ..Overlay::default()
        };
        for look in CardLook::ALL {
            let shapes = painted(&looked(o.clone(), look, 65), 1.0);
            let groups = outlined(&shapes);
            let n = if look == CardLook::Minimal { 2 } else { 3 };
            let (lettered, few) = (groups[n - 1].ink.galley.text(), groups[n + 2].ink.galley.text());
            let s = Scale::new(1080, 1.0).sized(65);
            let (font, _) = note_type(look, s);
            let width = place::card(frame, s).note.width();
            let mut want = (String::new(), String::new());
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                let measure = measure(ui.painter(), &font);
                want = (
                    lettered_note(o.cards[0].note.as_deref().unwrap(), width, s, &measure).1,
                    lettered_note("✦ Walking statue (2 of 3)", width, s, &measure).1,
                );
            });
            out.textures_delta.clear();
            assert_eq!((lettered, few), (want.0.as_str(), want.1.as_str()), "{look:?}");
        }
    }

    /// Every note a shipped style gives, as (lettered text, few-games text, its count if any).
    fn every_style_note() -> Vec<(String, String, Option<String>)> {
        let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
            .expect("the shipped list loads");
        let mut all = Vec::new();
        for st in &list.styles {
            let unlocks = notes::Note::Unlocks { style: st.name.clone(), star: st.fun, target: None };
            let builds = |n| notes::Note::Builds { style: st.name.clone(), n, full: st.full, star: st.fun };
            for note in std::iter::once(unlocks).chain((2..=st.full + 1).map(builds)) {
                let count = match note {
                    notes::Note::Builds { n, full, .. } if n <= full => Some(format!(" ({n} of {full})")),
                    _ => None,
                };
                all.push((note.text(), note.narrow_text(), count));
            }
        }
        all
    }

    #[test]
    fn on_windows_every_note_keeps_its_count_and_few_games_fits_where_lettered_does() {
        let notes = every_style_note();
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let (mut checked, mut problems) = (0, Vec::new());
        // A first pass loads the fonts; then one pass per point, so egui's galley cache only ever
        // holds one point's layouts.
        ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
        for (w, h) in [(1920, 1080), (1024, 576)] {
            let frame = card_frames(geometry::Rect { x: 0, y: 0, w, h }, Layout::Three)[1];
            for look in CardLook::ALL {
                for size in (65..=100).step_by(5) {
                    let mut out = ctx.run_ui(RawInput::default(), |ui| {
                        let s = Scale::new(h, 1.0).sized(size);
                        let (font, _) = note_type(look, s);
                        let m = measure(ui.painter(), &font);
                        // With 8 % kept free: Windows draws the notes a little wider.
                        let width = place::card(frame, s).note.width() * 0.92;
                        let at = format!("{h}p {} {size} %", look.key());
                        for (lettered, few, count) in &notes {
                            let shown_l = lettered_note(lettered, width, s, &m).1;
                            let shown_f = lettered_note(few, width, s, &m).1;
                            for (text, shown) in [(lettered, &shown_l), (few, &shown_f)] {
                                let flat = shown.replace('\n', " ");
                                let Some(count) = count.as_ref().filter(|_| flat.contains('…')) else {
                                    continue;
                                };
                                // Kept whole on one row, after a name cut at a word.
                                let head = flat.strip_suffix(&format!("…{count}"));
                                let at_word =
                                    head.is_some_and(|h| split_star(text).0.starts_with(&format!("{h} ")));
                                let one_row =
                                    shown.lines().last().is_some_and(|l| l.ends_with(count.trim_start()));
                                if !(at_word && one_row) {
                                    problems.push(format!("{at}: {text:?} shows {shown:?}"));
                                }
                            }
                            if !shown_l.contains('…') && shown_f.contains('…') {
                                problems.push(format!("{at}: few games cuts {few:?} ({shown_f:?})"));
                            }
                            checked += 1;
                        }
                    });
                    out.textures_delta.clear();
                }
            }
        }
        assert_eq!(checked, 2 * CardLook::ALL.len() * 8 * notes.len());
        let first = &problems[..problems.len().min(12)];
        assert!(problems.is_empty(), "{} problems: {first:#?}", problems.len());
    }

    #[test]
    fn no_text_is_under_10_px_at_1080p_in_any_look_at_any_size() {
        let f = frames(Layout::Three);
        let card = |i: usize, grade, win_rate, note: &str| Card {
            frame: f[i],
            grade,
            win_rate,
            note: Some(note.into()),
            destiny: vec![],
        };
        let cards = Overlay {
            client: CLIENT,
            cards: vec![
                card(0, Grade::Letter('S'), Some(54.2), "✦ Builds Bloodlust medic (2 of 3)"),
                card(1, Grade::FewGames, None, "✦ Durand shield (2 of 3)"),
                card(2, Grade::Letter('D'), None, "Wants autos; you cast spells"),
            ],
            row: Some(geometry::Rect { x: f[0].x, w: f[2].x + f[2].w - f[0].x, ..f[0] }),
            under: vec!["Durand shield".into(), WIDEST_WHY.into()],
            ..Overlay::default()
        };
        let mut smallest = f32::MAX;
        for look in CardLook::ALL {
            for size in (65..=100).step_by(5) {
                for t in texts(&painted(&looked(cards.clone(), look, size), 1.0)) {
                    smallest = smallest.min(
                        t.galley.job.sections.iter().map(|s| s.format.font_id.size).fold(f32::MAX, f32::min),
                    );
                }
            }
        }
        assert_eq!(smallest, 10.0, "Minimal's note at 65 %, floored");
    }

    #[test]
    fn where_the_block_fits_it_stands_in_for_the_lines_above_the_cards_and_else_they_are_today_s() {
        use augur_core::combo::{ChainCount, Progress, Track};
        use augur_core::overlay::{Look, PickBlock, PickWhy};
        let f = frames(Layout::Three);
        let cards = Overlay {
            client: CLIENT,
            cards: (0..3)
                .map(|i| Card {
                    frame: f[i],
                    grade: Grade::Letter('B'),
                    win_rate: Some(50.1),
                    note: None,
                    destiny: vec![],
                })
                .collect(),
            row: Some(geometry::Rect { x: f[0].x, w: f[2].x + f[2].w - f[0].x, ..f[0] }),
            under: vec!["Archmage loop: alternate Q and E".into(), "haste 85 / 220".into()],
            ..Overlay::default()
        };
        let at =
            place::pick_fits(CLIENT, Layout::Three, &Look::default(), Scale::new(1080, 1.0)).expect("fits");
        let combo = tracker(false, &[(4629, "Cosmic Drive")]).combo.map(|c| Combo {
            track: Some(Track::Stat {
                label: "haste".into(),
                now: "85".into(),
                target: "220".into(),
                progress: Progress::Far,
            }),
            ..c
        });
        let block = PickBlock {
            at,
            combo,
            count: Some(ChainCount { picked: 1, full: 3 }),
            plan: Some("Alternate your two loop spells".into()),
            maxed: None,
            cooldowns: vec![],
            fresh: true,
            why: Some(PickWhy { named: None, text: "Every refund lands on the loop".into() }),
        };
        // The block: the card marks, then the block as it paints alone, and nothing above the cards.
        let with = painted(&Overlay { pick: Some(block.clone()), ..cards.clone() }, 1.0);
        let marks = painted(&Overlay { under: vec![], row: None, ..cards.clone() }, 1.0);
        let alone = painted(&Overlay { client: CLIENT, pick: Some(block), ..Overlay::default() }, 1.0);
        assert!(!alone.is_empty());
        // A text by what it says and where (its glyphs sit elsewhere in the font atlas once the
        // cards' are in it), every other shape as it is.
        let sketch = |shapes: &[Shape]| -> Vec<String> {
            let one = |s: &Shape| match s {
                Shape::Text(t) => {
                    format!("{:?} {:?} {} {:?}", t.galley.job, t.pos, t.angle, t.override_text_color)
                }
                other => format!("{other:?}"),
            };
            shapes.iter().map(one).collect()
        };
        assert_eq!(sketch(&with), sketch(&[marks.clone(), alone].concat()), "the marks, then the block");
        let hand = fonts::hand(1.0).family;
        assert!(
            texts(&with).iter().all(|t| t.galley.job.sections[0].format.font_id.family != hand),
            "no line above"
        );
        // Without it, today's lines above the cards, three cards or four, the why on line 2.
        let lines = painted(&cards, 1.0);
        assert!(lines.len() > marks.len() && lines[..marks.len()] == marks[..]);
        let four = frames(Layout::Four);
        let o = Overlay {
            cards: (0..4)
                .map(|i| Card {
                    frame: four[i],
                    grade: Grade::Letter('B'),
                    win_rate: None,
                    note: None,
                    destiny: vec![],
                })
                .collect(),
            row: Some(geometry::Rect { x: four[0].x, w: four[3].x + four[3].w - four[0].x, ..four[0] }),
            under: vec!["Archmage loop: alternate Q and E".into(), "Every refund lands on the loop".into()],
            ..cards.clone()
        };
        let shown: Vec<String> = inked(&painted(&o, 1.0)).into_iter().map(|(t, _)| t).collect();
        assert_eq!(
            shown[shown.len() - 2..],
            ["Archmage loop: alternate Q and E", "Every refund lands on the loop"]
        );
    }

    #[test]
    fn the_sample_is_the_overlay_without_the_lines_shade() {
        let mut o = rated(Grade::Letter('A'), 52.6, Some("✦ Builds Durand shield (2 of 3)"));
        o.under = vec!["Durand shield".into()];
        for look in CardLook::ALL {
            let o = looked(o.clone(), look, 80);
            let mut full = painted(&o, 1.0);
            let sample = painted_by(&o, 1.0, &mut icons(), paint_sample);
            // The lines' shade: the 3 × 3 mesh, darkest in its middle.
            let at = full.iter().position(
                |s| matches!(s, Shape::Mesh(m) if m.vertices.len() == 9 && m.vertices[4].color.a() == 140),
            );
            let _shade = full.remove(at.expect("paint shades the lines"));
            assert_eq!(full, sample, "{look:?}: the same shapes, less the shade");
        }
    }

    /// Weapon of Destiny's candidates: Cosmic Drive at 52.9 % and Malignance at `second`'s rate.
    fn destinies(second: Option<u16>) -> Vec<DestinyChoice> {
        let choice = |id, name: &str, rate| DestinyChoice { item: Item { id, name: name.into() }, rate };
        vec![choice(4629, "Cosmic Drive", Some(5290)), choice(3118, "Malignance", second)]
    }

    /// Weapon of Destiny's card on `client` at `layout`'s second frame: `grade`, `win_rate`, its auto
    /// line and `destiny`.
    fn destiny_card(
        client: geometry::Rect,
        layout: Layout,
        grade: Grade,
        win_rate: Option<f32>,
        destiny: Vec<DestinyChoice>,
    ) -> Overlay {
        let frame = card_frames(client, layout)[1];
        let note = Some("First item: Cosmic Drive".to_string());
        Overlay { client, cards: vec![Card { frame, grade, win_rate, note, destiny }], ..Overlay::default() }
    }

    /// What `paint` adds for `overlay` on a screen its client's size, at `ppp` pixels per point.
    fn painted_on(overlay: &Overlay, ppp: f32, icons: &mut ItemIcons) -> Vec<Shape> {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let size = vec2(overlay.client.w as f32, overlay.client.h as f32);
        let mut input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size / ppp)), ..Default::default() };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| paint(ui.painter(), overlay, icons));
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        shapes
    }

    fn pictures(shapes: &[Shape]) -> Vec<&RectShape> {
        rects(shapes).into_iter().filter(|r| r.brush.is_some()).collect()
    }

    /// The ink copy of the galley showing `text` (by its first row): drawn after its drop and outline.
    fn galley_of<'a>(shapes: &'a [Shape], text: &str) -> Option<&'a TextShape> {
        texts(shapes).into_iter().rfind(|t| shown(&t.galley).first().is_some_and(|r| r == text))
    }

    const LOOKS: [CardLook; 3] = [CardLook::RedPen, CardLook::Clean, CardLook::Minimal];
    const SCREENS: [geometry::Rect; 2] = [CLIENT, geometry::Rect { x: 0, y: 0, w: 2560, h: 1440 }];

    #[test]
    fn weapon_of_destiny_s_note_is_each_candidate_s_icon_then_its_rate_on_one_row() {
        for (look, client, ppp, layout) in LOOKS.into_iter().flat_map(|look| {
            SCREENS.into_iter().flat_map(move |c| {
                [1.0, 1.5]
                    .into_iter()
                    .flat_map(move |p| [Layout::Three, Layout::Four].map(move |l| (look, c, p, l)))
            })
        }) {
            for cards in (CARD_SIZES.0..=CARD_SIZES.1).step_by(STEP as usize) {
                // A lettered card with its rate, one with a letter but no number, and one from few
                // games, on the note's first row as the others.
                let grades =
                    [(Grade::Letter('S'), Some(54.2)), (Grade::Letter('S'), None), (Grade::FewGames, None)];
                for (grade, win_rate) in grades {
                    let o = looked(
                        destiny_card(client, layout, grade, win_rate, destinies(Some(5140))),
                        look,
                        cards,
                    );
                    let at =
                        format!("{look:?} {}p {ppp} {layout:?} {cards} % {grade:?} {win_rate:?}", client.h);
                    let shapes = painted_on(&o, ppp, &mut icons());
                    let s = Scale::new(client.h, ppp).sized(cards);
                    let m = place::card(o.cards[0].frame, s);
                    let (_, row) = note_type(look, s);
                    let top = m.note.top();
                    let pics = pictures(&shapes);
                    assert_eq!(pics.len(), 2, "{at}");
                    let (one, two) = (pics[0].rect, pics[1].rect);
                    let side = row - s.len(1.0);
                    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
                    assert!(
                        near(one.width(), side) && near(one.height(), side) && near(two.width(), side),
                        "{at}: {one:?}"
                    );
                    assert!(
                        near(one.left(), m.note.left()) && near(one.top(), top + s.len(0.5)),
                        "{at}: {one:?} in {:?}",
                        m.note
                    );
                    assert!(near(two.top(), one.top()), "{at}: one row");
                    let first = galley_of(&shapes, "52.9%").unwrap_or_else(|| panic!("{at}: no 52.9%"));
                    let second = galley_of(&shapes, "51.4%").unwrap_or_else(|| panic!("{at}: no 51.4%"));
                    for (rate, pic) in [(first, one), (second, two)] {
                        assert!(
                            near(rate.pos.x, pic.right() + s.len(4.0)) && near(rate.pos.y, top),
                            "{at}: {:?}",
                            rate.pos
                        );
                        assert_eq!(rate.galley.job.sections[0].format.color, QUIET, "{at}");
                    }
                    assert!(
                        near(two.left(), first.pos.x + first.galley.size().x + s.len(16.0)),
                        "{at}: {two:?}"
                    );
                    assert!(
                        texts(&shapes).iter().all(|t| !shown(&t.galley).concat().contains("First item")),
                        "{at}: the text gives way"
                    );
                    let end = second.pos.x + second.galley.size().x;
                    assert!(
                        end - m.note.left() <= m.note.width() * 0.92,
                        "{at}: {} of {}",
                        end - m.note.left(),
                        m.note.width()
                    );
                    // Each rate's line is `row` tall, as the note's own lines are; its galley's box
                    // rounds up to whole pixels.
                    let line = |t: &TextShape| Rect::from_min_size(t.pos, vec2(t.galley.size().x, row));
                    for r in [one, two, line(first), line(second)] {
                        assert!(m.note.expand(0.01).contains_rect(r), "{at}: {r:?} outside {:?}", m.note);
                    }
                }
            }
        }
    }

    #[test]
    fn one_candidate_is_one_icon_and_a_candidate_with_no_rate_is_its_icon_alone() {
        let s = Scale::new(1080, 1.0);
        let one = destiny_card(
            CLIENT,
            Layout::Three,
            Grade::Letter('S'),
            Some(54.2),
            destinies(None)[..1].to_vec(),
        );
        let shapes = painted_on(&one, 1.0, &mut icons());
        assert_eq!(pictures(&shapes).len(), 1);
        assert!(galley_of(&shapes, "52.9%").is_some());
        let no_rate = destiny_card(CLIENT, Layout::Three, Grade::Letter('S'), Some(54.2), destinies(None));
        let shapes = painted_on(&no_rate, 1.0, &mut icons());
        assert_eq!(pictures(&shapes).len(), 2);
        let after = pictures(&shapes)[1].rect.right() + s.len(4.0);
        assert!(texts(&shapes).iter().all(|t| (t.pos.x - after).abs() > 0.5), "no rate after Malignance");
        // A card with the pick alone and no rate for it: its icon, then nothing. Such a card has no
        // note (it isn't a first item).
        let mut pick_alone = destiny_card(
            CLIENT,
            Layout::Three,
            Grade::Letter('S'),
            Some(54.2),
            destinies(None)[1..].to_vec(),
        );
        pick_alone.cards[0].note = None;
        let shapes = painted_on(&pick_alone, 1.0, &mut icons());
        assert_eq!(pictures(&shapes).len(), 1);
        let after = pictures(&shapes)[0].rect.right() + s.len(4.0);
        assert!(texts(&shapes).iter().all(|t| (t.pos.x - after).abs() > 0.5), "no rate after the pick");
        assert!(galley_of(&shapes, "0.0%").is_none(), "never 0 %");
        let mut first_bare = destinies(Some(5140));
        first_bare[0].rate = None;
        let shapes = painted_on(
            &destiny_card(CLIENT, Layout::Three, Grade::Letter('S'), Some(54.2), first_bare),
            1.0,
            &mut icons(),
        );
        let pics = pictures(&shapes);
        assert!(
            (pics[1].rect.left() - (pics[0].rect.right() + s.len(4.0 + 16.0))).abs() < 0.01,
            "{:?}",
            pics[1].rect
        );
        assert!(galley_of(&shapes, "51.4%").is_some());
    }

    #[test]
    fn a_few_games_weapon_of_destiny_card_has_its_icons_on_row_1_as_a_lettered_one() {
        let o = destiny_card(CLIENT, Layout::Three, Grade::FewGames, None, destinies(Some(5140)));
        let shapes = painted_on(&o, 1.0, &mut icons());
        let s = Scale::new(1080, 1.0);
        let m = place::card(o.cards[0].frame, s);
        let lettered =
            destiny_card(CLIENT, Layout::Three, Grade::Letter('S'), Some(54.2), destinies(Some(5140)));
        let lettered = painted_on(&lettered, 1.0, &mut icons());
        let rate = galley_of(&lettered, "54.2%").expect("the rate");
        let few = galley_of(&shapes, "few games").expect("few games");
        assert!(
            (few.pos.x - m.rate.x).abs() < 0.01 && (base_of(few) - base_of(rate)).abs() < 0.01,
            "the rate's place"
        );
        let pics = pictures(&shapes);
        assert_eq!(pics.len(), 2);
        assert!((pics[0].rect.top() - (m.note.top() + s.len(0.5))).abs() < 0.01, "{:?}", pics[0].rect);
        assert!((galley_of(&shapes, "52.9%").unwrap().pos.y - m.note.top()).abs() < 0.01);
    }

    #[test]
    fn without_every_icon_the_weapon_of_destiny_card_shows_its_note_as_today() {
        for grade in [Grade::Letter('S'), Grade::FewGames] {
            let today = painted_on(
                &destiny_card(CLIENT, Layout::Three, grade, Some(54.2), vec![]),
                1.0,
                &mut icons(),
            );
            let mut some = ItemIcons::new(Icons { version: 1, png: BTreeMap::from([(4629, png(48))]) });
            let o = destiny_card(CLIENT, Layout::Three, grade, Some(54.2), destinies(Some(5140)));
            assert_eq!(painted_on(&o, 1.0, &mut some), today, "{grade:?}: Malignance's icon missing");
            assert!(
                today
                    .iter()
                    .any(|s| matches!(s, Shape::Text(t) if shown(&t.galley).concat().contains("First item")))
            );
        }
    }
}
