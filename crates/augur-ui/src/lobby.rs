//! The lobby panel: in champion select, the summoner spells that do best on your champion, in the
//! spells window beside the League client: a column, or a one-row strip when there's no room
//! beside it. It paints its own dark ground, so it reads on a see-through window. A pair under the
//! pointer lights up and a pressed one is pushed in ("Setting…"); after a click its row is tinted
//! and a drawn ✓ "Set" or ✕ "Couldn't set" follows its names for a moment. The pair you hold now
//! gets a quiet ✓ at its line's end. What it draws never changes size for those states or for the
//! pair you hold, so the window never moves for them.

use crate::fonts;
use crate::overlay::ItemIcons;
use crate::theme::{BG, BUTTON_TEXT, FAILED_GROUND, INK, ROW_HOVER, ROW_PRESSED, SET, SET_GROUND, SUB, TEXT};
use augur_core::lobby::{LobbySpells, SpellPair};
use augur_core::pack::percent;
use egui::epaint::RectShape;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Color32, Context, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke, TextureId, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;

/// The panel's width, in points.
pub const WIDTH: f32 = 280.0;
/// Space around the content, in points.
const PAD: f32 = 12.0;
/// The "Best spells · <champion>" line.
const HEADER: f32 = 26.0;
/// One spell pair: two icons and their names.
const ROW: f32 = 32.0;
/// The ground's corners.
const CORNER: f32 = 8.0;
/// A spell icon's side and its corners.
const ICON: f32 = 24.0;
const ICON_CORNER: f32 = 4.0;
/// Between a pair's two icons, and from the second icon to the names.
const ICON_GAP: f32 = 4.0;
const TEXT_GAP: f32 = 10.0;
/// How far a pair's click area, and the ground it gets under the pointer, reach past its icons
/// and text, left and right.
const BLEED: f32 = 6.0;
/// That ground's corners: the main window's buttons'.
const ROW_CORNER: f32 = 6.0;
/// A pair's two icons and the gap before its names.
const ICONS: f32 = 2.0 * ICON + ICON_GAP + TEXT_GAP;

/// The room every pair's line keeps free at its end for the ✓ on the pair you hold, so the
/// window's size never depends on which pair that is.
const MARK_ROOM: f32 = 17.0;
/// A drawn ✓ or ✕: its square's side and its stroke; the gap after the names and before its word.
const GLYPH: f32 = 11.0;
const GLYPH_STROKE: f32 = 2.2;
const GLYPH_BEFORE: f32 = 6.0;
const GLYPH_AFTER: f32 = 4.0;

/// A mark drawn as strokes, not a font's glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Glyph {
    Check,
    Cross,
}

/// What follows a pair's names.
enum Tail {
    /// Words in a color, with their leading space: the rate, "few games", "Setting…".
    Words(String, Color32),
    /// A drawn mark, then a word, in one color: ✓ "Set", ✕ "Couldn't set".
    Mark(Glyph, &'static str, Color32),
}

/// How the spells window lays the pairs out: the column beside the client, or one row (a strip)
/// above, below or over its corner when there's no room beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Panel,
    Strip,
}

/// How a pair's row looks: at rest, under the pointer, pressed (the pointer down on it, or its
/// spells being set), then "Set" or "Couldn't set" for a moment after a click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowState {
    #[default]
    Rest,
    Hover,
    Pressed,
    Set,
    Failed,
}

/// The strip's full height, in points: 8 above and below a 24 px icon row.
pub const STRIP_HEIGHT: f32 = 40.0;

/// The size `paint` needs for `spells` in the panel, in points: give it at least this much.
pub fn panel_size(spells: &LobbySpells) -> Vec2 {
    vec2(WIDTH, 2.0 * PAD + HEADER + ROW * spells.pairs.len() as f32)
}

/// In the strip: between two pairs' cells; how far a cell's ground sits inside the strip's top and
/// bottom; the most a pair's names take before they're cut, so the strip stays bounded.
const CELL_GAP: f32 = 20.0;
const STRIP_INSET: f32 = 4.0;
const NAMES_MAX: f32 = 140.0;

/// The size `paint` needs for `spells` laid out as `layout`, in points. The strip's width depends
/// on the fonts: call it during a pass.
pub fn size(ctx: &Context, spells: &LobbySpells, layout: Layout) -> Vec2 {
    match layout {
        Layout::Panel => panel_size(spells),
        Layout::Strip => vec2(strip_width(&strip_texts(ctx, spells)), STRIP_HEIGHT),
    }
}

/// The strip's width for cells of `texts` (`strip_texts`): its pads, each cell's icons and text,
/// and the gaps between the cells.
fn strip_width(texts: &[f32]) -> f32 {
    let cells: f32 = texts.iter().map(|text| ICONS + text).sum();
    2.0 * PAD + cells + CELL_GAP * texts.len().saturating_sub(1) as f32
}

/// Each pair's text width in the strip: its names (at most `NAMES_MAX`) and its rate, or its
/// "Couldn't set" tail if that is wider, so no tail is ever cut; and the room kept for your pair's
/// ✓. It never depends on the states.
fn strip_texts(ctx: &Context, spells: &LobbySpells) -> Vec<f32> {
    spells
        .pairs
        .iter()
        .map(|pair| {
            let names = fit(ctx, &names(pair), TEXT, NAMES_MAX).size().x;
            let beside = names + tail_width(ctx, &tail(pair, RowState::Rest));
            beside.max(tail_width(ctx, &tail(pair, RowState::Failed))) + MARK_ROOM
        })
        .collect()
}

/// Draw `spells` as `layout` from the top-left of `ui.max_rect()`, each pair's row as its state in
/// `states` says (a missing one is at rest). Each pair's row rect, in order, in the `Ui`'s points:
/// what a click hits.
pub fn paint(
    ui: &mut Ui,
    spells: &LobbySpells,
    layout: Layout,
    states: &[RowState],
    icons: &mut ItemIcons,
) -> Vec<Rect> {
    match layout {
        Layout::Panel => paint_column(ui, spells, states, icons),
        Layout::Strip => paint_strip(ui, spells, states, icons),
    }
}

/// Row `i`'s state in `states`: a missing one is at rest.
fn state_at(states: &[RowState], i: usize) -> RowState {
    states.get(i).copied().unwrap_or_default()
}

