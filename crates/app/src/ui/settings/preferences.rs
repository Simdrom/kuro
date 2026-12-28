//! General, lists, notifications, gestures and appearance settings.

use super::*;

pub(super) fn general(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let s = &mut app.s;
    section(ui, &p, t("Language"));
    card(ui, &p, |ui| {
        let current = LANGUAGES.iter().position(|l| l.code == s.language);
        let mut v = current;
        let mut options = vec![None];
        options.extend((0..LANGUAGES.len()).map(Some));
        if select_row(ui, &p, icons::TRANSLATE, t("Interface language"), &mut v, &options, |i| {
            i.map_or(t("System"), |i| LANGUAGES[i].name).to_owned()
        }) {
            s.language = v.map(|i| LANGUAGES[i].code.to_owned()).unwrap_or_default();
        }
        separator(ui, &p);
        let all = [TitleLanguage::Romaji, TitleLanguage::English, TitleLanguage::Native];
        let label = t("Title language");
        select_row(ui, &p, icons::TEXT_AA, label, &mut s.title_language, &all, |v| {
            format::title_language(v).into()
        });
        separator(ui, &p);
        let label = t("Time format");
        select_row(ui, &p, icons::CLOCK, label, &mut s.clock_12h, &[false, true], |twelve| {
            format::hour_minute(21, 0, twelve)
        });
        separator(ui, &p);
        let mut zones = vec![String::new()];
        zones.extend(format::ZONES.iter().map(|z| (*z).to_owned()));
        if !zones.contains(&s.time_zone) {
            zones.push(s.time_zone.clone());
        }
        let mut v = zones.iter().position(|z| *z == s.time_zone).unwrap_or(0);
        let idx: Vec<usize> = (0..zones.len()).collect();
        let label = t("Time zone");
        if select_row(ui, &p, icons::CLOCK, label, &mut v, &idx, |i| {
            if zones[i].is_empty() { t("System").to_owned() } else { zones[i].replace('_', " ") }
        }) {
            s.time_zone.clone_from(&zones[v]);
        }
    });
    section(ui, &p, t("Windows"));
    card(ui, &p, |ui| {
        toggle_row(ui, &p, icons::PLAY, t("Start with Windows"), &mut s.autostart);
        separator(ui, &p);
        toggle_row(
            ui,
            &p,
            icons::TRAY_ARROW_DOWN,
            t("Keep running in the tray when closed"),
            &mut s.close_to_tray,
        );
    });
}

pub(super) fn lists(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let s = &mut app.s;
    section(ui, &p, t("Lists"));
    card(ui, &p, |ui| {
        row(ui, &p, icons::BOOKS, t("My List"), |ui| {
            crate::ui::rows::layout_switch(ui, &p, &mut s.list_layout)
        });
        separator(ui, &p);
        row(ui, &p, icons::MAGNIFYING_GLASS, t("Seasonal, ranking and search"), |ui| {
            crate::ui::rows::layout_switch(ui, &p, &mut s.browse_layout);
        });
        separator(ui, &p);
        let label = t("Scores");
        select_row(ui, &p, icons::STAR, label, &mut s.score_display, &ScoreDisplay::ALL, |v| {
            format::score_display(v).into()
        });
        separator(ui, &p);
        toggle_row(ui, &p, icons::PENCIL_SIMPLE, t("Show edit button"), &mut s.show_edit_button);
        separator(ui, &p);
        toggle_row(ui, &p, icons::CLOCK, t("Show when an entry was updated"), &mut s.show_updated);
        separator(ui, &p);
        toggle_row(ui, &p, icons::EYE_SLASH, t("Show adult titles"), &mut s.show_adult);
        separator(ui, &p);
        toggle_row(ui, &p, icons::WARNING, t("Ask before removing a title"), &mut s.confirm_delete);
    });
    section(ui, &p, t("Posters"));
    card(ui, &p, |ui| {
        widgets::wide_row(ui, &p, icons::IMAGE, t("Poster size"), |ui| {
            let r =
                ui.add(egui::Slider::new(&mut s.poster_width, 90.0..=240.0).step_by(10.0).show_value(false));
            r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, t("Poster size")));
        });
        separator(ui, &p);
        let label = t("Progress");
        select_row(ui, &p, icons::CHART_BAR, label, &mut s.poster_progress, &PosterProgress::ALL, |v| {
            format::poster_progress(v).into()
        });
        separator(ui, &p);
        toggle_row(ui, &p, icons::STAR, t("Show scores"), &mut s.poster_scores);
    });
    section(ui, &p, t("Title pages"));
    card(ui, &p, |ui| {
        toggle_row(ui, &p, icons::THUMBS_UP, t("Show recommendations"), &mut s.show_recommendations);
        separator(ui, &p);
        toggle_row(ui, &p, icons::NOTE, t("Show reviews"), &mut s.show_reviews);
        separator(ui, &p);
        toggle_row(ui, &p, icons::MUSIC_NOTES, t("Show openings and endings"), &mut s.show_themes);
        separator(ui, &p);
        let label = t("Find songs on");
        select_row(ui, &p, icons::MAGNIFYING_GLASS, label, &mut s.music, &MusicSearch::ALL, |v| {
            format::music(v).into()
        });
    });
}

