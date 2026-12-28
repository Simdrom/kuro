//! Widget, reminders, calendar, backup and link settings.

use super::*;

pub(super) fn integrations(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    section(ui, &p, t("Desktop widget"));
    card(ui, &p, |ui| {
        let w = &mut app.s.widget;
        toggle_row(ui, &p, icons::PUSH_PIN, t("Show the desktop widget"), &mut w.open);
        separator(ui, &p);
        toggle_row(ui, &p, icons::CALENDAR_BLANK, t("Next episodes"), &mut w.up_next);
        separator(ui, &p);
        toggle_row(ui, &p, icons::PLAY, t("Watching and reading"), &mut w.watching);
        separator(ui, &p);
        toggle_row(ui, &p, icons::CHART_BAR, t("Statistics"), &mut w.stats);
        separator(ui, &p);
        let rows = [3, 5, 8, 10];
        select_row(ui, &p, icons::LIST_BULLETS, t("Titles per group"), &mut w.rows, &rows, |n| n.to_string());
    });
    note(
        ui,
        &p,
        t(
            "A small window above the others with your progress and statistics. It opens again with Kuro if you leave it open.",
        ),
    );
    calendar_section(app, ui);
    links_section(app, ui);
}

pub(super) fn reminders_section(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let n = &mut app.s.notifications;
    section(ui, &p, t("Reminders"));
    card(ui, &p, |ui| {
        ui.add_enabled_ui(n.enabled, |ui| {
            let days = [0, 7, 14, 30];
            let label = t("Titles I stopped watching or reading");
            select_row(
                ui,
                &p,
                icons::CLOCK_COUNTER_CLOCKWISE,
                label,
                &mut n.stale_days,
                &days,
                |d| match d {
                    0 => t("Off").to_owned(),
                    d => tf("After {} days", &[&d]),
                },
            );
            separator(ui, &p);
            toggle_row(ui, &p, icons::CALENDAR, t("A summary of the week on Monday"), &mut n.weekly);
        });
    });
    if !n.enabled {
        note(ui, &p, t("Reminders are notifications: turn notifications on to get them."));
    }
}

fn calendar_section(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    section(ui, &p, t("Calendar"));
    card(ui, &p, |ui| {
        widgets::wide_row(ui, &p, icons::CALENDAR, t("Episode calendar"), |ui| {
            let file = app.s.calendar_file.clone();
            if !file.is_empty() && widgets::button(ui, &p, "", t("Stop"), false).clicked() {
                app.s.calendar_file.clear();
            }
            if widgets::button(ui, &p, "", t("Choose…"), false).clicked() {
                app.bg.pick_calendar_file();
            }
            let shown = if file.is_empty() { t("Off") } else { file.as_str() };
            widgets::dim(ui, &p, shown).on_hover_text(shown);
        });
        separator(ui, &p);
        google_row(app, ui);
    });
    if let Some(e) = &app.calendar_error {
        note(ui, &p, &tf("The calendar could not be saved: {}", &[e]));
    }
    if let Some(e) = &app.google_error {
        note(ui, &p, &tf("Google Calendar could not be updated: {}", &[e]));
    }
    note(
        ui,
        &p,
        t(
            "The next episode of everything you watch or plan to watch is written to this .ics file and kept up to date. Import it into your calendar, or subscribe to it where your calendar app allows.",
        ),
    );
    note(
        ui,
        &p,
        t(
            "With Google, Kuro makes calendars of its own in your account and keeps the one you choose up to date. It only reads the names of your other calendars, to find its own, and cannot see or change their events.",
        ),
    );
}

fn google_row(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let google = &app.bg.api.google;
    let ready = google.is_configured();
    let account =
        (google.is_signed_in() && !app.s.google_account.is_empty()).then(|| app.s.google_account.clone());
    let signed = account.is_some();
    widgets::wide_row(ui, &p, icons::CALENDAR_BLANK, t("Google Calendar"), |ui| {
        if let Some(account) = account.filter(|_| !app.google_connecting) {
            if widgets::button(ui, &p, icons::SIGN_OUT, t("Sign out"), false).clicked() {
                app.google_disconnect();
            }
            if app.google_expired && widgets::button(ui, &p, icons::SIGN_IN, t("Reconnect"), true).clicked() {
                app.google_connect();
            }
            widgets::dim(ui, &p, &account).on_hover_text(&account);
        } else if app.google_connecting {
            if widgets::button(ui, &p, "", t("Cancel"), false).clicked() {
                app.google_connecting = false;
                app.bg.cancel_login();
            }
            widgets::dim(ui, &p, t("Waiting for the browser…"));
        } else {
            ui.add_enabled_ui(ready, |ui| {
                if widgets::button(ui, &p, icons::SIGN_IN, t("Sign in"), true).clicked() && ready {
                    app.google_connect();
                }
            });
            widgets::dim(ui, &p, if ready { t("Off") } else { t("Not available in this build") });
        }
    });
    if signed {
        separator(ui, &p);
        google_calendar_rows(app, ui);
    }
}