/// Draw `spells` as one row from the top-left of `ui.max_rect()`, inside `size(.., Strip)`: the
/// ground, then a cell per pair in its state, its two icons (a missing one leaves its place),
/// its names and its tail, and a quiet ✓ at the end of the pair you hold. Each cell's rect, the
/// strip's whole height, in order.
fn paint_strip(ui: &Ui, spells: &LobbySpells, states: &[RowState], icons: &mut ItemIcons) -> Vec<Rect> {
    let (area, painter, ctx) = (ui.max_rect(), ui.painter(), ui.ctx());
    let texts = strip_texts(ctx, spells);
    painter.rect_filled(Rect::from_min_size(area.min, vec2(strip_width(&texts), STRIP_HEIGHT)), CORNER, BG);
    let middle = area.top() + STRIP_HEIGHT / 2.0;
    let mut left = area.left() + PAD;
    let mut cells = Vec::with_capacity(spells.pairs.len());
    for (i, (pair, text)) in spells.pairs.iter().zip(texts).enumerate() {
        let state = state_at(states, i);
        let cell = Rect::from_min_max(
            pos2(left - BLEED, area.top()),
            pos2(left + ICONS + text + BLEED, area.top() + STRIP_HEIGHT),
        );
        ground(painter, cell.shrink2(vec2(0.0, STRIP_INSET)), state);
        draw_icons(painter, pair.spells.map(|id| icons.texture(ctx, id)), left, middle);
        pair_line(painter, pair, state, left + ICONS, middle, text);
        current_mark(painter, holds(spells, pair), state, left + ICONS + text, middle);
        cells.push(cell);
        left += ICONS + text + CELL_GAP;
    }
    cells
}

/// Draw `spells` from the top-left of `ui.max_rect()`, inside `panel_size(spells)`: the ground,
/// "Best spells · <champion>" with the champion in ink, then a row per pair in its state, its two
/// icons, its names and its tail, and a quiet ✓ at the end of the pair you hold. A spell without
/// an icon leaves its place empty; when no spell has one, the names start at the left edge. Each
/// row's rect, in order.
fn paint_column(ui: &Ui, spells: &LobbySpells, states: &[RowState], icons: &mut ItemIcons) -> Vec<Rect> {
    let area = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(area, CORNER, BG);
    let (left, top, width) = (area.left() + PAD, area.top() + PAD, WIDTH - 2.0 * PAD);
    let header = line(ui, &[("Best spells · ", TEXT), (&spells.champion, INK)], fonts::strong(15.0), width);
    painter.galley(pos2(left, top + (HEADER - header.size().y) / 2.0), header, TEXT);
    let textures: Vec<[Option<TextureId>; 2]> =
        spells.pairs.iter().map(|p| p.spells.map(|id| icons.texture(ui.ctx(), id))).collect();
    let indent = if textures.iter().flatten().any(Option::is_some) { ICONS } else { 0.0 };
    let mut rows = Vec::with_capacity(spells.pairs.len());
    for (i, (pair, pair_textures)) in spells.pairs.iter().zip(&textures).enumerate() {
        let state = state_at(states, i);
        let row = Rect::from_min_size(
            pos2(left - BLEED, top + HEADER + ROW * i as f32),
            vec2(width + 2.0 * BLEED, ROW),
        );
        ground(painter, row, state);
        draw_icons(painter, *pair_textures, left, row.center().y);
        pair_line(painter, pair, state, left + indent, row.center().y, width - indent);
        current_mark(painter, holds(spells, pair), state, left + width, row.center().y);
        rows.push(row);
    }
    rows
}

/// A pair's ground for its state: lit under the pointer, pushed in while pressed or being set,
/// tinted for a moment after a click, none at rest.
fn ground(painter: &Painter, rect: Rect, state: RowState) {
    let fill = match state {
        RowState::Hover => ROW_HOVER,
        RowState::Pressed => ROW_PRESSED,
        RowState::Set => SET_GROUND,
        RowState::Failed => FAILED_GROUND,
        RowState::Rest => return,
    };
    painter.rect_filled(rect, ROW_CORNER, fill);
}

/// A pair's two icons from `left`, centred on `middle`; one without a texture leaves its place.
fn draw_icons(painter: &Painter, textures: [Option<TextureId>; 2], left: f32, middle: f32) {
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    for (k, texture) in textures.iter().enumerate() {
        if let Some(texture) = texture {
            let at = pos2(left + k as f32 * (ICON + ICON_GAP), middle - ICON / 2.0);
            let rect = Rect::from_min_size(at, Vec2::splat(ICON));
            painter.add(RectShape::filled(rect, ICON_CORNER, Color32::WHITE).with_texture(*texture, whole));
        }
    }
}

/// What follows a pair's names in `state`: its rate (or "few games"), brighter under the pointer;
/// "Setting…" while pressed or being set; for a moment after a click ✓ "Set" or ✕ "Couldn't set".
fn tail(pair: &SpellPair, state: RowState) -> Tail {
    // A win rate of 0 is no number: too few games, as on a "?" card.
    let rate = if pair.win_rate > 0.0 { format!(" {}", percent(pair.win_rate)) } else { " few games".into() };
    match state {
        RowState::Rest => Tail::Words(rate, SUB),
        RowState::Hover => Tail::Words(rate, BUTTON_TEXT),
        RowState::Pressed => Tail::Words(" Setting…".into(), SUB),
        RowState::Set => Tail::Mark(Glyph::Check, "Set", SET),
        RowState::Failed => Tail::Mark(Glyph::Cross, "Couldn't set", INK),
    }
}

/// How wide `tail` is beside the names.
fn tail_width(ctx: &Context, tail: &Tail) -> f32 {
    match tail {
        Tail::Words(text, color) => fit(ctx, text, *color, f32::INFINITY).size().x,
        Tail::Mark(_, word, color) => {
            GLYPH_BEFORE + GLYPH + GLYPH_AFTER + fit(ctx, word, *color, f32::INFINITY).size().x
        }
    }
}

/// A pair's line in `room` from `left`, centred on `middle`, keeping `MARK_ROOM` free at its end
/// for your pair's ✓, except while set or failed, when the ✓ hides: its names, then its tail. The
/// tail is never cut; the names give way. When pressed, set or failed, a tail that leaves no room
/// for the whole names takes the line alone (the icons still show the pair).
fn pair_line(painter: &Painter, pair: &SpellPair, state: RowState, left: f32, middle: f32, room: f32) {
    let ctx = painter.ctx();
    let room = if check_hides(state) { room } else { room - MARK_ROOM };
    let tail = tail(pair, state);
    let names = fit(ctx, &names(pair), TEXT, room - tail_width(ctx, &tail));
    let alone = names.elided && !matches!(state, RowState::Rest | RowState::Hover);
    let mut x = left;
    if !alone {
        let width = names.size().x;
        painter.galley(pos2(x, middle - names.size().y / 2.0), names, TEXT);
        x += width;
    }
    match tail {
        Tail::Words(text, color) => {
            let text = if alone { text.trim_start().to_string() } else { text };
            let words = fit(ctx, &text, color, left + room - x);
            painter.galley(pos2(x, middle - words.size().y / 2.0), words, color);
        }
        Tail::Mark(glyph, word, color) => {
            if !alone {
                x += GLYPH_BEFORE;
            }
            draw_glyph(painter, glyph, color, pos2(x, middle - GLYPH / 2.0));
            x += GLYPH + GLYPH_AFTER;
            let word = fit(ctx, word, color, left + room - x);
            painter.galley(pos2(x, middle - word.size().y / 2.0), word, color);
        }
    }
}

