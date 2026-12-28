//! Card layouts for personal lists and discovery.

use super::*;

// Cards

pub(super) fn card(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item, show_status: bool) {
    let p = app.p;
    let m = &item.media;
    let Some(e) = item.entry.clone() else { return browse_card(app, ui, rect, item) };
    let id = ui.scope_id().with(("card", m.media_ref()));
    let r = ui.interact(rect, id, Sense::click_and_drag());
    let name = a11y_name(app, item);
    widgets::label_a11y(&r, Role::Button, &name);
    let dx = swipe(app, ui, rect, p.round(12), &r, m);
    let shown = rect.translate(vec2(dx, 0.0));
    let cover = (rect.width() * 0.32).clamp(84.0, 112.0);
    let pic = card_base(app, ui, rect, shown, &r, m, cover);
    let title = m.display_title(app.s.title_language).to_owned();
    let fill = status_fill(app, e.status);
    if let Some(s) = score_text(app, &e) {
        pill(&ui.painter_at(rect), pic.min + vec2(7.0, 7.0), icons::STAR, &s, p.yellow, p.on_yellow);
    }

    let x = pic.right() + 14.0;
    let right = shown.right() - 14.0;
    let w = (right - x).max(1.0);
    let mut y = shown.top() + 11.0;
    if show_status {
        let s = format::status(e.status, m.kind).to_uppercase();
        y += paint_text(ui, pos2(x, y), &s, theme::semibold(10.5), p.status(e.status), w, 1).y;
    }
    y += paint_text(ui, pos2(x, y), &title, theme::semibold(14.5), p.text, w, 2).y + 2.0;
    let airing = airing_text(m);
    let (sub, color) = match &airing {
        Some(a) => (a.clone(), p.tint),
        None => (format!("{} · {}", when(m), format::format(m.format)), p.dim),
    };
    y += paint_text(ui, pos2(x, y), &sub, theme::regular(12.0), color, w, 1).y + 1.0;

    let buttons = shown.bottom() - 40.0;
    let bar_y = buttons - 13.0;
    let line = bar_y - 19.0;
    if y + 16.0 <= line && !m.genres.is_empty() {
        paint_text(ui, pos2(x, y), &m.genres.join(", "), theme::regular(11.5), p.faint, w, 1);
    }
    // Progress: count on the left, what is left to see on the right.
    let count = if m.kind == MediaKind::Manga {
        format!("{}   {}", tf("Vol {}", &[&volume_text(&e)]), tf("Ch {}", &[&progress_text(&e)]))
    } else {
        progress_text(&e)
    };
    let note = if e.repeating {
        Some((t("Repeat").to_owned(), p.dim))
    } else {
        behind(&e).map(|n| (tf("{} behind", &[&n]), p.orange))
    };
    let mut room = w;
    if let Some((text, color)) = note {
        let g = widgets::galley(ui, &text, theme::semibold(11.5), color, w * 0.5, 1);
        room -= g.size().x + 8.0;
        ui.painter().galley(pos2(right - g.size().x, line + 1.0), g, color);
    }
    paint_text(ui, pos2(x, line), &count, theme::semibold(12.5), p.text, room, 1);
    let b = Rect::from_min_size(pos2(x, bar_y), vec2(w, 5.0));
    let color = if e.status == ListStatus::Current { p.tint } else { fill };
    widgets::bar(ui.painter(), b, e.fraction().unwrap_or(0.0), color, p.raised);

    let mut hit = false;
    if dx == 0.0 {
        let edit = app.s.show_edit_button;
        let cy = buttons + 15.0;
        let mut rx = right - 13.0;
        if edit {
            let (c, h) = spot(ui, &p, id, pos2(rx, cy), icons::PENCIL_SIMPLE, t("Edit"), &title);
            hit |= h;
            if c {
                app.act(Act::Edit(m.clone()));
            }
            rx -= 34.0;
        }
        if e.progress > 0 {
            let (c, h) = spot(ui, &p, id, pos2(rx, cy), icons::MINUS, t("Remove one"), &title);
            hit |= h;
            if c {
                app.act(Act::Step(m.clone(), -1));
            }
            rx -= 34.0;
        }
        let room = (rx + 13.0 - x).max(40.0);
        if can_add(&e) {
            let label = format!("{}: {title}", t("Add one"));
            let strong = e.status == ListStatus::Current;
            let (c, h, _) =
                solid(ui, &p, id, pos2(x, buttons), room, icons::PLUS, &next_label(&e), &label, strong);
            hit |= h;
            if c {
                app.act(Act::Step(m.clone(), 1));
            }
        } else {
            let text = format::status(e.status, m.kind);
            let pt = ui.painter();
            let font = theme::icon_fill(14.0);
            pt.text(
                pos2(x + 8.0, cy),
                Align2::CENTER_CENTER,
                format::status_icon(e.status),
                font,
                p.status(e.status),
            );
            paint_text(
                ui,
                pos2(x + 20.0, cy - 8.0),
                text,
                theme::semibold(12.5),
                p.status(e.status),
                room - 20.0,
                1,
            );
        }
    }
    finish(app, &r, item, hit);
}

