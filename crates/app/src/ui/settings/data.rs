//! Sync, cache management and About settings.

use super::*;

pub(super) fn data(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    if app.image_bytes.is_none() {
        app.image_bytes = Some(0);
        app.bg.image_cache_size();
    }
    section(ui, &p, t("Sync"));
    card(ui, &p, |ui| {
        let hours = [0, 1, 3, 6, 12, 24];
        let label = t("Bring in changes made elsewhere");
        select_row(ui, &p, icons::ARROWS_CLOCKWISE, label, &mut app.s.refresh_hours, &hours, |h| match h {
            0 => t("Off").to_owned(),
            1 => t("Every hour").to_owned(),
            h => tf("Every {} hours", &[&h]),
        });
        separator(ui, &p);
        widgets::wide_row(ui, &p, icons::CLOUD_ARROW_UP, t("Changes waiting to sync"), |ui| {
            if widgets::button(ui, &p, "", t("Sync now"), false).clicked() {
                app.bg.sync();
            }
            widgets::dim(ui, &p, app.unsynced.to_string());
        });
    });
    note(
        ui,
        &p,
        t(
            "Your list is read again from your account, so changes made on the website or another device show up without refreshing. Your own changes are always sent right away.",
        ),
    );
    super::integrations::backup_section(app, ui);
    section(ui, &p, t("Export & import"));
    card(ui, &p, |ui| {
        widgets::wide_row(ui, &p, icons::EXPORT, t("Save your list to a file"), |ui| {
            if widgets::button(ui, &p, "", t("Export…"), false).clicked() {
                app.bg.export(app.s.primary);
            }
        });
        separator(ui, &p);
        widgets::wide_row(ui, &p, icons::TRAY_ARROW_DOWN, t("Restore a list from a file"), |ui| {
            if widgets::button(ui, &p, "", t("Import…"), false).clicked() {
                app.bg.import();
            }
        });
    });
    section(ui, &p, t("Caches"));
    card(ui, &p, |ui| {
        let n = app.image_bytes.unwrap_or(0);
        widgets::wide_row(ui, &p, icons::IMAGE, t("Images"), |ui| {
            if widgets::button(ui, &p, "", t("Clear"), false).clicked() {
                app.bg.images.clear();
                app.image_bytes = None;
            }
            widgets::dim(ui, &p, format::bytes(n));
        });
        separator(ui, &p);
        let n = *app.cache_bytes.get_or_insert_with(|| app.bg.store().cache_bytes(false).unwrap_or(0));
        widgets::wide_row(ui, &p, icons::DATABASE, t("Titles and rankings"), |ui| {
            if widgets::button(ui, &p, "", t("Clear"), false).clicked() {
                if let Err(e) = app.bg.store().clear_cache(false) {
                    tracing::error!("cache could not be cleared: {e}");
                }
                app.cache_bytes = None;
                app.details.clear();
                app.overviews.clear();
                app.people.clear();
                app.tracks.clear();
            }
            widgets::dim(ui, &p, format::bytes(n));
        });
        separator(ui, &p);
        let n = *app.app_cache_bytes.get_or_insert_with(|| app.bg.store().cache_bytes(true).unwrap_or(0));
        widgets::wide_row(ui, &p, icons::GEAR, t("App data"), |ui| {
            if widgets::button(ui, &p, "", t("Clear"), false).clicked() {
                if let Err(e) = app.bg.store().clear_cache(true) {
                    tracing::error!("app cache could not be cleared: {e}");
                }
                app.app_cache_bytes = None;
                app.clear_app_cache();
            }
            widgets::dim(ui, &p, format::bytes(n));
        });
    });
    note(
        ui,
        &p,
        t(
            "App data is what Kuro keeps about itself, such as the newest version. It is asked for again right away.",
        ),
    );
}

pub(super) fn about(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    section(ui, &p, "Kuro");
    card(ui, &p, |ui| {
        let version = if crate::is_debug() {
            format!("{} (DEBUG)", env!("CARGO_PKG_VERSION"))
        } else {
            env!("CARGO_PKG_VERSION").to_owned()
        };
        row(ui, &p, icons::INFO, t("Version"), |ui| {
            let label = if app.update_checking { t("Checking…") } else { t("Check for updates") };
            let b = ui.add_enabled_ui(!app.update_checking, |ui| {
                widgets::button(ui, &p, icons::CLOUD_ARROW_UP, label, false)
            });
            if b.inner.clicked() {
                app.act(Act::CheckUpdates);
            }
            widgets::dim(ui, &p, version.clone());
        });
        separator(ui, &p);
        row(ui, &p, icons::GLOBE, t("Website"), |ui| {
            if widgets::button(ui, &p, icons::ARROW_SQUARE_OUT, t("Open"), false).clicked() {
                app.act(Act::Url(crate::WEBSITE.to_owned()));
            }
            if widgets::button(ui, &p, "", t("Privacy policy"), false).clicked() {
                app.act(Act::Url(format!("{}privacy.html", crate::WEBSITE)));
            }
        });
        separator(ui, &p);
        toggle_row(ui, &p, icons::CLOUD_ARROW_UP, t("Check for new versions"), &mut app.s.check_updates);
        if let Some(u) = app.update.clone() {
            separator(ui, &p);
            let install = app.installable && u.installable();
            row(ui, &p, icons::SPARKLE, &tf("Kuro {} is available", &[&u.version]), |ui| {
                if install {
                    let label = if app.installing { t("Downloading…") } else { t("Install now") };
                    let b = ui.add_enabled_ui(!app.installing, |ui| {
                        widgets::button(ui, &p, icons::TRAY_ARROW_DOWN, label, true)
                    });
                    if b.inner.clicked() {
                        app.act(Act::InstallUpdate);
                    }
                }
                if widgets::button(ui, &p, icons::ARROW_SQUARE_OUT, t("Download"), !install).clicked() {
                    app.act(Act::Url(u.url.clone()));
                }
                if widgets::button(ui, &p, "", t("Skip this version"), false).clicked() {
                    app.s.skipped_version.clone_from(&u.version);
                }
            });
        }
    });
    match app.update_result {
        Some(true) => note(ui, &p, t("Kuro is up to date.")),
        Some(false) => note(ui, &p, t("Could not check for new versions. Try again later.")),
        None => {}
    }
    if let Some(e) = app.update.as_ref().and(app.install_error.as_ref()) {
        note(ui, &p, &tf("The update could not be installed: {}", &[e]));
    } else if app.update.as_ref().is_some_and(|u| app.installable && u.installable()) {
        note(ui, &p, t("Kuro closes, updates and opens again by itself."));
    }
    note(
        ui,
        &p,
        t(
            "Kuro asks GitHub about once a day whether a newer version is out. Nothing about you or your list is sent.",
        ),
    );
    note(ui, &p, t("Kuro is Japanese for black, like the ink of manga."));
    note(ui, &p, t("An independent, unofficial app. Not affiliated with AniList or MyAnimeList."));
    section(ui, &p, t("Privacy"));
    card(ui, &p, |ui| {
        ui.add(
            egui::Label::new(t(
                "No analytics and no ads. The app talks only to AniList, MyAnimeList, Apple Music search, AnimeThemes, Jikan and GitHub (for new versions), and to Google Calendar and Crunchyroll once you connect them. Sign-in tokens are kept in the Windows Credential Manager.",
            ))
            .wrap(),
        );
    });
    section(ui, &p, t("Credits"));
    card(ui, &p, |ui| {
        ui.label(t("Icons: Phosphor Icons (MIT)"));
    });
}