pub(super) fn notifications(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let n = &mut app.s.notifications;
    section(ui, &p, t("Notifications"));
    card(ui, &p, |ui| {
        toggle_row(ui, &p, icons::BELL, t("Notifications"), &mut n.enabled);
        ui.add_enabled_ui(n.enabled, |ui| {
            separator(ui, &p);
            toggle_row(ui, &p, icons::PLAY, t("Every new episode"), &mut n.episodes);
            separator(ui, &p);
            toggle_row(ui, &p, icons::SPARKLE, t("Premieres"), &mut n.premieres);
            separator(ui, &p);
            ui.add_enabled_ui(n.premieres, |ui| {
                let days = [0, 1, 2, 3, 7, 14];
                let label = t("Warn before a premiere");
                select_row(ui, &p, icons::CALENDAR_BLANK, label, &mut n.premiere_days, &days, |d| match d {
                    0 => t("Off").to_owned(),
                    d => tf("{} days before", &[&d]),
                });
            });
            separator(ui, &p);
            toggle_row(ui, &p, icons::FLAG, t("Finales"), &mut n.finished);
            separator(ui, &p);
            toggle_row(
                ui,
                &p,
                icons::CALENDAR_BLANK,
                t("Include titles I plan to watch"),
                &mut n.include_planning,
            );
        });
    });
    section(ui, &p, t("Time"));
    card(ui, &p, |ui| {
        let delays = [0, 15, 30, 60, 120, 180, 360];
        let label = t("Delay after airing");
        select_row(ui, &p, icons::CLOCK, label, &mut n.delay_minutes, &delays, |m| match m {
            0 => t("None").to_owned(),
            m => tf("{} min", &[&m]),
        });
        separator(ui, &p);
        let hours: Vec<u32> = (0..24).collect();
        let label = t("Preferred hour when only the date is known");
        let twelve = app.s.clock_12h;
        select_row(ui, &p, icons::CLOCK, label, &mut n.date_hour, &hours, |h| {
            format::hour_minute(h as i8, 0, twelve)
        });
    });
    note(ui, &p, t("Notifications arrive while the app is open or in the tray."));
    super::integrations::reminders_section(app, ui);
    let n = &mut app.s.notifications;
    let muted = n.muted.clone();
    if !muted.is_empty() {
        section(ui, &p, t("Muted"));
        card(ui, &p, |ui| {
            for r in muted {
                let name = app.entry_at(r).map_or_else(
                    || format!("{} {}", r.service.name(), r.id),
                    |e| e.media.display_title(app.s.title_language).to_owned(),
                );
                row(ui, &p, icons::BELL_SLASH, &name, |ui| {
                    if widgets::icon_button(ui, &p, icons::BELL, t("Turn on notifications")).clicked() {
                        app.act(Act::ToggleMute(r));
                    }
                });
            }
        });
    }
    ui.add_space(10.0);
    if widgets::button(ui, &p, icons::BELL, t("Send a test notification"), false).clicked() {
        app.sys.notify(crate::system::Notice::new("Kuro", t("Notifications are working.")));
    }
}

pub(super) fn gestures(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let g = &mut app.s.gestures;
    section(ui, &p, t("On a title"));
    card(ui, &p, |ui| {
        let all = &GestureAction::ALL;
        let name = |v| format::gesture(v).to_owned();
        select_row(ui, &p, icons::MOUSE_LEFT_CLICK, t("Double-click"), &mut g.double_click, all, name);
        separator(ui, &p);
        select_row(ui, &p, icons::MOUSE_MIDDLE_CLICK, t("Middle-click"), &mut g.middle_click, all, name);
        separator(ui, &p);
        select_row(ui, &p, icons::HAND_SWIPE_RIGHT, t("Drag right"), &mut g.swipe_right, all, name);
        separator(ui, &p);
        select_row(ui, &p, icons::HAND_SWIPE_LEFT, t("Drag left"), &mut g.swipe_left, all, name);
    });
    note(
        ui,
        &p,
        t("Right-click always opens the full menu. Dragging a row sideways also works on touch screens."),
    );
    section(ui, &p, t("Keyboard"));
    card(ui, &p, |ui| {
        let keys = [
            ("Ctrl+K", t("Go to anything")),
            ("Ctrl+1 … 9", t("Switch tabs")),
            ("Ctrl+F", t("Search")),
            ("Ctrl+,", t("Settings")),
            ("F5", t("Refresh")),
            ("+ / -", t("Add or remove one on the open title")),
            ("E", t("Edit the open title")),
            ("Menu / Shift+F10", t("Open the menu of the selected title")),
            ("↑ ↓ → ← Enter", t("Move through a menu and choose")),
            ("+ - 1…5 E", t("In a menu, the key shown beside an entry runs it")),
            ("Esc", t("Back")),
        ];
        for (i, (k, v)) in keys.into_iter().enumerate() {
            if i > 0 {
                separator(ui, &p);
            }
            widgets::fact(ui, &p, v, k);
        }
    });
}