pub(super) fn browse_card(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item) {
    let p = app.p;
    let m = &item.media;
    let id = ui.scope_id().with(("card", m.media_ref()));
    let r = ui.interact(rect, id, Sense::click());
    let name = a11y_name(app, item);
    widgets::label_a11y(&r, Role::Button, &name);
    let cover = (rect.width() * 0.33).clamp(92.0, 140.0);
    let pic = card_base(app, ui, rect, rect, &r, m, cover);
    let title = m.display_title(app.s.title_language).to_owned();
    if let Some(n) = item.rank {
        pill(ui.painter(), pic.min + vec2(7.0, 7.0), "", &format!("#{n}"), p.fill, WHITE);
    }
    let x = pic.right() + 14.0;
    let w = (rect.right() - 14.0 - x).max(1.0);
    let mut y = rect.top() + 11.0;
    y += paint_text(ui, pos2(x, y), &title, theme::semibold(14.5), p.text, w, 2).y + 1.0;
    let meta = format!("{} · {}", format::format(m.format), format::length(m));
    y += paint_text(ui, pos2(x, y), &meta, theme::regular(12.0), p.dim, w, 1).y;
    let airing = airing_text(m);
    let color = if airing.is_some() { p.tint } else { p.dim };
    let date = airing
        .or_else(|| m.start.map(format::month))
        .unwrap_or_else(|| format::release(m.release, m.kind).into());
    y += paint_text(ui, pos2(x, y), &date, theme::regular(12.0), color, w, 1).y + 3.0;

    let bottom = rect.bottom() - 40.0;
    // Community numbers sit on the button line, so the text above can grow.
    let score = m.mean_score.map_or("–".into(), |s| decimal(s, 2));
    let members = m.members.map_or("–".into(), number);
    let cy = bottom + 15.0;
    let g1 = widgets::galley(ui, &score, theme::semibold(12.5), p.text, 999.0, 1);
    let g2 = widgets::galley(ui, &members, theme::regular(12.0), p.dim, 999.0, 1);
    let mut rx = rect.right() - 14.0;
    let both = g1.size().x + g2.size().x + 54.0;
    let main = item.entry.as_ref().map_or(t("Add"), |e| format::status(e.status, m.kind));
    let main = widgets::galley(ui, main, theme::semibold(12.5), p.text, 999.0, 1).size().x + 42.0;
    if w - both > main {
        rx -= g2.size().x;
        ui.painter().galley(pos2(rx, cy - g2.size().y / 2.0), g2, p.dim);
        ui.painter().text(pos2(rx - 11.0, cy), Align2::CENTER_CENTER, icons::USERS, theme::icon(13.0), p.dim);
        rx -= 32.0;
    }
    rx -= g1.size().x;
    ui.painter().galley(pos2(rx, cy - g1.size().y / 2.0), g1, p.text);
    ui.painter().text(
        pos2(rx - 10.0, cy),
        Align2::CENTER_CENTER,
        icons::STAR,
        theme::icon_fill(13.0),
        p.yellow,
    );
    rx -= 26.0;

    let room = bottom - 8.0 - y;
    let lines = (room / 16.0).floor().max(0.0) as usize;
    let text = match &m.synopsis {
        Some(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        None => m.genres.join(", "),
    };
    if lines > 0 && !text.is_empty() {
        paint_text(ui, pos2(x, y), &text, theme::regular(12.0), p.faint, w, lines.min(5));
    }

    let mut hit = false;
    let room = (rx - x).max(40.0);
    match &item.entry {
        Some(e) => {
            let fill = status_fill(app, e.status);
            let text = format::status(e.status, m.kind);
            let at = pos2(x, bottom + 4.0);
            let fits =
                widgets::galley(ui, text, theme::semibold(11.5), WHITE, 999.0, 1).size().x + 30.0 <= room;
            let text = if fits { text.to_owned() } else { progress_text(e) };
            pill(&ui.painter_at(rect), at, format::status_icon(e.status), &text, fill, WHITE);
        }
        None => {
            let label = format!("{}: {title}", t("Add to list"));
            let (c, h, _) = solid(ui, &p, id, pos2(x, bottom), room, icons::PLUS, t("Add"), &label, false);
            hit |= h;
            if c {
                app.act(Act::Edit(m.clone()));
            }
        }
    }
    finish(app, &r, item, hit);
}
