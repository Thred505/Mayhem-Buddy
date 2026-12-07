//! The lobby panel: in champion select, the summoner spells that do best on your champion, in the
//! spells window beside the League client: a column, or a one-row strip when there's no room
//! beside it. It paints its own dark ground, so it reads on a see-through window. A pair under the
//! pointer gets a quiet ground and a pressed one a lighter one; after a click its rate gives its
//! place to "Set" or "Couldn't set" for a moment. Its size never depends on those states, so the
//! window never moves for them.

use crate::fonts;
use crate::overlay::ItemIcons;
use crate::theme::{BG, BUTTON, BUTTON_PRESSED, INK, SET, SUB, TEXT};
use augur_core::lobby::{LobbySpells, SpellPair};
use augur_core::pack::percent;
use egui::epaint::RectShape;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, Context, FontId, Galley, Painter, Pos2, Rect, TextureId, Ui, Vec2, pos2, vec2};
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

/// Until the strip is drawn for real: each pair's cell in it, in points.
const CELL: f32 = 190.0;

/// The size `paint` needs for `spells` laid out as `layout`, in points. The strip's width depends on
/// the fonts: call it during a pass.
pub fn size(ctx: &egui::Context, spells: &LobbySpells, layout: Layout) -> Vec2 {
    let _ = ctx;
    match layout {
        Layout::Panel => panel_size(spells),
        Layout::Strip => vec2(2.0 * PAD + CELL * spells.pairs.len() as f32, STRIP_HEIGHT),
    }
}

/// Draw `spells` as `layout` from the top-left of `ui.max_rect()`, each pair's row as its state in
/// `states` says (a missing one is at rest). Each pair's row rect, in order, in the `Ui`'s points:
/// what a click hits. Until the strip is drawn for real, it is the pairs' lines side by side.
pub fn paint(
    ui: &mut Ui,
    spells: &LobbySpells,
    layout: Layout,
    states: &[RowState],
    icons: &mut ItemIcons,
) -> Vec<Rect> {
    let state = |i: usize| states.get(i).copied().unwrap_or_default();
    match layout {
        Layout::Panel => paint_column(ui, spells, &state, icons),
        Layout::Strip => {
            let area = ui.max_rect();
            ui.painter().rect_filled(
                Rect::from_min_size(area.min, size(ui.ctx(), spells, layout)),
                CORNER,
                BG,
            );
            let cells: Vec<Rect> = (0..spells.pairs.len())
                .map(|i| {
                    Rect::from_min_size(
                        pos2(area.left() + PAD + CELL * i as f32, area.top()),
                        vec2(CELL, STRIP_HEIGHT),
                    )
                })
                .collect();
            for (pair, cell) in spells.pairs.iter().zip(&cells) {
                let text = format!("{}{}", names(pair), tail(pair, RowState::Rest).0);
                let text = line(ui, &[(&text, TEXT)], font(), CELL - TEXT_GAP);
                ui.painter().galley(pos2(cell.left(), cell.center().y - text.size().y / 2.0), text, TEXT);
            }
            cells
        }
    }
}

/// Draw `spells` from the top-left of `ui.max_rect()`, inside `panel_size(spells)`: the ground,
/// "Best spells · <champion>" with the champion in ink, then a row per pair in its state, its two
/// icons, its names and its tail. A spell without an icon leaves its place empty; when no spell
/// has one, the names start at the left edge. Each row's rect, in order.
fn paint_column(
    ui: &Ui,
    spells: &LobbySpells,
    state: &dyn Fn(usize) -> RowState,
    icons: &mut ItemIcons,
) -> Vec<Rect> {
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
        let row = Rect::from_min_size(
            pos2(left - BLEED, top + HEADER + ROW * i as f32),
            vec2(width + 2.0 * BLEED, ROW),
        );
        ground(painter, row, state(i));
        draw_icons(painter, *pair_textures, left, row.center().y);
        pair_line(painter, pair, state(i), left + indent, row.center().y, width - indent);
        rows.push(row);
    }
    rows
}

