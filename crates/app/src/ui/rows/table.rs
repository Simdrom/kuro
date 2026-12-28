//! Responsive table layout.

use super::*;

// Table

const TABLE_ROW: f32 = 60.0;

/// Never shorter than the cover it shows.
pub(super) fn table_row_height(p: &theme::Palette) -> f32 {
    p.space(TABLE_ROW).max(52.0)
}
const TITLE_MIN: f32 = 230.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Col {
    Rank,
    Title,
    Status,
    Progress,
    MyScore,
    Average,
    Next,
    Format,
    Release,
    Length,
    Members,
    Genres,
    Updated,
    Actions,
}

impl Col {
    fn width(self) -> f32 {
        match self {
            Self::Rank => 46.0,
            Self::Title => TITLE_MIN,
            Self::Status => 128.0,
            Self::Progress => 190.0,
            Self::MyScore | Self::Average => 84.0,
            Self::Next => 148.0,
            Self::Format => 100.0,
            Self::Release => 128.0,
            Self::Length => 118.0,
            Self::Members => 100.0,
            Self::Genres => 220.0,
            Self::Updated => 120.0,
            Self::Actions => 46.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Rank => "#",
            Self::Title => t("Title"),
            Self::Status => t("Status"),
            Self::Progress => t("Progress"),
            Self::MyScore => t("My score"),
            Self::Average => t("Average"),
            Self::Next => t("Next episode"),
            Self::Format => t("Format"),
            Self::Release => t("Release date"),
            Self::Length => t("Length"),
            Self::Members => t("Members"),
            Self::Genres => t("Genres"),
            Self::Updated => t("Last updated"),
            Self::Actions => "",
        }
    }

    fn sort(self) -> Option<SortKey> {
        Some(match self {
            Self::Title => SortKey::Title,
            Self::Progress => SortKey::Progress,
            Self::MyScore => SortKey::MyScore,
            Self::Average => SortKey::MeanScore,
            Self::Next => SortKey::NextEpisode,
            Self::Release => SortKey::ReleaseDate,
            Self::Updated => SortKey::Updated,
            _ => return None,
        })
    }
}

/// The columns that fit, most useful first, in display order.
pub(super) fn table_columns(avail: f32, style: Style, kind: MediaKind, ranked: bool) -> Vec<(Col, f32)> {
    use Col as C;
    let anime = kind == MediaKind::Anime;
    // (column, priority): low numbers are kept longest.
    let wanted: Vec<(Col, u8)> = match style {
        Style::Mine { show_status } => vec![
            (C::Title, 0),
            (C::Status, if show_status { 2 } else { u8::MAX }),
            (C::Progress, 1),
            (C::MyScore, 3),
            (C::Average, 4),
            (C::Next, if anime { 5 } else { u8::MAX }),
            (C::Format, 7),
            (C::Release, 6),
            (C::Genres, 9),
            (C::Updated, 8),
            (C::Actions, 0),
        ],
        Style::Browse => vec![
            (C::Rank, if ranked { 0 } else { u8::MAX }),
            (C::Title, 0),
            (C::Average, 1),
            (C::Status, 2),
            (C::Next, if anime { 3 } else { u8::MAX }),
            (C::Format, 4),
            (C::Length, 6),
            (C::Release, 5),
            (C::Members, 7),
            (C::Genres, 8),
            (C::Actions, 0),
        ],
    };
    let mut order: Vec<(Col, u8)> = wanted.iter().copied().filter(|c| c.1 != u8::MAX).collect();
    order.sort_by_key(|c| c.1);
    let mut left = avail - 20.0;
    let mut kept = Vec::new();
    for (c, prio) in order {
        if prio == 0 || left >= c.width() {
            left -= c.width();
            kept.push(c);
        } else {
            // A less useful column must not take the place of this one.
            break;
        }
    }
    let spare = left.max(0.0);
    wanted
        .into_iter()
        .filter(|c| kept.contains(&c.0))
        .map(|(c, _)| {
            (c, if c == C::Title { (TITLE_MIN + spare).min(TITLE_MIN + left).max(60.0) } else { c.width() })
        })
        .collect()
}

