//! Account summary, statistics and every preference.

use eframe::egui::{self, Align2, RichText, Role, Sense, Ui, WidgetInfo, vec2};
use kuro_api::oauth;
use kuro_core::backup;
use kuro_core::settings::{
    AppIcon, Corners, Density, Every, GOOGLE_CALENDAR_NAME, GestureAction, MusicSearch, PosterProgress,
    ScoreDisplay, Theme, Tint,
};
use kuro_core::{ListStatus, MediaKind, Service, TitleLanguage, stats};

use crate::app::{Act, App, Route, SettingsPage};
use crate::i18n::{LANGUAGES, decimal, t, tf};
use crate::theme;
use crate::widgets::{self, card, note, row, section, select_row, separator, toggle_row};
use crate::{format, icon, icons};

mod accounts;
mod data;
mod integrations;
mod preferences;

use accounts::accounts;
use data::{about, data};
use integrations::integrations;
use preferences::{appearance, general, gestures, lists, notifications};

pub fn page_label(p: SettingsPage) -> &'static str {
    match p {
        SettingsPage::General => t("General"),
        SettingsPage::Accounts => t("Accounts"),
        SettingsPage::Appearance => t("Appearance"),
        SettingsPage::Lists => t("Lists & titles"),
        SettingsPage::Notifications => t("Notifications"),
        SettingsPage::Data => t("Sync & backup"),
        SettingsPage::Integrations => t("Integrations"),
        SettingsPage::Gestures => t("Mouse & keyboard"),
        SettingsPage::Reader => t("Reader"),
        SettingsPage::About => t("About"),
    }
}

fn page_icon(p: SettingsPage) -> &'static str {
    match p {
        SettingsPage::General => icons::GEAR,
        SettingsPage::Accounts => icons::USER,
        SettingsPage::Appearance => icons::PALETTE,
        SettingsPage::Lists => icons::LIST_BULLETS,
        SettingsPage::Notifications => icons::BELL,
        SettingsPage::Data => icons::CLOUD_ARROW_UP,
        SettingsPage::Integrations => icons::APP_WINDOW,
        SettingsPage::Gestures => icons::MOUSE,
        SettingsPage::Reader => icons::BOOK_OPEN,
        SettingsPage::About => icons::INFO,
    }
}

pub fn master(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    widgets::title(ui, &p, t("Settings"));
    ui.add_space(4.0);
    super::scroll(ui, "settings", |ui| {
        account_card(app, ui);
        for k in MediaKind::ALL {
            let s = stats::compute(app.library(k).iter().map(|e| &**e), k);
            section(ui, &p, &tf("{} statistics", &[&format::kind(k)]));
            card(ui, &p, |ui| {
                for (i, st) in ListStatus::ALL.into_iter().enumerate() {
                    if i > 0 {
                        separator(ui, &p);
                    }
                    let x = s.get(st);
                    let mut value = x.count.to_string();
                    if k == MediaKind::Anime && st != ListStatus::Planning {
                        value = format!("{value}  ·  {}", tf("{} days", &[&decimal(x.days, 1)]));
                    }
                    let name = format::status(st, k);
                    if widgets::nav_row(ui, &p, format::status_icon(st), p.status(st), name, &value, false)
                        .clicked()
                    {
                        app.act(Act::ShowStatus(k, st));
                    }
                }
                if let Some(m) = s.mean_score {
                    separator(ui, &p);
                    widgets::fact(ui, &p, t("My average score"), &decimal(m, 2));
                }
                separator(ui, &p);
                let on = app.routes.last() == Some(&Route::Stats(k));
                let more = t("More statistics");
                let r = widgets::nav_row(ui, &p, icons::CHART_BAR, p.tint, more, "", on);
                // Named apart from the same row of the other list.
                widgets::label_a11y(&r, Role::Button, &format!("{more}: {}", format::kind(k)));
                if r.clicked() {
                    app.routes.clear();
                    app.act(Act::Push(Route::Stats(k)));
                }
            });
        }
        section(ui, &p, t("Preferences"));
        card(ui, &p, |ui| {
            for (i, page) in SettingsPage::ALL.into_iter().enumerate() {
                if i > 0 {
                    separator(ui, &p);
                }
                let first = app.routes.is_empty() && app.can_split && page == SettingsPage::General;
                let on = first || app.routes.last() == Some(&Route::Settings(page));
                if widgets::nav_row(ui, &p, page_icon(page), p.green, page_label(page), "", on).clicked() {
                    app.routes.clear();
                    app.act(Act::Push(Route::Settings(page)));
                }
            }
        });
    });
}

fn account_card(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let s = app.s.primary;
    let Some(user) = app.profiles.get(&s).cloned() else {
        if !app.bg.api.is_signed_in(s) {
            super::mylist::sign_in_card(app, ui);
        }
        return;
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    widgets::gradient(ui, rect, p.tint, p.green);
    let pt = ui.painter().clone();
    let c = rect.center();
    let white = egui::Color32::WHITE;
    pt.text(c - vec2(0.0, 56.0), Align2::CENTER_CENTER, s.name(), theme::bold(17.0), white);
    let a = egui::Rect::from_center_size(c + vec2(0.0, 2.0), vec2(72.0, 72.0));
    app.tex.paint(ui, &p, &app.bg, user.avatar.as_deref(), a, 36);
    pt.text(c + vec2(0.0, 57.0), Align2::CENTER_CENTER, &user.name, theme::semibold(14.5), white);
}

pub fn page(app: &mut App, ui: &mut Ui, page: SettingsPage) {
    super::header(app, ui, page_label(page), |_, _| {});
    super::scroll(ui, ("page", page), |ui| {
        ui.set_max_width(ui.available_width().min(720.0));
        match page {
            SettingsPage::General => general(app, ui),
            SettingsPage::Accounts => accounts(app, ui),
            SettingsPage::Appearance => appearance(app, ui),
            SettingsPage::Lists => lists(app, ui),
            SettingsPage::Notifications => notifications(app, ui),
            SettingsPage::Data => data(app, ui),
            SettingsPage::Integrations => integrations(app, ui),
            SettingsPage::Gestures => gestures(app, ui),
            SettingsPage::Reader => super::reader::settings(app, ui),
            SettingsPage::About => about(app, ui),
        }
    });
}