/// Whether `pair` is the pair you hold now, in either order (the game treats D and F as one pair).
fn holds(spells: &LobbySpells, pair: &SpellPair) -> bool {
    spells.current.is_some_and(|[a, b]| pair.spells == [a, b] || pair.spells == [b, a])
}

/// The quiet ✓ on the pair you hold, right-aligned in the room its line keeps at `right` (the
/// line's end), centred on `middle`; hidden while its row says "Set" or "Couldn't set".
fn current_mark(painter: &Painter, held: bool, state: RowState, right: f32, middle: f32) {
    if held && !check_hides(state) {
        draw_glyph(painter, Glyph::Check, SUB, pos2(right - GLYPH, middle - GLYPH / 2.0));
    }
}

/// Whether a row in `state` hides your pair's ✓: while it says "Set" or "Couldn't set", whose
/// tails may then use the ✓'s room.
fn check_hides(state: RowState) -> bool {
    matches!(state, RowState::Set | RowState::Failed)
}

/// `glyph` in the `GLYPH` square whose top-left is `at`, stroked in `color`.
fn draw_glyph(painter: &Painter, glyph: Glyph, color: Color32, at: Pos2) {
    let stroke = Stroke::new(GLYPH_STROKE, color);
    let p = |x: f32, y: f32| at + vec2(x, y) * GLYPH;
    match glyph {
        Glyph::Check => {
            painter.add(Shape::line(vec![p(0.0, 0.55), p(0.38, 0.92), p(1.0, 0.12)], stroke));
        }
        Glyph::Cross => {
            let (a, b) = (1.0 / GLYPH, 1.0 - 1.0 / GLYPH);
            painter.line_segment([p(a, a), p(b, b)], stroke);
            painter.line_segment([p(b, a), p(a, b)], stroke);
        }
    }
}

/// "Flash + Mark".
fn names(pair: &SpellPair) -> String {
    format!("{} + {}", pair.names[0], pair.names[1])
}

/// The pairs' font: Segoe UI 14.
fn font() -> FontId {
    fonts::ui(14.0)
}