pub(super) fn appearance(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let s = &mut app.s;
    section(ui, &p, t("Theme"));
    let themes = Theme::ALL.map(|v| (v, format::theme(v)));
    widgets::segmented(ui, &p, &mut s.theme, &themes);
    section(ui, &p, t("Tint"));
    // Windows' own colour comes first, when Windows has one.
    let accent = app.accent.0.map(|c| p.with_tint(c).tint);
    card(ui, &p, |ui| {
        ui.horizontal_wrapped(|ui| {
            let tints = accent.map(|c| (Tint::System, c)).into_iter();
            for (v, c) in tints.chain(Tint::ALL.map(|v| (v, theme::tint_color(v, p.dark)))) {
                let on = s.tint == v;
                let (rect, r) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format::tint(v)));
                ui.painter().circle_filled(rect.center(), 14.0, c);
                if on || r.hovered() || r.has_focus() {
                    let w = if on { 2.5 } else { 1.0 };
                    ui.painter().circle_stroke(rect.center(), 18.0, egui::Stroke::new(w, c));
                }
                let mark = if on {
                    icons::CHECK
                } else if v == Tint::System {
                    icons::APP_WINDOW
                } else {
                    ""
                };
                let font = theme::icon(if on { 15.0 } else { 13.0 });
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, mark, font, theme::on(c));
                if r.on_hover_text(format::tint(v)).clicked() {
                    s.tint = v;
                }
            }
        });
        separator(ui, &p);
        toggle_row(ui, &p, icons::IMAGE, t("Color each title's page like its cover"), &mut s.cover_tint);
    });
    section(ui, &p, t("App icon"));
    card(ui, &p, |ui| {
        ui.horizontal_wrapped(|ui| {
            for v in AppIcon::ALL {
                let on = s.icon == v;
                let (rect, r) = ui.allocate_exact_size(vec2(78.0, 92.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format::app_icon(v)));
                let id = egui::Id::unique(("app-icon", v as u8));
                let tex = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
                    let i = icon::render(v, 128);
                    let img = egui::ColorImage::from_rgba_unmultiplied([128, 128], &i.rgba);
                    let h = ui.ctx().load_texture("app-icon", img, egui::TextureOptions::LINEAR);
                    ui.data_mut(|d| d.insert_temp(id, h.clone()));
                    h
                });
                let pic = egui::Rect::from_center_size(rect.center() - vec2(0.0, 10.0), vec2(60.0, 60.0));
                egui::Image::from_texture(&tex).paint_at(ui, pic);
                if on || r.hovered() || r.has_focus() {
                    let st = egui::Stroke::new(if on { 2.5 } else { 1.0 }, p.tint);
                    ui.painter().rect_stroke(pic.expand(4.0), p.rad(18), st, egui::StrokeKind::Outside);
                }
                let at = rect.center_bottom() - vec2(0.0, 8.0);
                ui.painter().text(
                    at,
                    Align2::CENTER_CENTER,
                    format::app_icon(v),
                    theme::regular(12.0),
                    p.text,
                );
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    s.icon = v;
                }
            }
        });
    });
    section(ui, &p, t("Interface"));
    card(ui, &p, |ui| {
        let zooms = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];
        let label = t("Interface size");
        select_row(ui, &p, icons::TEXT_AA, label, &mut s.zoom, &zooms, |z| {
            format!("{} %", (z * 100.0).round())
        });
        separator(ui, &p);
        let label = t("Density");
        select_row(ui, &p, icons::ARROWS_OUT_SIMPLE, label, &mut s.density, &Density::ALL, |v| {
            format::density(v).into()
        });
        separator(ui, &p);
        let label = t("Corners");
        select_row(ui, &p, icons::CARDS, label, &mut s.corners, &Corners::ALL, |v| format::corners(v).into());
        separator(ui, &p);
        toggle_row(ui, &p, icons::EYE, t("Higher contrast"), &mut s.high_contrast);
        separator(ui, &p);
        toggle_row(ui, &p, icons::SPARKLE, t("Animations"), &mut s.animations);
        separator(ui, &p);
        toggle_row(ui, &p, icons::CONFETTI, t("Confetti when I complete a title"), &mut s.confetti);
    });
    section(ui, &p, t("Navigation"));
    card(ui, &p, |ui| {
        toggle_row(ui, &p, icons::SIDEBAR_SIMPLE, t("Show sidebar"), &mut s.sidebar);
        separator(ui, &p);
        toggle_row(ui, &p, icons::BOOKS, t("Separate anime and manga tabs"), &mut s.separate_tabs);
        separator(ui, &p);
        toggle_row(ui, &p, icons::SUN, t("Show the current season as icon"), &mut s.season_icon);
        separator(ui, &p);
        let label = t("Open first");
        select_row(ui, &p, icons::HOUSE, label, &mut s.default_kind, &MediaKind::ALL, |k| {
            format::kind(k).into()
        });
    });
}