pub(super) fn table_header(app: &mut App, ui: &mut Ui, avail: f32, cols: &[(Col, f32)], sortable: bool) {
    let p = app.p;
    let (bar, _) = ui.allocate_exact_size(vec2(avail, 30.0), Sense::hover());
    let mut x = bar.left() + 10.0;
    for (c, w) in cols {
        let cell = Rect::from_min_size(pos2(x, bar.top()), vec2(*w, 30.0));
        x += w;
        if c.label().is_empty() {
            continue;
        }
        let sort = c.sort().filter(|_| sortable);
        let on = sort.is_some_and(|s| s == app.s.sort);
        let color = if on { p.tint } else { p.dim };
        let g = widgets::galley(ui, c.label(), theme::semibold(12.0), color, w - 22.0, 1);
        let end = cell.left() + g.size().x;
        ui.painter().galley(pos2(cell.left(), cell.center().y - g.size().y / 2.0), g, color);
        let Some(s) = sort else { continue };
        if on {
            let icon = if app.s.sort_asc { icons::CARET_UP } else { icons::CARET_DOWN };
            ui.painter().text(
                pos2(end + 10.0, cell.center().y),
                Align2::CENTER_CENTER,
                icon,
                theme::icon(12.0),
                color,
            );
        }
        let r = ui.interact(
            cell.shrink2(vec2(0.0, 2.0)),
            ui.scope_id().with(("sort", c.label())),
            Sense::click(),
        );
        widgets::label_a11y(&r, Role::Button, &format!("{}: {}", t("Sort by"), c.label()));
        if r.has_focus() {
            ui.painter().rect_stroke(cell, p.rad(4), Stroke::new(2.0, p.tint), StrokeKind::Inside);
        }
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.sort_by(s);
        }
    }
    ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, p.line));
}