/// Which of Kuro's calendars the episodes go to, or a new one.
fn google_calendar_rows(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let mut names: Vec<String> = app.s.google_calendars.iter().map(|c| c.name.clone()).collect();
    if names.is_empty() {
        // The first one is made with the first sync.
        names.push(GOOGLE_CALENDAR_NAME.into());
    }
    let new = names.len();
    let current = app.s.google_calendars.iter().position(|c| c.id == app.s.google_calendar).unwrap_or(0);
    let mut chosen = if app.google_new.is_some() { new } else { current };
    let options: Vec<usize> = (0..=new).collect();
    let label = t("Episodes go to");
    let changed = select_row(ui, &p, icons::CALENDAR, label, &mut chosen, &options, |i| {
        names.get(i).cloned().unwrap_or_else(|| t("New calendar…").into())
    });
    if changed {
        if chosen == new {
            app.google_new.get_or_insert_with(String::new);
        } else {
            app.google_new = None;
            if let Some(c) = app.s.google_calendars.get(chosen) {
                app.s.google_calendar = c.id.clone();
            }
        }
    }
    if app.google_duplicates.len() > 1 {
        separator(ui, &p);
        let text =
            tf("{} calendars called Kuro. Keep just one?", &[&app.google_duplicates.len().to_string()]);
        let cleaning = app.google_cleaning;
        widgets::wide_row(ui, &p, icons::STACK, &text, |ui| {
            let clean = ui
                .add_enabled_ui(!cleaning, |ui| widgets::button(ui, &p, "", t("Tidy up"), true).clicked())
                .inner;
            if clean {
                app.google_clean_up();
            }
            if widgets::button(ui, &p, "", t("Not now"), false).clicked() {
                app.google_duplicates.clear();
            }
        });
    }
    let Some(mut name) = app.google_new.take() else { return };
    separator(ui, &p);
    let busy = app.google_creating;
    let mut keep = true;
    widgets::wide_row(ui, &p, icons::PLUS, t("Calendar name"), |ui| {
        let ok = !name.trim().is_empty() && !busy;
        let create =
            ui.add_enabled_ui(ok, |ui| widgets::button(ui, &p, "", t("Create"), true).clicked()).inner;
        if widgets::button(ui, &p, "", t("Cancel"), false).clicked() {
            keep = false;
        }
        let w = (ui.available_width() - 12.0).clamp(80.0, 220.0);
        let r =
            ui.add(egui::TextEdit::singleline(&mut name).desired_width(w).char_limit(100).hint_text("Anime"));
        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Calendar name")));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (create || enter) && ok {
            app.google_create(&name);
        }
    });
    if keep {
        app.google_new = Some(name);
    }
}

pub(super) fn backup_section(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    section(ui, &p, t("Automatic backup"));
    card(ui, &p, |ui| {
        let b = &mut app.s.backup;
        let label = t("Back up my list");
        select_row(ui, &p, icons::CLOCK, label, &mut b.every, &Every::ALL, |v| format::every(v).into());
        separator(ui, &p);
        widgets::wide_row(ui, &p, icons::EXPORT, t("Folder"), |ui| {
            if widgets::button(ui, &p, "", t("Choose…"), false).clicked() {
                app.bg.pick_folder();
            }
            let folder = if b.folder.is_empty() { t("No folder chosen") } else { b.folder.as_str() };
            widgets::dim(ui, &p, folder).on_hover_text(folder);
        });
        separator(ui, &p);
        let keep = [3, 5, 10, 30];
        select_row(ui, &p, icons::STACK, t("Copies to keep"), &mut b.keep, &keep, |n| n.to_string());
    });
    if let Some(e) = &app.backup_error {
        note(ui, &p, &tf("The automatic backup failed: {}", &[e]));
    } else if let Some(d) = app.last_backup.as_deref().and_then(backup::date_of) {
        note(ui, &p, &tf("Last backup: {}", &[&crate::i18n::current().date(d, true)]));
    }
    note(ui, &p, t("Each copy is named by its date. Older copies beyond the limit are deleted."));
}

fn links_section(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let s = &mut app.s;
    section(ui, &p, t("Links"));
    card(ui, &p, |ui| {
        toggle_row(ui, &p, icons::LINK, t("Open kuro:// links in this app"), &mut s.handle_links);
        separator(ui, &p);
        toggle_row(
            ui,
            &p,
            icons::COPY,
            t("Open copied AniList and MyAnimeList links"),
            &mut s.watch_clipboard,
        );
        separator(ui, &p);
        toggle_row(ui, &p, icons::LIGHTNING, t("Allow links that change my list"), &mut s.link_actions);
    });
    note(ui, &p, t("Copied links open when you return to this window. Other clipboard content is ignored."));
    if app.s.handle_links {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            if ui.link(t("Copy a bookmarklet that opens the current page here")).clicked() {
                let code = "javascript:location.href='kuro://open?url='+encodeURIComponent(location.href)";
                app.act(Act::Copy(code.into()));
            }
        });
    }
    section(ui, &p, t("Automation"));
    card(ui, &p, |ui| {
        for (i, link) in [
            "kuro://anilist/anime/<id>",
            "kuro://mal/manga/<id>",
            "kuro://search/anime?q=<text>",
            "kuro://tab/seasonal",
            "kuro://random/anime",
            "kuro://refresh",
            "kuro://binge/anilist/anime/<id>",
            "kuro://step/anilist/anime/<id>?by=1",
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                separator(ui, &p);
            }
            ui.add(egui::Label::new(RichText::new(link).monospace()).selectable(true));
        }
    });
    note(
        ui,
        &p,
        t("Pass one of these links to the program, or open it from anywhere once link handling is on."),
    );
    note(
        ui,
        &p,
        t(
            "Step, binge and refresh links work without bringing the window forward, so a shortcut, a hotkey tool or a Stream Deck can use them. Step links need the switch above; a title's menu copies one.",
        ),
    );
}