/// A pair's ground for its state: quiet under the pointer, a step lighter while pressed, none
/// otherwise.
fn ground(painter: &Painter, rect: Rect, state: RowState) {
    let fill = match state {
        RowState::Hover => BUTTON,
        RowState::Pressed => BUTTON_PRESSED,
        RowState::Rest | RowState::Set | RowState::Failed => return,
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

/// A pair's line in `room` from `left`, centred on `middle`: its names, then its tail. The tail is
/// never cut; the names give way. A mark that leaves no room for the whole names takes the line
/// alone (the icons still show the pair).
fn pair_line(painter: &Painter, pair: &SpellPair, state: RowState, left: f32, middle: f32, room: f32) {
    let ctx = painter.ctx();
    let (tail_text, color) = tail(pair, state);
    let tail = fit(ctx, &tail_text, color, room);
    let names = fit(ctx, &names(pair), TEXT, room - tail.size().x);
    if names.elided && matches!(state, RowState::Set | RowState::Failed) {
        let mark = fit(ctx, tail_text.trim_start(), color, room);
        painter.galley(pos2(left, middle - mark.size().y / 2.0), mark, color);
        return;
    }
    let tail_left = left + names.size().x;
    painter.galley(pos2(left, middle - names.size().y / 2.0), names, TEXT);
    painter.galley(pos2(tail_left, middle - tail.size().y / 2.0), tail, color);
}

/// What follows a pair's names, and its color: the win rate (or "few games"), or for a moment
/// after a click "Set" or "Couldn't set".
fn tail(pair: &SpellPair, state: RowState) -> (String, Color32) {
    match state {
        RowState::Set => (" Set".into(), SET),
        RowState::Failed => (" Couldn't set".into(), INK),
        // A win rate of 0 is no number: too few games, as on a "?" card.
        _ if pair.win_rate > 0.0 => (format!(" {}", percent(pair.win_rate)), SUB),
        _ => (" few games".into(), SUB),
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
        break_anywhere: false,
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
    use crate::theme::{BUTTON, BUTTON_PRESSED, SET};
    use RowState::{Failed, Hover, Pressed, Rest, Set};
    use augur_core::icons::Icons;
    use augur_core::lobby::SpellPair;
    use egui::epaint::TextShape;
    use egui::{Context, RawInput, Shape, UiBuilder, ViewportId};
    use std::collections::BTreeMap;

    fn spells(pairs: usize) -> LobbySpells {
        let pair = SpellPair { spells: [4, 32], names: ["Flash".into(), "Mark".into()], win_rate: 52.1 };
        LobbySpells { champion: "Annie".into(), pairs: vec![pair; pairs] }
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
        for spells in [annie(), long, spells(1)] {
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
                }
            }
        }
    }

    #[test]
    fn a_row_under_the_pointer_gets_a_quiet_ground_and_a_pressed_one_a_lighter_one() {
        let (shapes, rows, _) =
            run(&annie(), Layout::Panel, &[Hover, Rest, Pressed], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let g = grounds(&shapes);
        assert_eq!(g.len(), 3, "the window's ground and two rows'");
        assert_eq!(g[0].fill, BG);
        assert_eq!((g[1].rect, g[1].fill), (rows[0], BUTTON), "what lights up is what a click hits");
        assert_eq!((g[2].rect, g[2].fill), (rows[2], BUTTON_PRESSED));
        assert!(g[1..].iter().all(|r| r.corner_radius.nw == 6));
    }

    #[test]
    fn rows_at_rest_set_or_failed_have_no_ground() {
        let (shapes, _, _) =
            run(&annie(), Layout::Panel, &[Set, Failed, Rest], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        assert_eq!(grounds(&shapes).len(), 1, "the window's ground only");
    }

    #[test]
    fn set_and_couldn_t_set_take_the_rate_s_place() {
        let (shapes, _, _) =
            run(&annie(), Layout::Panel, &[Set, Failed, Rest], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        assert_eq!(
            words(&shapes),
            vec![
                ("Best spells · Annie", TEXT),
                ("Flash + Clarity", TEXT),
                (" Set", SET),
                ("Flash + Ghost", TEXT),
                (" Couldn't set", INK),
                ("Flash + Mark", TEXT),
                (" 50.0%", SUB),
            ]
        );
        // Each tail starts where its names end, on the same middle.
        let t = texts(&shapes);
        let middle = |t: &TextShape| t.pos.y + t.galley.size().y / 2.0;
        for pair in t[1..].chunks(2) {
            assert!((pair[1].pos.x - (pair[0].pos.x + pair[0].galley.size().x)).abs() < 0.01);
            assert!((middle(pair[0]) - middle(pair[1])).abs() < 0.01);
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
        assert!(t[2].pos.x + t[2].galley.size().x <= WIDTH - PAD + 0.01);
    }

    #[test]
    fn a_mark_with_no_room_for_the_whole_names_takes_the_line() {
        let mut long = annie();
        long.pairs[1].names = ["Flash".into(), "Clarity".repeat(6)];
        let (shapes, _, _) = run(&long, Layout::Panel, &[Rest, Failed], &mut icons_for(&[]), Pos2::ZERO, 1.0);
        let w = words(&shapes);
        assert_eq!(w[3], ("Couldn't set", INK), "alone, without its leading space");
        assert_eq!(w[4], ("Flash + Mark", TEXT));
        assert!((texts(&shapes)[3].pos.x - PAD).abs() < 0.01, "from where the names start");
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
}