pub(super) fn table_row(
    app: &mut App,
    ui: &mut Ui,
    rect: Rect,
    item: &Item,
    cols: &[(Col, f32)],
    index: usize,
) {
    let p = app.p;
    let m = &item.media;
    let id = ui.scope_id().with(("row", m.media_ref()));
    let r = ui.interact(rect, id, Sense::click_and_drag());
    let name = a11y_name(app, item);
    widgets::label_a11y(&r, Role::Button, &name);
    let round = p.round(8);
    let dx = if item.entry.is_some() { swipe(app, ui, rect, round, &r, m) } else { 0.0 };
    let shown = rect.translate(vec2(dx, 0.0));
    let open = crate::ui::is_open(app, m.media_ref());
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if open {
        theme::blend(p.card, p.tint, 0.14)
    } else if hovered {
        p.hover
    } else if index.is_multiple_of(2) {
        theme::blend(p.bg, p.card, 0.6)
    } else {
        p.bg
    };
    ui.painter_at(rect).rect_filled(shown, round, fill);
    if r.has_focus() {
        ui.painter().rect_stroke(shown.shrink(1.0), round, Stroke::new(2.0, p.tint), StrokeKind::Inside);
    }
    let title = m.display_title(app.s.title_language).to_owned();
    let cy = shown.center().y;
    let mut x = shown.left() + 10.0;
    let mut hit = false;
    for (c, w) in cols {
        let at = x;
        x += w;
        let room = w - 12.0;
        let text = |ui: &Ui, s: &str, color: Color32| {
            let g = widgets::galley(ui, s, theme::regular(13.0), color, room, 1);
            let y = cy - g.size().y / 2.0;
            ui.painter().galley(pos2(at, y), g, color);
        };
        match c {
            Col::Rank => {
                let n = item.rank.map(|n| n.to_string()).unwrap_or_default();
                let g = widgets::galley(ui, &n, theme::bold(14.0), p.tint, room, 1);
                ui.painter().galley(pos2(at, cy - g.size().y / 2.0), g, p.tint);
            }
            Col::Title => {
                let pic = Rect::from_center_size(pos2(at + 18.0, cy), vec2(34.0, 48.0));
                app.tex.paint(ui, &p, &app.bg, m.cover.as_deref(), pic, 5);
                let tx = pic.right() + 10.0;
                let tw = (at + w - 12.0 - tx).max(1.0);
                let sub = match (&m.title_english, airing_text(m)) {
                    (_, Some(a)) if !cols.iter().any(|c| c.0 == Col::Next) => a,
                    (Some(en), _) if *en != title => en.clone(),
                    _ => format!("{} · {}", format::format(m.format), format::length(m)),
                };
                paint_text(ui, pos2(tx, cy - 18.0), &title, theme::semibold(13.5), p.text, tw, 1);
                paint_text(ui, pos2(tx, cy + 2.0), &sub, theme::regular(12.0), p.dim, tw, 1);
            }
            Col::Status => {
                if let Some(e) = &item.entry {
                    let s = format::status(e.status, m.kind);
                    let fill = status_fill(app, e.status);
                    let cell = Rect::from_min_size(pos2(at, shown.top()), vec2(room, table_row_height(&p)));
                    let icon = format::status_icon(e.status);
                    pill(&ui.painter_at(cell), pos2(at, cy - 10.0), icon, s, fill, WHITE);
                }
            }
            Col::Progress => {
                let Some(e) = &item.entry else { continue };
                let label = if m.kind == MediaKind::Manga {
                    tf("Ch {}", &[&progress_text(e)])
                } else {
                    progress_text(e)
                };
                let tw = room - 68.0;
                paint_text(ui, pos2(at, cy - 17.0), &label, theme::semibold(12.5), p.text, tw, 1);
                let b = Rect::from_min_size(pos2(at, cy + 6.0), vec2(tw.max(1.0), 5.0));
                let color = if e.status == ListStatus::Current { p.tint } else { status_fill(app, e.status) };
                widgets::bar(ui.painter(), b, e.fraction().unwrap_or(0.0), color, p.raised);
                if dx != 0.0 {
                    continue;
                }
                if e.progress > 0 {
                    let (c, h) =
                        spot(ui, &p, id, pos2(at + tw + 20.0, cy), icons::MINUS, t("Remove one"), &title);
                    hit |= h;
                    if c {
                        app.act(Act::Step(m.clone(), -1));
                    }
                }
                if can_add(e) {
                    let (c, h) =
                        spot(ui, &p, id, pos2(at + tw + 52.0, cy), icons::PLUS, t("Add one"), &title);
                    hit |= h;
                    if c {
                        app.act(Act::Step(m.clone(), 1));
                    }
                }
            }
            Col::MyScore => {
                let s = item.entry.as_ref().and_then(|e| my_score(e));
                if let Some(s) = s {
                    pill(ui.painter(), pos2(at, cy - 10.0), icons::STAR, &s, p.yellow, p.on_yellow);
                } else {
                    text(ui, "–", p.faint);
                }
            }
            Col::Average => text(ui, &m.mean_score.map_or("–".into(), |s| decimal(s, 2)), p.text),
            Col::Next => match airing_text(m) {
                Some(a) => {
                    text(ui, &a, p.tint);
                    if let Some(n) = item.entry.as_ref().and_then(|e| behind(e)) {
                        let s = tf("{} behind", &[&n]);
                        paint_text(ui, pos2(at, cy + 9.0), &s, theme::semibold(11.0), p.orange, room, 1);
                    }
                }
                None => text(ui, "–", p.faint),
            },
            Col::Format => text(ui, format::format(m.format), p.dim),
            Col::Release => text(ui, &when(m), p.dim),
            Col::Length => text(ui, &format::length(m), p.dim),
            Col::Members => text(ui, &m.members.map_or("–".into(), number), p.dim),
            Col::Genres => text(ui, &m.genres.join(", "), p.dim),
            Col::Updated => {
                let s = item.entry.as_ref().map(|e| format::day(e.updated_at)).unwrap_or_default();
                text(ui, &s, p.dim);
            }
            Col::Actions => {
                let (icon, label) = if item.entry.is_some() {
                    (icons::PENCIL_SIMPLE, t("Edit"))
                } else {
                    (icons::PLUS, t("Add to list"))
                };
                let (c, h) = spot(ui, &p, id, pos2(at + 17.0, cy), icon, label, &title);
                hit |= h;
                if c {
                    app.act(Act::Edit(m.clone()));
                }
            }
        }
    }
    finish(app, &r, item, hit);
}
