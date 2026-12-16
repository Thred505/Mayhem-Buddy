//! Test only: `paint_at`, `title` and `track_line` exactly as they were before the pick block came,
//! so the tests can prove the fight's tracker still paints today's shapes, to the bit.

use super::*;

pub(super) fn paint_at(
    painter: &Painter,
    combo: &Combo,
    s: Scale,
    at: Option<(i32, i32)>,
    icons: &mut ItemIcons,
) {
    let width = s.len(place::COMBO_WIDTH);
    let body = fonts::strong(s.text(BODY));
    let tip = combo.tip.as_ref().map(|t| balance(t, width, measure(painter, &body)));
    let p = place::combo_at(combo, tip.as_ref().map_or(0, |t| t.lines().count()), s, at);
    painter.add(Shape::mesh(shade(p.shade)));
    title(painter, combo, &p, s);
    if let (Some(track), Some(rect)) = (&combo.track, p.track) {
        let line = track_line(painter, track, rect, s);
        outlined_at(painter, &line, rect.min, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let (Some(text), Some(rect), Some(rule)) = (&combo.condition, p.condition, p.rule) {
        margin_rule(painter, rule, s);
        let (font, slant) = fonts::strong_italic(painter.ctx(), s.text(BODY));
        let text = cut(text, rect.width(), measure(painter, &font));
        let format = TextFormat { italics: slant, ..sans(font, CONDITION, rect.height()) };
        let line = painter.layout_job(LayoutJob::single_section(text, format));
        outlined_at(painter, &line, rect.min, Some(CONDITION), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let (Some(tip), Some(rect)) = (tip, p.tip) {
        let row = s.row(place::COMBO_LINE, BODY);
        let lines = painter.layout_job(LayoutJob::single_section(tip, sans(body.clone(), TEXT, row)));
        outlined_at(painter, &lines, rect.min, Some(TEXT), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    let items = if p.rows.is_empty() { &combo.items[..] } else { &[] };
    for (k, item) in items.iter().enumerate() {
        let (Some(at), texture) = (p.icons.get(k), icons.texture(painter.ctx(), item.id)) else { continue };
        if let Some(texture) = texture {
            icon(painter, *at, texture, CORNER, s);
        }
        if let Some(rect) = p.names.get(k) {
            let rect = if texture.is_some() { *rect } else { Rect::from_min_max(at.min, rect.max) };
            let count = (combo.count(k) > 1).then(|| format!(" ×{}", combo.count(k)));
            let room = rect.width() - count.as_deref().map_or(0.0, measure(painter, &body));
            let name = cut(&item.name, room, measure(painter, &body));
            let mut job = LayoutJob::single_section(name, sans(body.clone(), TEXT, rect.height()));
            if let Some(count) = &count {
                job.append(count, 0.0, sans(body.clone(), QUIET, rect.height()));
            }
            let line = painter.layout_job(job);
            let ink = count.is_none().then_some(TEXT);
            outlined_at(painter, &line, rect.min, ink, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
        }
    }
    if let Some(rect) = p.destiny {
        let font = fonts::strong(s.text(LABEL));
        let label =
            painter.layout_job(LayoutJob::single_section(DESTINY.into(), sans(font, QUIET, rect.height())));
        outlined_at(painter, &label, rect.min, Some(QUIET), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    for (row, at) in combo.rows.iter().zip(&p.rows) {
        path_row(painter, row, at, s, icons, false);
    }
}

fn title(painter: &Painter, combo: &Combo, p: &ComboPlace, s: Scale) {
    let font = fonts::brush(s.text(TITLE));
    let indent = if combo.star { s.len(STAR_TEXT) } else { 0.0 };
    let text = cut(&combo.title, p.title.width() - indent, measure(painter, &font));
    let galley = painter.layout_no_wrap(text, font, INK);
    let at = pos2(p.title.left() + indent, p.title.center().y - galley.size().y / 2.0);
    outlined_at(painter, &galley, at, Some(INK), HAND_OUTLINE, (TILT.to_radians(), Align2::LEFT_CENTER), s);
    if combo.star {
        let center = pos2(p.title.left(), p.title.center().y) + STAR_AT * s.len(1.0);
        star(painter, center, STAR, INK, TITLE_STAR, s);
    }
}

fn track_line(painter: &Painter, track: &Track, rect: Rect, s: Scale) -> Arc<Galley> {
    let row = rect.height();
    let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
    let big = |p: Progress| sans(fonts::strong(s.text(NUMBER)), progress_color(p), row);
    let job = |parts: &[(&str, &TextFormat)]| {
        let mut job = LayoutJob::default();
        for (text, format) in parts {
            job.append(text, 0.0, (*format).clone());
        }
        painter.layout_job(job)
    };
    match track {
        Track::Stat { label, now, target, progress } => {
            job(&[(&format!("{label} "), &quiet), (now, &big(*progress)), (&format!(" / {target}"), &quiet)])
        }
        Track::Needs { picks, progress } => {
            let big = big(*progress);
            let line = |k: usize| {
                let mut parts: Vec<(String, &TextFormat)> = vec![("needs ".into(), &quiet)];
                for (i, pick) in picks[..k].iter().enumerate() {
                    if i > 0 {
                        parts.push((", ".into(), &quiet));
                    }
                    parts.push((pick.clone(), &big));
                }
                if k < picks.len() {
                    parts.push(("…".into(), &quiet));
                }
                job(&parts.iter().map(|(t, f)| (t.as_str(), *f)).collect::<Vec<_>>())
            };
            match (1..=picks.len()).rev().map(line).find(|g| g.size().x <= rect.width()) {
                Some(fits) => fits,
                None => match picks.first() {
                    Some(first) => {
                        let width = rect.width() - measure(painter, &quiet.font_id)("needs ");
                        let first = cut(first, width, measure(painter, &big.font_id));
                        job(&[("needs ", &quiet), (&first, &big)])
                    }
                    None => job(&[("needs", &quiet)]),
                },
            }
        }
    }
}
