//! Account and service sign-in settings.

use super::*;

pub(super) fn accounts(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    section(ui, &p, t("Data source"));
    card(ui, &p, |ui| {
        let label = t("Primary service");
        select_row(ui, &p, icons::STAR, label, &mut app.s.primary, &Service::ALL, |s| s.name().into());
    });
    note(ui, &p, t("Lists, search, rankings and details come from your primary service."));
    section(ui, &p, t("Save changes to"));
    card(ui, &p, |ui| {
        for (both, name, body) in [
            (false, t("Only the primary service"), t("Changes are saved to your primary service.")),
            (true, t("Both services"), t("Every change is saved to AniList and MyAnimeList.")),
        ] {
            if both {
                separator(ui, &p);
            }
            let on = app.s.save_both == both;
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
            if r.hovered() || r.has_focus() {
                ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), p.round(8), p.hover);
            }
            let w = rect.width() - 30.0;
            widgets::paint_text(ui, rect.min + vec2(0.0, 5.0), name, theme::regular(14.0), p.text, w, 1);
            widgets::paint_text(ui, rect.min + vec2(0.0, 26.0), body, theme::regular(12.0), p.dim, w, 1);
            if on {
                let c = egui::pos2(rect.right() - 10.0, rect.center().y);
                ui.painter().text(c, Align2::CENTER_CENTER, icons::CHECK, theme::icon(17.0), p.tint);
            }
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.s.save_both = both;
            }
        }
    });
    for s in Service::ALL {
        service(app, ui, s);
    }
    section(ui, &p, crate::ui::kioku::NAME);
    card(ui, &p, |ui| {
        let name = crate::ui::kioku::NAME;
        if widgets::nav_row(ui, &p, icons::CLOCK_COUNTER_CLOCKWISE, p.tint, name, "Crunchyroll", false)
            .clicked()
        {
            app.act(Act::Push(Route::Kioku));
        }
        separator(ui, &p);
        let label = t("kioku.auto");
        select_row(ui, &p, icons::ARROWS_CLOCKWISE, label, &mut app.s.kioku_check, &Every::ALL, |v| {
            format::every(v).into()
        });
        separator(ui, &p);
        toggle_row(ui, &p, icons::TRAY_ARROW_DOWN, t("kioku.downloads"), &mut app.s.watch_downloads);
    });
    note(ui, &p, t("kioku.settings.note"));
    note(ui, &p, t("kioku.auto.note"));
}

fn service(app: &mut App, ui: &mut Ui, s: Service) {
    let p = app.p;
    section(ui, &p, s.name());
    let signed = app.bg.api.is_signed_in(s);
    // A built-in id needs no setup; an id pasted earlier stays visible so it
    // can be cleared.
    let own = match s {
        Service::AniList => &app.s.anilist_client_id,
        Service::Mal => &app.s.mal_client_id,
    };
    let custom = !signed && (!kuro_api::ClientIds::built_in(s) || !own.is_empty());
    card(ui, &p, |ui| {
        if signed {
            let name = app.profiles.get(&s).map_or("…".to_owned(), |u| u.name.clone());
            row(ui, &p, icons::USER, &name, |ui| {
                if widgets::button(ui, &p, icons::SIGN_OUT, t("Sign out"), false).clicked() {
                    app.act(Act::AskSignOut(s));
                }
            });
            if app.sync_error.as_ref().is_some_and(|(x, e)| *x == s && *e == kuro_api::ApiError::Unauthorized)
            {
                separator(ui, &p);
                widgets::wide_row(
                    ui,
                    &p,
                    icons::WARNING,
                    t("Your session has expired. Sign in again."),
                    |ui| {
                        if widgets::button(ui, &p, icons::SIGN_IN, t("Sign in"), true).clicked() {
                            app.act(Act::Login(s));
                        }
                    },
                );
            }
            return;
        }
        let ready = app.bg.api.can_sign_in(s);
        widgets::wide_row(ui, &p, icons::USER, t("Not signed in"), |ui| {
            ui.add_enabled_ui(ready, |ui| {
                if widgets::button(ui, &p, icons::SIGN_IN, t("Sign in"), true).clicked() && ready {
                    app.act(Act::Login(s));
                }
            });
        });
        if !custom {
            return;
        }
        separator(ui, &p);
        let id = match s {
            Service::AniList => &mut app.s.anilist_client_id,
            Service::Mal => &mut app.s.mal_client_id,
        };
        widgets::wide_row(ui, &p, icons::KEY, t("Client ID"), |ui| {
            let w = (ui.available_width() - 40.0).clamp(80.0, 220.0);
            let r = ui.add(egui::TextEdit::singleline(id).desired_width(w).char_limit(128));
            let label = format!("{} {}", s.name(), t("Client ID"));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, &label));
            // A pasted id may carry spaces or a line break.
            id.retain(|c| c.is_ascii_alphanumeric());
        });
        separator(ui, &p);
        let redirect = oauth::redirect_uri(s);
        widgets::wide_row(ui, &p, icons::LINK, t("Redirect URL"), |ui| {
            if widgets::icon_button(ui, &p, icons::COPY, t("Copy")).clicked() {
                app.act(Act::Copy(redirect.clone()));
            }
            ui.add(egui::Label::new(RichText::new(&redirect).size(12.5).color(p.dim)).selectable(true));
        });
    });
    if custom {
        let (text, url) = match s {
            Service::AniList => (
                t("Create a client on AniList with this redirect URL, then paste its ID here. It is free."),
                "https://anilist.co/settings/developer",
            ),
            Service::Mal => (
                t(
                    "Create a client on MyAnimeList (app type “other”) with this redirect URL, then paste its ID here. It is free.",
                ),
                "https://myanimelist.net/apiconfig",
            ),
        };
        note(ui, &p, text);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            if ui.link(t("Open the developer page")).on_hover_text(url).clicked() {
                app.act(Act::Url(url.into()));
            }
        });
    }
}
