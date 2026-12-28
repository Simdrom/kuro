//! Poster tile layout.

use super::*;

// Posters

pub(super) fn tile(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item, style: Style) {
    let p = app.p;
    let m = &item.media;
    let id = ui.scope_id().with(("tile", m.media_ref()));
    let r = ui.interact(rect, id, Sense::click());
    let title = m.display_title(app.s.title_language).to_owned();
    let name = a11y_name(app, item);
    widgets::label_a11y(&r, Role::Button, &name);
    let poster = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width() * 1.45));
    app.tex.paint(ui, &p, &app.bg, m.cover.as_deref(), poster, 10);
    let pt = ui.painter().clone();
    if crate::ui::is_open(app, m.media_ref()) || r.has_focus() {
        let s = Stroke::new(3.0, p.tint);
        pt.rect_stroke(poster, p.round(10), s, StrokeKind::Inside);
    }
    if let Some(e) = &item.entry {
        let shape = app.s.poster_progress;
        let color = status_fill(app, e.status);
        let bottom = poster.bottom() - 8.0;
        let with_bar = matches!(shape, PosterProgress::Bar | PosterProgress::Both);
        if with_bar {
            let at = pos2(poster.left() + 8.0, bottom - 5.0);
            let b = Rect::from_min_size(at, vec2((poster.width() - 16.0).max(1.0), 5.0));
            pt.rect_filled(b.expand(1.5), p.round(4), Color32::from_black_alpha(150));
            let track = Color32::from_white_alpha(90);
            widgets::bar(&pt, b, e.fraction().unwrap_or(0.0), color, track);
        }
        if matches!(shape, PosterProgress::Badge | PosterProgress::Both) {
            let y = bottom - if with_bar { 32.0 } else { 20.0 };
            let mine = matches!(style, Style::Mine { .. }) || poster.width() < 130.0;
            let text = if mine { progress_text(e) } else { format::status(e.status, m.kind).to_owned() };
            let at = pos2(poster.left() + 8.0, y);
            pill(&ui.painter_at(poster), at, format::status_icon(e.status), &text, color, WHITE);
        }
    }
    let mut top = poster.top() + 8.0;
    if let Some(n) = item.rank {
        pill(&pt, pos2(poster.left() + 8.0, top), "", &format!("#{n}"), p.fill, WHITE);
        top += 24.0;
    }
    if app.s.poster_scores {
        let own = item.entry.as_ref().filter(|_| app.s.score_display != ScoreDisplay::Average);
        let s = own.and_then(|e| my_score(e)).or_else(|| m.mean_score.map(|s| decimal(s, 2)));
        if let Some(s) = s {
            pill(&pt, pos2(poster.left() + 8.0, top), icons::STAR, &s, p.yellow, p.on_yellow);
        }
    }
    let at = pos2(poster.left() + 2.0, poster.bottom() + 5.0);
    paint_text(ui, at, &title, theme::semibold(12.0), p.text, poster.width() - 4.0, 2);

    let mut hit = false;
    let addable = item.entry.as_ref().is_none_or(|e| can_add(e));
    if ui.rect_contains_pointer(rect) && addable {
        let c = pos2(poster.right() - 22.0, poster.bottom() - 26.0);
        let b = ui.interact(Rect::from_center_size(c, vec2(32.0, 32.0)), id.with("add"), Sense::click());
        let label = if item.entry.is_some() { t("Add one") } else { t("Add to list") };
        widgets::label_a11y(&b, Role::Button, &format!("{label}: {title}"));
        pt.circle_filled(c, 15.0, p.fill);
        pt.text(c, Align2::CENTER_CENTER, icons::PLUS, theme::icon(17.0), WHITE);
        let b = b.on_hover_text(label);
        hit = b.hovered();
        if b.clicked() {
            let a = if item.entry.is_some() { Act::Step(m.clone(), 1) } else { Act::Edit(m.clone()) };
            app.act(a);
        }
    }
    finish(app, &r, item, hit);
}