/// `text` in the pairs' font and `color` on one line, cut with "…" only when it's wider than
/// `room`.
fn fit(ctx: &Context, text: &str, color: Color32, room: f32) -> Arc<Galley> {
    let whole = ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font(), color));
    if whole.size().x <= room + 0.01 {
        return whole;
    }
    let mut job = LayoutJob::simple_singleline(text.to_string(), font(), color);
    job.wrap = TextWrapping {
        max_width: room.max(0.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// `parts` in `font` on one line of at most `width`, each in its color, cut with "…" when it
/// doesn't fit.
fn line(ui: &Ui, parts: &[(&str, Color32)], font: FontId, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    for (text, color) in parts {
        job.append(text, 0.0, TextFormat::simple(font.clone(), *color));
    }
    job.wrap =
        TextWrapping {
            max_width: width, max_rows: 1, break_anywhere: false, overflow_character: Some('…')
        };
    ui.painter().layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{self, UiFaces};
    use crate::theme::{BUTTON_TEXT, FAILED_GROUND, ROW_HOVER, ROW_PRESSED, SET_GROUND};
    use RowState::{Failed, Hover, Pressed, Rest, Set};
    use augur_core::icons::Icons;
    use augur_core::lobby::SpellPair;
    use egui::epaint::{ColorMode, TextShape};
    use egui::{Context, RawInput, Shape, UiBuilder, ViewportId};
    use std::collections::BTreeMap;

    fn spells(pairs: usize) -> LobbySpells {
        let pair = SpellPair { spells: [4, 32], names: ["Flash".into(), "Mark".into()], win_rate: 52.1 };
        LobbySpells { champion: "Annie".into(), pairs: vec![pair; pairs], current: None }
    }

    /// Annie's three pairs on patch 16.23.
    fn annie() -> LobbySpells {
        let pair = |spells, names: [&str; 2], win_rate| SpellPair {
            spells,
            names: names.map(String::from),
            win_rate,
        };
        LobbySpells {
            champion: "Annie".into(),
            pairs: vec![
                pair([4, 13], ["Flash", "Clarity"], 51.26),
                pair([4, 6], ["Flash", "Ghost"], 50.88),
                pair([4, 32], ["Flash", "Mark"], 49.95),
            ],
            current: None,
        }
    }

    /// A 48 × 48 PNG, the size `icons.bin` holds.
    fn png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(48, 48, image::Rgba([200, 160, 40, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn icons_for(ids: &[i64]) -> ItemIcons {
        ItemIcons::new(Icons {
            version: 1,
            png: ids.iter().map(|id| (*id, png())).collect::<BTreeMap<_, _>>(),
        })
    }

    /// The panel's own rect on a screen just its size.
    fn panel(spells: &LobbySpells) -> Rect {
        Rect::from_min_size(Pos2::ZERO, panel_size(spells))
    }

    /// What `paint` adds on a screen of `screen` points at `ppp` pixels per point, its `Ui` given
    /// `rect`, after a second frame (the first one lays the fonts out).
    fn painted_in(
        spells: &LobbySpells,
        icons: &mut ItemIcons,
        screen: Vec2,
        rect: Rect,
        ppp: f32,
    ) -> Vec<Shape> {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)), ..Default::default() };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    paint(ui, spells, Layout::Panel, &[], icons);
                });
            });
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        shapes
    }

    /// What `paint` adds and returns for `spells` as `layout` in `states`, laid out from `at` in
    /// `size(..)`, on a 1000 × 400 screen at `ppp`, after a second frame (the first lays the fonts
    /// out); and the rect it was given.
    fn run(
        spells: &LobbySpells,
        layout: Layout,
        states: &[RowState],
        icons: &mut ItemIcons,
        at: Pos2,
        ppp: f32,
    ) -> (Vec<Shape>, Vec<Rect>, Rect) {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 400.0))),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let (mut shapes, mut rows, mut area) = (Vec::new(), Vec::new(), Rect::NOTHING);
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                area = Rect::from_min_size(at, size(ui.ctx(), spells, layout));
                ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                    rows = paint(ui, spells, layout, states, icons);
                });
            });
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        (shapes, rows, area)
    }

    /// The filled rects without a texture: the window's ground first, then any row's.
    fn grounds(shapes: &[Shape]) -> Vec<&RectShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Rect(r) if r.brush.is_none() => Some(r),
                _ => None,
            })
            .collect()
    }

    /// Each text's words and its first color.
    fn words(shapes: &[Shape]) -> Vec<(&str, Color32)> {
        texts(shapes).iter().map(|t| (t.galley.text(), t.galley.job.sections[0].format.color)).collect()
    }

    /// Each stroked line's color and bounds: the drawn ✓ and ✕.
    fn strokes(shapes: &[Shape]) -> Vec<(Color32, Rect)> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Path(p) => match p.stroke.color {
                    ColorMode::Solid(c) => Some((c, s.visual_bounding_rect())),
                    ColorMode::UV(_) => None,
                },
                Shape::LineSegment { stroke, .. } => Some((stroke.color, s.visual_bounding_rect())),
                _ => None,
            })
            .collect()
    }

    fn painted(spells: &LobbySpells, icons: &mut ItemIcons, ppp: f32) -> Vec<Shape> {
        let rect = panel(spells);
        painted_in(spells, icons, rect.size(), rect, ppp)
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

    /// The icons: rects that carry a texture.
    fn pictures(shapes: &[Shape]) -> Vec<&RectShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Rect(r) if r.brush.is_some() => Some(r),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn paint_gives_each_pair_s_row_rect_in_order() {
        let spells = annie();
        let rect = Rect::from_min_size(pos2(100.0, 50.0), panel_size(&spells));
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
            ..Default::default()
        };
        let mut rows = Vec::new();
        let mut icons = icons_for(&[4, 6, 13, 32]);
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    rows = paint(ui, &spells, Layout::Panel, &[RowState::Hover], &mut icons);
                });
            });
            out.textures_delta.clear();
        }
        assert_eq!(rows.len(), 3, "one per pair, a missing state counting as rest");
        for (i, r) in rows.iter().enumerate() {
            let want = Rect::from_min_size(
                pos2(100.0 + PAD - BLEED, 50.0 + PAD + HEADER + ROW * i as f32),
                vec2(WIDTH - 2.0 * PAD + 2.0 * BLEED, ROW),
            );
            assert_eq!(*r, want, "row {i}");
            assert!(rect.contains_rect(*r));
        }
    }

    #[test]
    fn the_size_is_the_panel_s_or_a_strip_s_one_row() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let spells = annie();
        let mut sizes = (Vec2::ZERO, Vec2::ZERO);
        for _ in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                sizes = (size(ui.ctx(), &spells, Layout::Panel), size(ui.ctx(), &spells, Layout::Strip));
            });
            out.textures_delta.clear();
        }
        assert_eq!(sizes.0, panel_size(&spells));
        assert_eq!(sizes.1.y, STRIP_HEIGHT);
        assert_eq!(RowState::default(), RowState::Rest);
    }

    #[test]
    fn a_strip_gives_each_pair_a_cell_side_by_side() {
        let spells = annie();
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 200.0))),
            ..Default::default()
        };
        let (mut rows, mut strip) = (Vec::new(), Vec2::ZERO);
        let mut icons = icons_for(&[]);
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                strip = size(ui.ctx(), &spells, Layout::Strip);
                let rect = Rect::from_min_size(pos2(10.0, 20.0), strip);
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    rows = paint(ui, &spells, Layout::Strip, &[], &mut icons);
                });
            });
            out.textures_delta.clear();
        }
        let area = Rect::from_min_size(pos2(10.0, 20.0), strip);
        assert_eq!(rows.len(), 3);
        for (i, r) in rows.iter().enumerate() {
            assert!(area.contains_rect(*r), "{r:?} in {area:?}");
            assert_eq!((r.top(), r.height()), (area.top(), STRIP_HEIGHT), "the strip's whole height");
            if i > 0 {
                assert!(r.left() >= rows[i - 1].right(), "side by side, left to right");
            }
        }
    }

    #[test]
    fn the_panel_grows_a_row_per_pair() {
        let (one, three) = (panel_size(&spells(1)), panel_size(&spells(3)));
        assert_eq!(one.x, WIDTH);
        assert_eq!(three.x, WIDTH);
        assert_eq!(three.y - one.y, 2.0 * ROW);
    }

    #[test]
    fn it_paints_its_own_ground_over_the_whole_rect() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let size = panel_size(&spells(3));
        let input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
        let mut icons = ItemIcons::new(Icons::default());
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                paint(ui, &spells(3), Layout::Panel, &[], &mut icons);
            });
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        let grounds: Vec<_> = shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::Rect(r) => Some(r.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(grounds.len(), 1, "one ground");
        assert_eq!(grounds[0].fill, BG);
        assert!(
            grounds[0].rect.contains_rect(Rect::from_min_size(Pos2::new(8.0, 8.0), size - vec2(16.0, 16.0)))
        );
    }

    #[test]
    fn the_header_then_a_line_per_pair_with_its_win_rate() {
        let shapes = painted(&annie(), &mut icons_for(&[]), 1.0);
        let t = texts(&shapes);
        let lines: Vec<&str> = t.iter().map(|t| t.galley.text()).collect();
        assert_eq!(
            lines,
            vec![
                "Best spells · Annie",
                "Flash + Clarity",
                " 51.3%",
                "Flash + Ghost",
                " 50.9%",
                "Flash + Mark",
                " 50.0%"
            ]
        );
        let colors = |t: &TextShape| t.galley.job.sections.iter().map(|s| s.format.color).collect::<Vec<_>>();
        assert_eq!(colors(t[0]), vec![TEXT, INK], "the champion in ink");
        assert_eq!(colors(t[1]), vec![TEXT]);
        assert_eq!(colors(t[2]), vec![SUB], "the rate quieter than the names");
        let font = |t: &TextShape| t.galley.job.sections[0].format.font_id.clone();
        assert_eq!(font(t[0]), fonts::strong(15.0));
        assert_eq!((font(t[1]), font(t[2])), (fonts::ui(14.0), fonts::ui(14.0)));
        // Each line sits in the middle of its row.
        for (k, galley) in t[1..].iter().enumerate() {
            let middle = PAD + HEADER + ROW * ((k / 2) as f32 + 0.5);
            assert!((galley.pos.y + galley.galley.size().y / 2.0 - middle).abs() < 0.01, "galley {k}");
        }
    }

    #[test]
    fn a_pair_without_a_number_says_few_games() {
        let few = LobbySpells {
            champion: "Annie".into(),
            pairs: vec![SpellPair { spells: [4, 32], names: ["Flash".into(), "Mark".into()], win_rate: 0.0 }],
            current: None,
        };
        let shapes = painted(&few, &mut icons_for(&[]), 1.0);
        let lines: Vec<&str> = texts(&shapes).iter().map(|t| t.galley.text()).collect();
        assert_eq!(lines, vec!["Best spells · Annie", "Flash + Mark", " few games"]);
    }

    #[test]
    fn each_pair_shows_its_two_icons_left_of_its_names() {
        let shapes = painted(&annie(), &mut icons_for(&[4, 6, 13, 32]), 1.0);
        let p = pictures(&shapes);
        assert_eq!(p.len(), 6, "two icons a row");
        let first_row = PAD + HEADER + ROW / 2.0 - ICON / 2.0;
        assert_eq!(p[0].rect, Rect::from_min_size(pos2(PAD, first_row), Vec2::splat(ICON)));
        assert_eq!(p[1].rect.left(), PAD + ICON + ICON_GAP);
        assert_eq!(p[2].rect.top(), first_row + ROW);
        assert!(p.iter().all(|r| r.corner_radius.nw == 4 && r.fill == Color32::WHITE));
        let names_at = PAD + 2.0 * ICON + ICON_GAP + TEXT_GAP;
        assert!(texts(&shapes)[1..].iter().step_by(2).all(|t| (t.pos.x - names_at).abs() < 0.01));
    }

    #[test]
    fn a_missing_icon_leaves_its_place_and_no_icons_start_the_names_at_the_edge() {
        // Only Flash has an icon: each row keeps the second icon's place empty.
        let shapes = painted(&annie(), &mut icons_for(&[4]), 1.0);
        let p = pictures(&shapes);
        assert_eq!(p.len(), 3);
        assert!(p.iter().all(|r| r.rect.left() == PAD));
        let names_at = PAD + 2.0 * ICON + ICON_GAP + TEXT_GAP;
        assert!(texts(&shapes)[1..].iter().step_by(2).all(|t| (t.pos.x - names_at).abs() < 0.01));
        // No icon at all: the names alone, from the left edge.
        let shapes = painted(&annie(), &mut icons_for(&[]), 1.0);
        assert!(pictures(&shapes).is_empty());
        assert!(texts(&shapes)[1..].iter().step_by(2).all(|t| (t.pos.x - PAD).abs() < 0.01));
    }

    #[test]
    fn every_shape_stays_inside_the_panel_at_any_scale() {
        let mut long = annie();
        long.champion = "Heimerdinger".repeat(3);
        long.pairs[1].names = ["Flash".into(), "Clarity".repeat(6)];
        for mut spells in [annie(), long, spells(1)] {
            // You hold the last pair, so its ✓ is drawn too.
            let [a, b] = spells.pairs.last().unwrap().spells;
            spells.current = Some([b, a]);
            for ppp in [1.0, 1.25, 1.5, 2.0] {
                for states in [&[][..], &[Hover, Set, Failed], &[Pressed]] {
                    let (shapes, _, area) =
                        run(&spells, Layout::Panel, states, &mut icons_for(&[4, 6, 13, 32]), Pos2::ZERO, ppp);
                    let inside = area.expand(0.01);
                    for s in &shapes {
                        let at = s.visual_bounding_rect();
                        assert!(inside.contains_rect(at), "at {ppp}: {at:?} is outside {inside:?}");
                    }
                    for t in texts(&shapes) {
                        assert!(
                            t.pos.x + t.galley.size().x <= WIDTH - PAD + 0.01,
                            "at {ppp}: {:?}",
                            t.galley.text()
                        );
                    }
                    let last = states.get(spells.pairs.len() - 1).copied().unwrap_or_default();
                    let want = usize::from(!matches!(last, Set | Failed));
                    let checks = strokes(&shapes).iter().filter(|(c, _)| *c == SUB).count();
                    assert_eq!(checks, want, "at {ppp} {states:?}: your pair's ✓");
                }
            }
        }
    }

    #[test]
    fn a_row_under_the_pointer_is_lit_and_a_pressed_one_pushed_in() {
        let (shapes, rows, _) =
            run(&annie(), Layout::Panel, &[Hover, Rest, Pressed], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let g = grounds(&shapes);
        assert_eq!(g.len(), 3, "the window's ground and two rows'");
        assert_eq!((g[1].rect, g[1].fill), (rows[0], ROW_HOVER), "what lights up is what a click hits");
        assert_eq!((g[2].rect, g[2].fill), (rows[2], ROW_PRESSED));
        assert!(g[1..].iter().all(|r| r.corner_radius.nw == 6));
        let w = words(&shapes);
        assert_eq!(w[1..3], [("Flash + Clarity", TEXT), (" 51.3%", BUTTON_TEXT)], "the rate brightens");
        assert_eq!(w[5..7], [("Flash + Mark", TEXT), (" Setting…", SUB)], "pressed: being set");
    }

    #[test]
    fn set_and_couldn_t_set_tint_their_row_and_draw_their_mark() {
        let short = LobbySpells {
            champion: "Annie".into(),
            pairs: vec![
                SpellPair { spells: [4, 7], names: ["Flash".into(), "Heal".into()], win_rate: 51.0 },
                SpellPair { spells: [4, 6], names: ["Flash".into(), "Ghost".into()], win_rate: 50.0 },
            ],
            current: None,
        };
        let (shapes, rows, _) =
            run(&short, Layout::Panel, &[Set, Failed], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let g = grounds(&shapes);
        assert_eq!(
            (g[1].rect, g[1].fill, g[2].rect, g[2].fill),
            (rows[0], SET_GROUND, rows[1], FAILED_GROUND)
        );
        let w = words(&shapes);
        assert_eq!(
            w[1..],
            [("Flash + Heal", TEXT), ("Set", SET), ("Flash + Ghost", TEXT), ("Couldn't set", INK)]
        );
        let s = strokes(&shapes);
        assert_eq!(s.iter().filter(|(c, _)| *c == SET).count(), 1, "the ✓: one polyline");
        assert_eq!(s.iter().filter(|(c, _)| *c == INK).count(), 2, "the ✕: two strokes");
        // Each mark sits after its names and before its word, in its row.
        let t = texts(&shapes);
        for (k, color) in [(1usize, SET), (3, INK)] {
            let (names, word) = (t[k], t[k + 1]);
            for (_, at) in s.iter().filter(|(c, _)| *c == color) {
                assert!(at.left() >= names.pos.x + names.galley.size().x + GLYPH_BEFORE - GLYPH_STROKE);
                assert!(at.right() <= word.pos.x + 0.01);
                assert!(rows[k / 2].contains_rect(*at));
            }
        }
    }

    #[test]
    fn a_tail_with_no_room_for_the_whole_names_takes_the_line_alone() {
        let mut long = annie();
        for pair in &mut long.pairs {
            pair.names = ["Flash".into(), "Clarity".repeat(6)];
        }
        let (shapes, _, _) =
            run(&long, Layout::Panel, &[Pressed, Set, Failed], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        assert_eq!(words(&shapes)[1..], [("Setting…", SUB), ("Set", SET), ("Couldn't set", INK)]);
        let t = texts(&shapes);
        assert!((t[1].pos.x - PAD).abs() < 0.01, "Setting… from where the names start");
        for word in &t[2..] {
            let after_mark = PAD + GLYPH + GLYPH_AFTER;
            assert!((word.pos.x - after_mark).abs() < 0.01, "{:?} right after its mark", word.galley.text());
        }
        // At rest and under the pointer the names are cut instead, and the rate kept.
        let (shapes, _, _) = run(&long, Layout::Panel, &[Rest, Hover], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let t = texts(&shapes);
        assert!(t[1].galley.elided && t[3].galley.elided);
        assert_eq!((t[2].galley.text(), t[4].galley.text()), (" 51.3%", " 50.9%"));
    }

    #[test]
    fn every_line_keeps_room_at_its_end_for_your_pair_s_check() {
        let mut long = annie();
        long.pairs[0].names = ["Flash".into(), "Clarity".repeat(6)];
        for states in [vec![], vec![Hover, Pressed, Pressed]] {
            let (shapes, _, _) = run(&long, Layout::Panel, &states, &mut icons_for(&[]), Pos2::ZERO, 1.0);
            for t in &texts(&shapes)[1..] {
                assert!(
                    t.pos.x + t.galley.size().x <= WIDTH - PAD - MARK_ROOM + 0.01,
                    "{states:?} {:?}",
                    t.galley.text()
                );
            }
        }
        // While set or failed the pair's ✓ hides, so those lines may use its room: no further than the edge.
        let (shapes, _, _) =
            run(&long, Layout::Panel, &[Set, Failed, Set], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        for t in &texts(&shapes)[1..] {
            assert!(t.pos.x + t.galley.size().x <= WIDTH - PAD + 0.01, "{:?}", t.galley.text());
        }
        for (_, at) in strokes(&shapes) {
            assert!(at.right() <= WIDTH - PAD + GLYPH_STROKE / 2.0 + 0.01);
        }
    }

    #[test]
    fn the_strips_set_stays_beside_the_names_even_beside_a_short_rate() {
        let mut narrow = annie();
        narrow.pairs = vec![SpellPair { win_rate: 5.0, ..narrow.pairs[0].clone() }];
        let (shapes, cells, _) =
            run(&narrow, Layout::Strip, &[Set], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
        let t = texts(&shapes);
        assert_eq!(t.len(), 2, "the names and the word, not the word alone");
        assert_eq!((t[0].galley.text(), t[0].galley.elided), ("Flash + Clarity", false));
        assert_eq!(t[1].galley.text(), "Set");
        assert!(t[1].pos.x > t[0].pos.x + t[0].galley.size().x, "after the names");
        assert!(t[1].pos.x + t[1].galley.size().x <= cells[0].right() - BLEED + 0.01);
    }

    #[test]
    fn the_strips_couldnt_set_is_never_cut_even_beside_short_names() {
        let mut short = annie();
        short.pairs = vec![SpellPair { spells: [4, 32], names: ["A".into(), "B".into()], win_rate: 50.0 }];
        let (shapes, cells, _) =
            run(&short, Layout::Strip, &[Failed], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
        let word = texts(&shapes).into_iter().find(|t| t.galley.text() == "Couldn't set").unwrap();
        assert!(!word.galley.elided);
        assert!(word.pos.x + word.galley.size().x <= cells[0].right() - BLEED + 0.01);
    }

    #[test]
    fn a_long_one_word_name_keeps_what_fits_before_its_ellipsis() {
        let mut long = annie();
        long.pairs[0].names = ["Flash".into(), "Clarity".repeat(6)];
        let (shapes, _, _) = run(&long, Layout::Panel, &[], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let names = texts(&shapes)[1];
        assert!(names.galley.elided);
        let shown = names.galley.rows[0].text();
        assert!(shown.starts_with("Flash + Clarity"), "{shown:?}");
    }

    #[test]
    fn a_strip_cell_with_a_missing_icon_keeps_its_place() {
        let (shapes, cells, area) =
            run(&annie(), Layout::Strip, &[], &mut icons_for(&[4]), pos2(10.0, 20.0), 1.0);
        let middle = area.top() + STRIP_HEIGHT / 2.0;
        let p = pictures(&shapes);
        assert_eq!(p.len(), 3, "only Flash, one a cell");
        for (i, cell) in cells.iter().enumerate() {
            let left = cell.left() + BLEED;
            assert_eq!(p[i].rect, Rect::from_min_size(pos2(left, middle - ICON / 2.0), Vec2::splat(ICON)));
            assert!((texts(&shapes)[2 * i].pos.x - (left + ICONS)).abs() < 0.01, "names after the icons");
        }
    }

    #[test]
    fn the_rate_is_never_cut_the_names_give_way() {
        let mut long = annie();
        long.pairs[0].names = ["Flash".into(), "Clarity".repeat(6)];
        let (shapes, _, _) = run(&long, Layout::Panel, &[], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let t = texts(&shapes);
        assert!(t[1].galley.elided, "the names are cut");
        assert_eq!((t[2].galley.text(), t[2].galley.elided), (" 51.3%", false));
        assert!(t[2].pos.x + t[2].galley.size().x <= WIDTH - PAD - MARK_ROOM + 0.01);
    }

    #[test]
    fn a_missing_state_is_at_rest_and_extra_states_are_ignored() {
        let (few, _, _) = run(&annie(), Layout::Panel, &[], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let (many, _, _) = run(
            &annie(),
            Layout::Panel,
            &[Rest, Rest, Rest, Set, Hover],
            &mut icons_for(&[]),
            Pos2::ZERO,
            1.0,
        );
        assert_eq!(words(&few), words(&many));
        assert_eq!(grounds(&many).len(), 1);
    }

    #[test]
    fn a_name_too_long_for_its_line_is_cut() {
        let mut long = annie();
        long.champion = "Heimerdinger".repeat(3);
        let shapes = painted(&long, &mut icons_for(&[]), 1.0);
        let header = texts(&shapes)[0];
        assert!(header.galley.elided, "cut with an ellipsis");
        assert!(header.pos.x + header.galley.size().x <= WIDTH - PAD + 0.01);
        assert!(!texts(&shapes)[1].galley.elided, "the pairs' lines fit");
    }

    #[test]
    fn it_lays_out_from_the_top_left_of_its_rect() {
        let spells = annie();
        let rect = Rect::from_min_size(pos2(100.0, 50.0), panel_size(&spells));
        let shapes = painted_in(&spells, &mut icons_for(&[4, 6, 13, 32]), vec2(600.0, 400.0), rect, 1.0);
        assert_eq!(
            shapes.len(),
            1 + 1 + 3 * 4,
            "the ground, the header, and per row two icons, the names and the tail"
        );
        for s in &shapes {
            assert!(
                rect.expand(0.01).contains_rect(s.visual_bounding_rect()),
                "{:?}",
                s.visual_bounding_rect()
            );
        }
        assert_eq!(
            pictures(&shapes)[0].rect.min,
            pos2(100.0 + PAD, 50.0 + PAD + HEADER + ROW / 2.0 - ICON / 2.0)
        );
    }

    #[test]
    fn two_thousand_frames_add_no_textures_and_no_shapes() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let spells = annie();
        let input = RawInput { screen_rect: Some(panel(&spells)), ..Default::default() };
        let mut icons = icons_for(&[4, 6, 13, 32]);
        let mut frame = || {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                paint(ui, &spells, Layout::Panel, &[], &mut icons);
            });
            out.textures_delta.clear();
            out.shapes.len()
        };
        frame();
        let shapes = frame();
        let textures = ctx.tex_manager().read().num_allocated();
        assert_eq!(textures, 5, "the font atlas and the four icons, each decoded once");
        for _ in 0..2000 {
            assert_eq!(frame(), shapes);
        }
        assert_eq!(ctx.tex_manager().read().num_allocated(), textures);
    }

    #[test]
    fn the_strip_is_one_row_each_pair_s_icons_then_names_then_rate() {
        let (shapes, cells, area) =
            run(&annie(), Layout::Strip, &[], &mut icons_for(&[4, 6, 13, 32]), pos2(10.0, 20.0), 1.0);
        let lines: Vec<&str> = texts(&shapes).iter().map(|t| t.galley.text()).collect();
        assert_eq!(
            lines,
            vec!["Flash + Clarity", " 51.3%", "Flash + Ghost", " 50.9%", "Flash + Mark", " 50.0%"]
        );
        let middle = area.top() + STRIP_HEIGHT / 2.0;
        for t in texts(&shapes) {
            assert!((t.pos.y + t.galley.size().y / 2.0 - middle).abs() < 0.01, "{:?}", t.galley.text());
        }
        let p = pictures(&shapes);
        assert_eq!(p.len(), 6, "two icons a pair");
        assert_eq!(cells[0].left(), area.left() + PAD - BLEED);
        for (i, cell) in cells.iter().enumerate() {
            let left = cell.left() + BLEED;
            assert_eq!(
                p[2 * i].rect,
                Rect::from_min_size(pos2(left, middle - ICON / 2.0), Vec2::splat(ICON))
            );
            assert_eq!(p[2 * i + 1].rect.left(), left + ICON + ICON_GAP);
            assert!((texts(&shapes)[2 * i].pos.x - (left + ICONS)).abs() < 0.01, "names after the icons");
            let rate = texts(&shapes)[2 * i + 1];
            assert!(
                rate.pos.x + rate.galley.size().x <= cell.right() - BLEED - MARK_ROOM + 0.01,
                "room kept"
            );
        }
        assert!(words(&shapes).iter().all(|(w, _)| !w.contains("Annie")), "no champion name");
    }

    #[test]
    fn the_strip_fills_exactly_its_size_in_every_state() {
        for states in
            [vec![], vec![Hover, Pressed, Set], vec![Failed, Failed, Failed], vec![Set, Rest, Hover]]
        {
            let (shapes, cells, area) =
                run(&annie(), Layout::Strip, &states, &mut icons_for(&[4, 6, 13, 32]), pos2(10.0, 20.0), 1.0);
            let g = grounds(&shapes);
            assert_eq!((g[0].rect, g[0].fill), (area, BG), "{states:?}");
            assert_eq!((area.height(), cells.len()), (STRIP_HEIGHT, 3));
            assert!((cells[2].right() - BLEED - (area.right() - PAD)).abs() < 0.01, "a pad after the last");
            for s in &shapes {
                let at = s.visual_bounding_rect();
                assert!(area.expand(0.01).contains_rect(at), "{states:?}: {at:?} outside {area:?}");
            }
        }
    }

    #[test]
    fn a_strip_cell_lights_up_whole_inside_its_click_area() {
        let (shapes, cells, _) =
            run(&annie(), Layout::Strip, &[Hover, Pressed, Set], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
        let g = grounds(&shapes);
        let inset = |c: Rect| c.shrink2(vec2(0.0, STRIP_INSET));
        assert_eq!(
            g[1..].iter().map(|r| (r.rect, r.fill)).collect::<Vec<_>>(),
            vec![(inset(cells[0]), ROW_HOVER), (inset(cells[1]), ROW_PRESSED), (inset(cells[2]), SET_GROUND)]
        );
        for w in cells.windows(2) {
            assert!(
                (w[1].left() - w[0].right() - (CELL_GAP - 2.0 * BLEED)).abs() < 0.01,
                "cells never touch"
            );
        }
    }

    #[test]
    fn in_the_strip_set_fits_beside_the_names_and_the_longer_tails_take_the_cell() {
        let (shapes, _, _) =
            run(&annie(), Layout::Strip, &[Set, Failed, Pressed], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
        assert_eq!(
            words(&shapes),
            vec![("Flash + Clarity", TEXT), ("Set", SET), ("Couldn't set", INK), ("Setting…", SUB)]
        );
        assert_eq!(strokes(&shapes).len(), 3, "a ✓ and a ✕");
    }

    #[test]
    fn a_long_name_in_the_strip_is_cut_at_its_cap_and_its_rate_kept() {
        let mut long = annie();
        long.pairs[0].names = ["Flash".into(), "Clarity".repeat(6)];
        let (shapes, _, _) = run(&long, Layout::Strip, &[], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
        let t = texts(&shapes);
        assert!(t[0].galley.elided && t[0].galley.size().x <= NAMES_MAX + 0.01);
        assert_eq!((t[1].galley.text(), t[1].galley.elided), (" 51.3%", false));
    }

    #[test]
    fn every_strip_shape_stays_inside_at_any_scale() {
        let mut long = annie();
        long.pairs[1].names = ["Flash".into(), "Clarity".repeat(6)];
        for mut spells in [annie(), long, spells(1)] {
            // You hold the last pair: its ✓ is the one nearest the strip's edge.
            let [a, b] = spells.pairs.last().unwrap().spells;
            spells.current = Some([b, a]);
            for ppp in [1.0, 1.25, 1.5, 2.0] {
                for states in [vec![], vec![Hover, Set, Failed], vec![Pressed]] {
                    let (shapes, _, area) = run(
                        &spells,
                        Layout::Strip,
                        &states,
                        &mut icons_for(&[4, 6, 13, 32]),
                        pos2(10.0, 20.0),
                        ppp,
                    );
                    for s in &shapes {
                        let at = s.visual_bounding_rect();
                        assert!(area.expand(0.01).contains_rect(at), "at {ppp} {states:?}: {at:?}");
                    }
                    let last = states.get(spells.pairs.len() - 1).copied().unwrap_or_default();
                    let want = usize::from(!matches!(last, Set | Failed));
                    let checks = strokes(&shapes).iter().filter(|(c, _)| *c == SUB).count();
                    assert_eq!(checks, want, "at {ppp} {states:?}: your pair's ✓");
                }
            }
        }
    }

    #[test]
    fn two_thousand_strip_frames_add_no_textures_and_no_shapes() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let spells = annie();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 100.0))),
            ..Default::default()
        };
        let mut icons = icons_for(&[4, 6, 13, 32]);
        let mut frame = || {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                let rect = Rect::from_min_size(Pos2::ZERO, size(ui.ctx(), &spells, Layout::Strip));
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    paint(ui, &spells, Layout::Strip, &[Hover, Set, Failed], &mut icons);
                });
            });
            out.textures_delta.clear();
            out.shapes.len()
        };
        frame();
        let shapes = frame();
        let textures = ctx.tex_manager().read().num_allocated();
        for _ in 0..2000 {
            assert_eq!(frame(), shapes);
        }
        assert_eq!(ctx.tex_manager().read().num_allocated(), textures);
    }

    #[test]
    fn the_pair_you_hold_gets_a_quiet_check_at_its_line_s_end_in_either_order() {
        for current in [[13, 4], [4, 13]] {
            let mut held = annie();
            held.current = Some(current);
            for layout in [Layout::Panel, Layout::Strip] {
                let (shapes, rows, _) = run(&held, layout, &[], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
                let s = strokes(&shapes);
                assert_eq!(s.len(), 1, "{layout:?} {current:?}: one ✓, Flash + Clarity's");
                let (color, at) = s[0];
                assert_eq!(color, SUB);
                assert!(rows[0].contains_rect(at), "on its row");
                assert!(
                    at.right() <= rows[0].right() - BLEED + GLYPH_STROKE
                        && at.left() >= rows[0].right() - BLEED - MARK_ROOM - GLYPH_STROKE,
                    "in the room kept for it"
                );
                let end = rows[0].right() - BLEED;
                assert!(
                    (at.right() - (end + GLYPH_STROKE / 2.0)).abs() < 0.01,
                    "{layout:?}: right-aligned at the line's end, {} vs {end}",
                    at.right()
                );
            }
        }
    }

    #[test]
    fn a_held_pair_that_is_not_listed_gets_no_check() {
        // Flash + Heal isn't one of Annie's pairs; Clarity and Ghost are both listed, never
        // together.
        for current in [[4, 7], [7, 4], [13, 6], [6, 13]] {
            let mut held = annie();
            held.current = Some(current);
            for layout in [Layout::Panel, Layout::Strip] {
                let (shapes, _, _) = run(&held, layout, &[], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
                assert!(strokes(&shapes).is_empty(), "{layout:?} {current:?}");
            }
        }
    }

    #[test]
    fn the_check_hides_while_its_row_says_set_or_couldn_t_set_and_shows_in_the_other_states() {
        let mut held = annie();
        held.current = Some([4, 13]);
        for layout in [Layout::Panel, Layout::Strip] {
            for (state, quiet_checks) in [(Rest, 1), (Hover, 1), (Pressed, 1), (Set, 0), (Failed, 0)] {
                let (shapes, _, _) = run(&held, layout, &[state], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
                let n = strokes(&shapes).iter().filter(|(c, _)| *c == SUB).count();
                assert_eq!(n, quiet_checks, "{layout:?} {state:?}");
            }
            // Only its own row hides it: while you set another pair, the one you hold keeps its ✓.
            let (shapes, _, _) =
                run(&held, layout, &[Rest, Set, Failed], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
            let n = strokes(&shapes).iter().filter(|(c, _)| *c == SUB).count();
            assert_eq!(n, 1, "{layout:?}: another row's Set or Couldn't set");
        }
        let none = annie();
        let (shapes, _, _) = run(&none, Layout::Panel, &[], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        assert!(strokes(&shapes).is_empty(), "no current pair, no ✓");
    }

    #[test]
    fn the_size_is_the_same_whichever_pair_you_hold() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut sizes = Vec::new();
        for current in [None, Some([4, 13]), Some([4, 6])] {
            let mut held = annie();
            held.current = current;
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                sizes.push((size(ui.ctx(), &held, Layout::Panel), size(ui.ctx(), &held, Layout::Strip)));
            });
            out.textures_delta.clear();
        }
        assert!(sizes.windows(2).all(|w| w[0] == w[1]), "{sizes:?}");
    }

    #[test]
    fn a_strip_with_no_pairs_is_its_pads_and_its_ground() {
        let (shapes, cells, area) =
            run(&spells(0), Layout::Strip, &[], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
        assert_eq!(area.size(), vec2(2.0 * PAD, STRIP_HEIGHT));
        assert!(cells.is_empty());
        assert_eq!(shapes.len(), 1, "the ground alone");
        assert_eq!((grounds(&shapes)[0].rect, grounds(&shapes)[0].fill), (area, BG));
    }

    #[test]
    fn a_strip_cell_never_moves_or_resizes_with_its_state() {
        let (_, at_rest, area) =
            run(&annie(), Layout::Strip, &[], &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
        let inner: f32 = at_rest.iter().map(|c| c.width() - 2.0 * BLEED).sum();
        let gaps = CELL_GAP * (at_rest.len() - 1) as f32;
        assert!((area.width() - (2.0 * PAD + inner + gaps)).abs() < 0.01, "its pads, cells and gaps");
        for states in [vec![Hover, Pressed, Set], vec![Failed, Failed, Failed], vec![Set, Set, Set]] {
            let (_, cells, _) =
                run(&annie(), Layout::Strip, &states, &mut icons_for(&[]), pos2(10.0, 20.0), 1.0);
            assert_eq!(cells, at_rest, "{states:?}");
        }
    }

    #[test]
    fn a_room_of_nothing_still_gives_one_cut_row() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut cut = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                cut = [0.0, -5.0].map(|room| fit(ui.ctx(), "Flash + Clarity", TEXT, room)).to_vec();
            });
            out.textures_delta.clear();
        }
        for galley in &cut {
            let shown: Vec<_> = galley.rows.iter().map(|r| r.text()).collect();
            assert_eq!((shown, galley.elided), (vec!["…".to_string()], true), "just the ellipsis");
        }
    }
}
