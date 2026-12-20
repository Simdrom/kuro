#![allow(clippy::unwrap_used)]
//! Drives the interface the way a person would, without network or GPU.

mod common;

use std::rc::Rc;

use common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use kuro_api::{ApiError, Page};
use kuro_app::app::{Act, App, Feed, Load, Mine, Route, SettingsPage, Tab};
use kuro_app::backend::Event;
use kuro_core::overview::Section;
use kuro_core::settings::{GestureAction, ListLayout, Theme};
use kuro_core::*;

type H = Harness<'static, App>;

fn click(h: &mut H, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

fn r(id: u64, kind: MediaKind) -> MediaRef {
    MediaRef { service: Service::AniList, kind, id }
}

fn progress(h: &H, id: u64) -> u32 {
    h.state().entry_at(r(id, MediaKind::Anime)).unwrap().progress
}

fn act(h: &mut H, a: Act) {
    h.state_mut().act(a);
    settle(h);
}

#[test]
fn list_shows_only_the_chosen_status() {
    let mut h = harness();
    assert!(h.query_by_label_contains("Lanterns Over Saltmarsh, Watching, 9 / 24").is_some());
    assert!(h.query_by_label_contains("Iron Orchard").is_none());
    h.state_mut().lists[0].filter.status = Some(ListStatus::Completed);
    settle(&mut h);
    assert!(h.query_by_label_contains("Iron Orchard, Completed").is_some());
    assert!(h.query_by_label_contains("Lanterns").is_none());
}

#[test]
fn searching_the_list_ignores_the_status_filter() {
    let mut h = harness();
    h.state_mut().lists[0].filter.query = "orchard".into();
    settle(&mut h);
    assert!(h.query_by_label_contains("Iron Orchard, Completed").is_some());
}

#[test]
fn plus_button_adds_an_episode_and_queues_nothing_when_signed_out() {
    let mut h = harness();
    click(&mut h, "Add one: Lanterns Over Saltmarsh");
    assert_eq!(progress(&h, 1), 10);
    assert!(h.state().bg.store().pending().unwrap().is_empty());
    let stored = h.state().bg.store().entry(r(1, MediaKind::Anime)).unwrap().unwrap();
    assert_eq!(stored.progress, 10);
}

#[test]
fn changes_made_here_can_be_undone_from_the_toast() {
    let mut h = harness();
    click(&mut h, "Add one: Lanterns Over Saltmarsh");
    assert_eq!(progress(&h, 1), 10);
    assert!(h.query_by_label_contains("Lanterns Over Saltmarsh · Watching · 10/24").is_some());
    click(&mut h, "Undo");
    assert_eq!(progress(&h, 1), 9);
    assert_eq!(h.state().bg.store().entry(r(1, MediaKind::Anime)).unwrap().unwrap().progress, 9);
    assert_eq!(h.state().toast.as_ref().map(|t| t.text.as_str()), Some("Change undone"));

    // A removal comes back with everything it had.
    let before = h.state().entry_at(r(6, MediaKind::Anime)).unwrap();
    act(&mut h, Act::Delete(r(6, MediaKind::Anime)));
    assert!(h.state().entry_at(r(6, MediaKind::Anime)).is_none());
    click(&mut h, "Undo");
    let back = h.state().entry_at(r(6, MediaKind::Anime)).unwrap();
    assert_eq!((back.status, back.progress, back.score), (before.status, before.progress, before.score));

    // A title added by the change leaves the list again.
    act(&mut h, Act::SetStatus(Rc::new(media(90, MediaKind::Anime, "New Shore")), ListStatus::Planning));
    assert!(h.state().entry_at(r(90, MediaKind::Anime)).is_some());
    act(&mut h, Act::Undo);
    assert!(h.state().entry_at(r(90, MediaKind::Anime)).is_none());

    // Nothing changed, nothing to undo.
    h.state_mut().toast = None;
    act(&mut h, Act::Step(Rc::new(media(3, MediaKind::Anime, "Iron Orchard")), 1));
    assert!(h.state().toast.is_none());
}

#[test]
fn finishing_a_title_completes_it_and_fires_confetti() {
    let mut h = harness_with(store(), [1240.0, 820.0], |s| s.animations = true);
    let m = Rc::new(h.state().entry_at(r(2, MediaKind::Anime)).unwrap().media.clone());
    for _ in 0..30 {
        h.state_mut().act(Act::Step(m.clone(), 1));
    }
    h.step();
    h.step();
    let e = h.state().entry_at(r(2, MediaKind::Anime)).unwrap();
    assert_eq!((e.status, e.progress), (ListStatus::Completed, 24));
    assert!(h.state().confetti.active());
}

#[test]
fn opening_a_title_shows_its_details_and_back_closes_them() {
    let mut h = harness();
    h.state_mut().details.entry(r(1, MediaKind::Anime)).or_default().data =
        Some(Rc::new(detail(1, MediaKind::Anime, "Lanterns Over Saltmarsh")));
    h.get_by_label_contains("Lanterns Over Saltmarsh, Watching").click();
    settle(&mut h);
    assert_eq!(h.state().routes, [Route::Media(r(1, MediaKind::Anime))]);
    for label in ["Ranked", "# 12", "Complete series overview", "Synopsis"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.state().routes.is_empty());
}

#[test]
fn custom_lists_are_named_ticked_and_filtered() {
    let mut h = harness();
    let m = Rc::new(media(4, MediaKind::Anime, "Midnight Ferry"));
    act(&mut h, Act::Edit(m.clone()));
    h.state_mut().editor.as_mut().unwrap().new_list = "  Cozy,  nights ".into();
    settle(&mut h);
    click(&mut h, "Add");
    assert_eq!(h.state().editor.as_ref().unwrap().entry.lists, Some(vec!["Cozy nights".to_owned()]));
    click(&mut h, "Save");
    assert_eq!(h.state().entry_at(r(4, MediaKind::Anime)).unwrap().lists(), ["Cozy nights"]);

    // Known names are offered on other titles, and ticking one adds it.
    act(&mut h, Act::Edit(Rc::new(media(2, MediaKind::Anime, "x"))));
    click(&mut h, "Cozy nights");
    click(&mut h, "Save");
    assert_eq!(h.state().entry_at(r(2, MediaKind::Anime)).unwrap().lists(), ["Cozy nights"]);

    h.state_mut().lists[0].filter =
        kuro_core::list::Filter { list: Some("cozy NIGHTS".into()), ..Default::default() };
    settle(&mut h);
    assert!(h.query_by_label_contains("Midnight Ferry, ").is_some());
    assert!(h.query_by_label_contains("The Mapmaker and the Slowly Moving Northern Coast, ").is_some());
    assert!(h.query_by_label_contains("Lanterns Over Saltmarsh, ").is_none());

    // Signed in to AniList, new lists are made on the website.
    let tokens = kuro_api::Tokens { access: "t".into(), refresh: None, expires_at: i64::MAX, device: None };
    h.state().bg.api.accept_login(Service::AniList, &UserProfile::default(), &tokens).unwrap();
    act(&mut h, Act::Edit(m));
    assert!(h.query_by_label("Make new lists in My Lists.").is_some());
    assert!(h.query_by_label("New name").is_none());
}

#[test]
fn the_lists_tab_shows_one_custom_list() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Lists));
    assert!(h.query_by_label("No custom lists yet").is_some());
    for (id, name) in [(4, "Cozy"), (2, "Rewatch")] {
        act(&mut h, Act::Edit(Rc::new(media(id, MediaKind::Anime, "x"))));
        h.state_mut().editor.as_mut().unwrap().new_list = name.into();
        settle(&mut h);
        click(&mut h, "Add");
        click(&mut h, "Save");
    }
    act(&mut h, Act::Go(Tab::Lists));
    assert_eq!(h.state().own_lists.selected.as_deref(), Some("Cozy"));
    assert!(h.query_by_label_contains("Midnight Ferry, ").is_some());
    assert!(h.query_by_label_contains("The Mapmaker and the Slowly Moving Northern Coast, ").is_none());
    click(&mut h, "Rewatch  (1)");
    assert!(h.query_by_label_contains("Midnight Ferry, ").is_none());
    assert!(h.query_by_label_contains("The Mapmaker and the Slowly Moving Northern Coast, ").is_some());
}

#[test]
fn editor_saves_and_rejects_bad_dates() {
    let mut h = harness();
    let m = Rc::new(media(4, MediaKind::Anime, "Midnight Ferry"));
    act(&mut h, Act::Edit(m));
    let ed = h.state_mut().editor.as_mut().unwrap();
    assert!(!ed.is_new);
    ed.start = "2026-02-31".into();
    ed.entry.progress = 7;
    settle(&mut h);
    assert!(h.query_by_label("Write dates as YYYY-MM-DD.").is_some());
    h.state_mut().editor.as_mut().unwrap().start = "2026-02-03".into();
    settle(&mut h);
    click(&mut h, "Save");
    let e = h.state().entry_at(r(4, MediaKind::Anime)).unwrap();
    assert!(h.state().editor.is_none());
    assert_eq!((e.progress, e.start), (7, FuzzyDate::parse("2026-02-03")));
}

#[test]
fn cancelling_the_editor_changes_nothing() {
    let mut h = harness();
    act(&mut h, Act::Edit(Rc::new(media(4, MediaKind::Anime, "Midnight Ferry"))));
    h.state_mut().editor.as_mut().unwrap().entry.progress = 9;
    click(&mut h, "Cancel");
    assert_eq!(progress(&h, 4), 0);
}

#[test]
fn removing_asks_first() {
    let mut h = harness();
    let m = Rc::new(media(6, MediaKind::Anime, "Dustfall"));
    act(&mut h, Act::AskDelete(m.clone()));
    assert!(h.query_by_label("Remove from your list?").is_some());
    click(&mut h, "Cancel");
    assert!(h.state().entry_at(r(6, MediaKind::Anime)).is_some());
    act(&mut h, Act::AskDelete(m));
    click(&mut h, "Remove");
    assert!(h.state().entry_at(r(6, MediaKind::Anime)).is_none());
    assert!(h.state().bg.store().entry(r(6, MediaKind::Anime)).unwrap().is_none());
}

#[test]
fn rewatching_round_trip() {
    let mut h = harness();
    let m = Rc::new(media(3, MediaKind::Anime, "Iron Orchard"));
    // A finished title is not advanced by accident.
    act(&mut h, Act::Step(m.clone(), 1));
    assert_eq!(progress(&h, 3), 24);
    act(&mut h, Act::Repeat(m.clone()));
    let e = h.state().entry_at(r(3, MediaKind::Anime)).unwrap();
    assert!(e.repeating && e.progress == 0);
    act(&mut h, Act::SetStatus(m, ListStatus::Completed));
    let e = h.state().entry_at(r(3, MediaKind::Anime)).unwrap();
    assert_eq!((e.repeating, e.repeat_count), (false, 1));
}

#[test]
fn every_gesture_does_what_it_says() {
    let mut h = harness();
    let m = Rc::new(media(1, MediaKind::Anime, "Lanterns Over Saltmarsh"));
    let g = |h: &mut H, g| act(h, Act::Gesture(g, m.clone()));
    g(&mut h, GestureAction::Increment);
    assert_eq!(progress(&h, 1), 10);
    g(&mut h, GestureAction::Decrement);
    assert_eq!(progress(&h, 1), 9);
    let status = |h: &H| h.state().entry_at(r(1, MediaKind::Anime)).unwrap().status;
    g(&mut h, GestureAction::Pause);
    assert_eq!(status(&h), ListStatus::Paused);
    g(&mut h, GestureAction::Drop);
    assert_eq!(status(&h), ListStatus::Dropped);
    g(&mut h, GestureAction::Complete);
    assert_eq!(status(&h), ListStatus::Completed);
    g(&mut h, GestureAction::None);
    g(&mut h, GestureAction::Edit);
    assert!(h.state().editor.is_some());
}

#[test]
fn dragging_a_row_triggers_the_swipe_action() {
    let mut h = harness();
    let at = h.get_by_label_contains("Lanterns Over Saltmarsh, Watching").rect().center();
    h.drag_at(at);
    h.step();
    for i in 1..=6 {
        h.hover_at(at + egui::vec2(i as f32 * 20.0, 0.0));
        h.step();
    }
    h.drop_at(at + egui::vec2(120.0, 0.0));
    settle(&mut h);
    assert_eq!(progress(&h, 1), 10);
    assert!(h.state().routes.is_empty(), "a swipe is not a click");
}

#[test]
fn the_calendar_shows_coming_episodes_and_opens_them() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Calendar));
    assert!(h.query_by_label_contains("Today").is_some(), "every day of the week has a heading");
    assert!(h.query_by_label_contains("Iron Orchard").is_none(), "only titles with a coming episode");
    h.get_by_label_contains("Ep 10 · ").click();
    settle(&mut h);
    assert!(matches!(h.state().routes.last(), Some(Route::Media(r)) if r.id == 1));
}

#[test]
fn keyboard_shortcuts() {
    let mut h = harness();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num3);
    settle(&mut h);
    assert_eq!(h.state().tab, Tab::Calendar);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num4);
    settle(&mut h);
    assert_eq!(h.state().tab, Tab::Lists);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num6);
    settle(&mut h);
    assert_eq!(h.state().tab, Tab::Ranking);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num1);
    settle(&mut h);
    act(&mut h, Act::Open(Rc::new(media(1, MediaKind::Anime, "Lanterns Over Saltmarsh"))));
    h.key_press(egui::Key::Plus);
    settle(&mut h);
    assert_eq!(progress(&h, 1), 10);
    h.key_press(egui::Key::E);
    settle(&mut h);
    assert!(h.state().editor.is_some());
}

#[test]
fn command_palette_opens_titles() {
    let mut h = harness();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    settle(&mut h);
    assert!(h.state().command.is_some());
    h.state_mut().command = Some("meridian".into());
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().routes, [Route::Media(r(5, MediaKind::Anime))]);
    assert!(h.state().command.is_none());
}

#[test]
fn episode_notices_offer_to_mark_the_new_episode() {
    let mut h = harness();
    let one = r(1, MediaKind::Anime);
    let e = (*h.state().entry_at(one).unwrap()).clone();
    let ep = e.progress + 1;
    let due = |event| kuro_core::notify::Due { key: "k".into(), at: 0, event, entry: e.clone() };
    let n = h.state().notice(&due(kuro_core::notify::Event::Episode(ep)));
    assert_eq!(n.mark, Some((one, ep)));
    assert!(n.detail.as_deref().is_some_and(|d| d.contains(&format!("{}/", e.progress))));
    assert!(n.link.is_some());
    // An episode already in the list is not offered.
    let old = h.state().notice(&due(kuro_core::notify::Event::Episode(e.progress)));
    assert_eq!(old.mark, None);

    h.state_mut().mark_episode(one, ep);
    settle(&mut h);
    assert_eq!(progress(&h, 1), ep);
    h.state_mut().mark_episode(one, ep - 1);
    assert_eq!(progress(&h, 1), ep, "never moves back");
}

#[test]
fn only_the_title_on_screen_is_marked_open() {
    let mut h = harness();
    let (a, b) = (r(1, MediaKind::Anime), r(5, MediaKind::Anime));
    h.state_mut().routes = vec![Route::Media(a), Route::Media(b)];
    assert!(kuro_app::ui::is_open(h.state(), b));
    assert!(!kuro_app::ui::is_open(h.state(), a), "titles further back are not open");
    h.state_mut().routes.push(Route::Review(b, 9));
    assert!(kuro_app::ui::is_open(h.state(), b), "a review keeps its title marked");
}

#[test]
fn settings_survive_a_restart() {
    let mut h = harness();
    h.state_mut().s.theme = Theme::Light;
    h.state_mut().s.gestures.swipe_left = GestureAction::Drop;
    settle(&mut h);
    let s = h.state().bg.store().settings().unwrap();
    assert_eq!((s.theme, s.gestures.swipe_left), (Theme::Light, GestureAction::Drop));
    assert!(!h.state().p.dark);
}

#[test]
fn every_settings_page_renders() {
    for size in [[1240.0, 820.0], [430.0, 800.0]] {
        let mut h = harness_with(store(), size, |_| {});
        act(&mut h, Act::Go(Tab::Settings));
        for page in SettingsPage::ALL {
            h.state_mut().routes.clear();
            act(&mut h, Act::Push(Route::Settings(page)));
        }
    }
}

#[test]
fn statistics_rows_jump_to_the_list() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Settings));
    act(&mut h, Act::ShowStatus(MediaKind::Anime, ListStatus::Dropped));
    assert!(h.query_by_label_contains("Dustfall, Dropped").is_some());
}

#[test]
fn more_statistics_show_scores_genres_and_years() {
    for size in [[1240.0, 820.0], [430.0, 800.0]] {
        let mut h = harness_with(store(), size, |_| {});
        act(&mut h, Act::Go(Tab::Settings));
        click(&mut h, "More statistics: Anime");
        assert_eq!(h.state().routes.last(), Some(&Route::Stats(MediaKind::Anime)));
        assert!(h.query_by_label_contains("Scores · ").is_some());
        assert!(h.query_by_label_contains("Drama: ").is_some());
        assert!(h.query_by_label_contains("Studio Example: ").is_some());
        act(&mut h, Act::Push(Route::Stats(MediaKind::Manga)));
        assert!(h.query_by_label_contains("Studio Example").is_none(), "no studios for manga");
    }
    let mut h = harness_with(Store::in_memory().unwrap(), [1240.0, 820.0], |_| {});
    act(&mut h, Act::Push(Route::Stats(MediaKind::Anime)));
    assert!(h.query_by_label("Nothing to count yet").is_some());
}

#[test]
fn links_open_titles_searches_and_tabs() {
    let mut h = harness();
    assert!(h.state_mut().open_link("https://anilist.co/anime/3"));
    settle(&mut h);
    assert_eq!(h.state().routes.last(), Some(&Route::Media(r(3, MediaKind::Anime))));
    assert!(h.state_mut().open_link("kuro://search/manga?q=ink"));
    settle(&mut h);
    assert_eq!((h.state().tab, h.state().search.sent.as_str()), (Tab::Search, "ink"));
    assert!(h.state_mut().open_link("kuro://tab/ranking"));
    settle(&mut h);
    assert_eq!(h.state().tab, Tab::Ranking);
    assert!(!h.state_mut().open_link("https://example.com/anime/3"));
}

#[test]
fn custom_lists_are_made_renamed_filled_and_deleted() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Lists));
    click(&mut h, "New list");
    h.state_mut().own_lists.naming.as_mut().unwrap().text = "  Cozy,  nights ".into();
    settle(&mut h);
    click(&mut h, "Create");
    assert_eq!(h.state().s.custom_lists, ["Cozy nights"]);
    assert!(h.query_by_label("This list is empty").is_some());

    // A name already in use is refused, whatever its case.
    act(&mut h, Act::EditLists(ListOp::Create("COZY NIGHTS".into())));
    assert_eq!(h.state().s.custom_lists, ["Cozy nights"]);

    let ferry = Rc::new(media(4, MediaKind::Anime, "Midnight Ferry"));
    act(&mut h, Act::ToggleList(ferry.clone(), "Cozy nights".into()));
    assert_eq!(h.state().entry_at(r(4, MediaKind::Anime)).unwrap().lists(), ["Cozy nights"]);
    assert!(h.query_by_label_contains("Midnight Ferry, ").is_some());

    // The editor offers the list, even to a title that is in none.
    act(&mut h, Act::Edit(Rc::new(media(2, MediaKind::Anime, "x"))));
    click(&mut h, "Cozy nights");
    click(&mut h, "Save");
    assert_eq!(h.state().entry_at(r(2, MediaKind::Anime)).unwrap().lists(), ["Cozy nights"]);

    click(&mut h, "Rename");
    h.state_mut().own_lists.naming.as_mut().unwrap().text = "Warm".into();
    settle(&mut h);
    click(&mut h, "Save");
    assert_eq!(h.state().s.custom_lists, ["Warm"]);
    for id in [2, 4] {
        assert_eq!(h.state().entry_at(r(id, MediaKind::Anime)).unwrap().lists(), ["Warm"]);
    }
    assert_eq!(h.state().own_lists.selected.as_deref(), Some("Warm"));

    click(&mut h, "Delete");
    assert!(h.query_by_label("Delete the list “Warm”?").is_some());
    let confirm = h.state_mut().confirm.take().unwrap().act.unwrap();
    act(&mut h, confirm);
    assert!(h.state().s.custom_lists.is_empty());
    assert!(h.state().entry_at(r(4, MediaKind::Anime)).unwrap().lists().is_empty());
    assert!(h.query_by_label("No custom lists yet").is_some());
}

#[test]
fn custom_lists_on_anilist_change_there_first() {
    let mut h = harness();
    let tokens = kuro_api::Tokens { access: "t".into(), refresh: None, expires_at: i64::MAX, device: None };
    h.state().bg.api.accept_login(Service::AniList, &UserProfile::default(), &tokens).unwrap();
    act(&mut h, Act::ToggleList(Rc::new(media(4, MediaKind::Anime, "x")), "Cozy".into()));
    act(&mut h, Act::EditLists(ListOp::Rename("Cozy".into(), "Warm".into())));
    // Nothing changes until AniList agrees.
    assert!(h.state().own_lists.busy);
    assert_eq!(h.state().entry_at(r(4, MediaKind::Anime)).unwrap().lists(), ["Cozy"]);
    let ctx = h.ctx.clone();
    let op = ListOp::Rename("Cozy".into(), "Warm".into());
    h.state_mut().handle(&ctx, Event::ListsEdited { op: op.clone(), result: Err(ApiError::RateLimited) });
    settle(&mut h);
    assert_eq!(h.state().entry_at(r(4, MediaKind::Anime)).unwrap().lists(), ["Cozy"]);
    let names = Ok(vec!["Later".to_owned(), "Warm".to_owned()]);
    h.state_mut().handle(&ctx, Event::ListsEdited { op, result: names });
    settle(&mut h);
    assert!(!h.state().own_lists.busy);
    assert_eq!(h.state().s.custom_lists, ["Later", "Warm"]);
    assert_eq!(h.state().entry_at(r(4, MediaKind::Anime)).unwrap().lists(), ["Warm"]);
}

#[test]
fn the_ranking_filters_by_place_in_my_list() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Ranking));
    let ctx = h.ctx.clone();
    let query = h.state().ranking_query();
    let items = (1..9).map(|i| media(i, MediaKind::Anime, &format!("Title {i}"))).collect();
    h.state_mut().handle(&ctx, Event::Ranking { query, page: 1, result: Ok(Page { items, more: false }) });
    settle(&mut h);
    let shown = |h: &H, i: u64| h.query_all_by_label_contains(&format!("Title {i}")).next().is_some();
    assert!(shown(&h, 4) && shown(&h, 5));
    h.state_mut().ranking.mine = Mine::NotAdded;
    settle(&mut h);
    assert!(!shown(&h, 4) && !shown(&h, 6) && shown(&h, 7) && shown(&h, 8));
    h.state_mut().ranking.mine = Mine::Status(ListStatus::Planning);
    settle(&mut h);
    assert!(shown(&h, 4) && !shown(&h, 5) && !shown(&h, 7));
    // The filter keeps the loaded pages.
    assert_eq!(h.state().ranking.feed.items.len(), 8);
}

#[test]
fn the_season_filters_by_place_in_my_list() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Seasonal));
    let ctx = h.ctx.clone();
    let query = h.state().season_query();
    let continuing = h.state().season.continuing;
    let items = (1..9).map(|i| media(i, MediaKind::Anime, &format!("Title {i}"))).collect();
    let result = Ok(Page { items, more: false });
    h.state_mut().handle(&ctx, Event::Season { query, continuing, page: 1, result });
    settle(&mut h);
    let shown = |h: &H, i: u64| h.query_all_by_label_contains(&format!("Title {i}")).next().is_some();
    assert!(shown(&h, 4) && shown(&h, 7));
    h.state_mut().season.mine = Mine::Added;
    settle(&mut h);
    assert!(shown(&h, 4) && shown(&h, 5) && !shown(&h, 7));
    h.state_mut().season.mine = Mine::Status(ListStatus::Planning);
    settle(&mut h);
    assert!(shown(&h, 4) && !shown(&h, 5) && !shown(&h, 7));
}

#[test]
fn feeds_page_retry_and_ignore_stale_answers() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Ranking));
    let ctx = h.ctx.clone();
    let q = h.state().ranking_query();
    let page = |ids: std::ops::Range<u64>, more| Page {
        items: ids.map(|i| media(i, MediaKind::Anime, &format!("Title {i}"))).collect(),
        more,
    };
    let send = |h: &mut H, query, n, result| {
        h.state_mut().handle(&ctx, Event::Ranking { query, page: n, result });
        settle(h);
    };
    send(&mut h, q.clone(), 1, Err(ApiError::RateLimited));
    assert!(h.query_by_label_contains("Too many requests").is_some());
    send(&mut h, q.clone(), 1, Ok(page(100..110, true)));
    assert_eq!(h.state().ranking.feed.items.len(), 10);
    assert!(h.state().ranking.feed.error.is_none());
    // Overlapping pages must not duplicate titles.
    send(&mut h, q.clone(), 2, Ok(page(105..115, false)));
    assert_eq!(h.state().ranking.feed.items.len(), 15);
    let mut other = q;
    other.genre = Some("Drama".into());
    send(&mut h, other, 1, Ok(page(500..501, false)));
    assert_eq!(h.state().ranking.feed.items.len(), 15);
}

#[test]
fn adult_titles_stay_hidden_by_default() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Ranking));
    let mut m = media(300, MediaKind::Anime, "Hidden One");
    m.adult = true;
    h.state_mut().ranking.feed = Feed { items: vec![Rc::new(m)], started: true, ..Feed::default() };
    settle(&mut h);
    assert!(h.query_by_label_contains("Hidden One").is_none());
}

#[test]
fn a_newer_version_is_offered_until_skipped() {
    use kuro_api::updates::Release;
    let mut h = harness();
    let ctx = h.ctx.clone();
    let release = |v: &str| Release {
        version: v.into(),
        url: format!("https://github.com/Simdrom/kuro/releases/tag/v{v}"),
        ..Release::default()
    };
    h.state_mut().handle(&ctx, Event::Release(Ok(release("0.0.1"))));
    assert!(h.state().update.is_none(), "an older version is not offered");
    h.state_mut().handle(&ctx, Event::Release(Ok(release("99.0.0"))));
    assert_eq!(h.state().update.as_ref().map(|u| u.version.as_str()), Some("99.0.0"));
    settle(&mut h);
    click(&mut h, "New version");
    assert_eq!(h.state().routes.last(), Some(&Route::Settings(SettingsPage::About)));
    assert!(h.query_by_label("Download").is_some());
    click(&mut h, "Skip this version");
    assert!(h.state().update.is_none());
    h.state_mut().handle(&ctx, Event::Release(Ok(release("99.0.0"))));
    assert!(h.state().update.is_none(), "a skipped version stays skipped");
    h.state_mut().handle(&ctx, Event::Release(Ok(release("99.0.1"))));
    assert!(h.state().update.is_some(), "the next one is offered again");
}

#[test]
fn an_installed_copy_installs_the_newer_version_itself() {
    use kuro_api::updates::Release;
    let mut h = harness();
    let ctx = h.ctx.clone();
    let dl = "https://github.com/Simdrom/kuro/releases/download/v99.0.0/";
    let release = Release {
        version: "99.0.0".into(),
        url: "https://github.com/Simdrom/kuro/releases/tag/v99.0.0".into(),
        setup: format!("{dl}kuro-99.0.0-windows-x64-setup.exe"),
        sums: format!("{dl}SHA256SUMS"),
    };
    h.state_mut().handle(&ctx, Event::Release(Ok(release)));
    h.state_mut().act(Act::Go(Tab::Settings));
    h.state_mut().act(Act::Push(Route::Settings(SettingsPage::About)));
    settle(&mut h);
    assert!(h.query_by_label("Install now").is_none(), "a copy the setup did not install only downloads");
    h.state_mut().installable = true;
    settle(&mut h);
    click(&mut h, "Install now");
    assert!(h.state().installing);
    h.state_mut().handle(&ctx, Event::SetupReady(Err(kuro_api::ApiError::Blocked)));
    assert!(!h.state().installing);
    assert!(h.state().install_error.is_some(), "a failed download is explained");
    settle(&mut h);
    assert!(h.query_by_label("Install now").is_some(), "and can be tried again");
    // The notification's button starts it too, and shows where it goes.
    h.state_mut().routes.clear();
    h.state_mut().act(Act::Go(Tab::Anime));
    h.state_mut().handle(&ctx, Event::InstallUpdate);
    settle(&mut h);
    assert!(h.state().installing);
    assert_eq!(h.state().routes.last(), Some(&Route::Settings(SettingsPage::About)));
    // While it downloads, a window says so and how far it has come.
    settle(&mut h);
    assert!(h.query_by_label("Updating Kuro to 99.0.0").is_some());
    assert!(h.query_by_label("Downloading the update…").is_some(), "size unknown yet");
    h.state().download.set(512, Some(1024));
    settle(&mut h);
    assert!(h.query_by_label("Downloading the update… 50%").is_some());
}

#[test]
fn the_calendar_says_when_an_episode_is_delayed_or_on_a_break() {
    // Tall enough to show the later episodes too.
    let mut h = harness_with(store(), [1240.0, 2600.0], |_| {});
    let ctx = h.ctx.clone();
    let day = 86_400;
    let first = h.state().entry_at(r(1, MediaKind::Anime)).unwrap().media.next_airing.unwrap();
    let mut m = media(1, MediaKind::Anime, "Lanterns Over Saltmarsh");
    m.release = ReleaseStatus::Releasing;
    m.next_airing = Some(Airing { episode: 10, at: first.at + 7 * day });
    h.state_mut().handle(&ctx, Event::Airing(Ok(vec![m.clone()])));
    let e = h.state().entry_at(r(1, MediaKind::Anime)).unwrap();
    assert_eq!(e.media.schedule.delayed_from, Some(first.at));
    act(&mut h, Act::Go(Tab::Calendar));
    assert!(h.query_by_label("Schedule changes").is_some());
    assert!(h.query_by_label_contains("Lanterns Over Saltmarsh: Episode 10 moved from").is_some());
    assert!(h.query_by_label_contains("· Delayed Lanterns Over Saltmarsh").is_some());

    // Episode 10 aired; 11 comes two weeks later.
    m.next_airing = Some(Airing { episode: 11, at: first.at + 21 * day });
    h.state_mut().handle(&ctx, Event::Airing(Ok(vec![m])));
    let s = h.state().entry_at(r(1, MediaKind::Anime)).unwrap().media.schedule;
    assert_eq!((s.previous, s.delayed_from), (Some(first.at + 7 * day), None));
    settle(&mut h);
    assert!(h.query_by_label_contains("On a break: episode 11 airs").is_some());
    assert!(h.query_by_label_contains("moved from").is_none());
}

#[test]
fn airing_updates_do_not_count_as_edits() {
    let mut h = harness();
    let before = h.state().entry_at(r(1, MediaKind::Anime)).unwrap().updated_at;
    let mut m = media(1, MediaKind::Anime, "Lanterns Over Saltmarsh");
    m.next_airing = Some(Airing { episode: 11, at: 4_000_000_000 });
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::Airing(Ok(vec![m])));
    let e = h.state().entry_at(r(1, MediaKind::Anime)).unwrap();
    assert_eq!((e.media.next_airing.unwrap().episode, e.updated_at), (11, before));
    assert!(h.state().bg.store().pending().unwrap().is_empty());
}

#[test]
fn failed_details_offer_a_retry() {
    let mut h = harness();
    let id = r(999, MediaKind::Anime);
    act(&mut h, Act::OpenRef(id));
    let ctx = h.ctx.clone();
    h.state_mut()
        .handle(&ctx, Event::Detail { media: id, result: Err(ApiError::Network("x".into())), fresh: true });
    settle(&mut h);
    click(&mut h, "Retry");
    assert!(h.state().details[&id].loading);
}

#[test]
fn unverified_sign_in_needs_confirmation() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    let login = |h: &mut H| {
        h.state_mut().login = Some(Service::AniList);
        let profile = UserProfile { id: 1, name: "someone".into(), avatar: None };
        let tokens =
            kuro_api::Tokens { access: "t".into(), refresh: None, expires_at: i64::MAX, device: None };
        h.state_mut()
            .handle(&ctx, Event::Login { service: Service::AniList, result: Ok((profile, tokens, false)) });
        settle(h);
    };
    login(&mut h);
    assert!(h.query_by_label("Sign in as someone?").is_some());
    assert!(!h.state().bg.api.is_signed_in(Service::AniList));
    click(&mut h, "Cancel");
    assert!(!h.state().bg.api.is_signed_in(Service::AniList));
    login(&mut h);
    h.get_all_by_label("Sign in").next().unwrap().click();
    settle(&mut h);
    assert!(h.state().bg.api.is_signed_in(Service::AniList));

    // Edits are queued once signed in, and signing out removes the account's data.
    act(&mut h, Act::Step(Rc::new(media(1, MediaKind::Anime, "x")), 1));
    assert_eq!(h.state().bg.store().pending().unwrap().len(), 1);
    act(&mut h, Act::AskSignOut(Service::AniList));
    assert!(h.query_by_label_contains("unsent changes will be lost").is_some());
    click(&mut h, "Sign out");
    assert!(!h.state().bg.api.is_signed_in(Service::AniList));
    assert!(h.state().library(MediaKind::Anime).is_empty());
    assert!(h.state().bg.store().pending().unwrap().is_empty());
}

#[test]
fn a_cancelled_sign_in_is_ignored_when_it_arrives_late() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    let profile = UserProfile { id: 1, name: "late".into(), avatar: None };
    let tokens = kuro_api::Tokens { access: "t".into(), refresh: None, expires_at: i64::MAX, device: None };
    h.state_mut().handle(&ctx, Event::Login { service: Service::Mal, result: Ok((profile, tokens, true)) });
    settle(&mut h);
    assert!(!h.state().bg.api.is_signed_in(Service::Mal));
}

#[test]
fn overview_person_and_review_pages_render() {
    let mut h = harness();
    let id = r(1, MediaKind::Anime);
    h.state_mut().details.entry(id).or_default().data =
        Some(Rc::new(detail(1, MediaKind::Anime, "Lanterns Over Saltmarsh")));
    let titles = vec![media(1, MediaKind::Anime, "Lanterns Over Saltmarsh")];
    h.state_mut().overviews.insert(id, Load::Ready(Rc::new(vec![(Section::Main, titles)])));
    act(&mut h, Act::Push(Route::Overview(id)));
    assert!(h.query_by_label("Seasons").is_some());

    let role = |id, title: &str| VoiceRole {
        character: format!("Hero of {title}"),
        character_image: None,
        role: "MAIN".into(),
        media: media(id, MediaKind::Anime, title),
    };
    let person = PersonDetail {
        person: Person { id: 7, name: "Example Actor".into(), ..Person::default() },
        roles: vec![role(3, "Iron Orchard"), role(1, "Lanterns Over Saltmarsh")],
        ..PersonDetail::default()
    };
    h.state_mut().people.insert(7, Load::Ready(Rc::new(person)));
    act(&mut h, Act::Push(Route::Person(7)));
    assert!(h.query_by_label_contains("Hero of Lanterns").is_some());
    h.state_mut().roles_completed_only = true;
    settle(&mut h);
    assert!(h.query_by_label_contains("Hero of Lanterns").is_none());
    assert!(h.query_by_label_contains("Hero of Iron Orchard").is_some());

    act(&mut h, Act::Push(Route::Review(id, 5)));
    assert!(h.query_by_label("Quiet and lovely.").is_some());
}

#[test]
fn unknown_review_goes_back_instead_of_breaking() {
    let mut h = harness();
    act(&mut h, Act::Push(Route::Review(r(1, MediaKind::Anime), 12345)));
    assert!(h.state().routes.is_empty());
}

#[test]
fn every_tab_layout_and_view_renders() {
    for (sidebar, separate, grid, size) in [
        (true, true, ListLayout::Cards, [1240.0, 820.0]),
        (false, true, ListLayout::Posters, [1240.0, 820.0]),
        (true, false, ListLayout::Table, [900.0, 600.0]),
        (true, true, ListLayout::Table, [430.0, 700.0]),
    ] {
        let mut h = harness_with(store(), size, |s| {
            s.sidebar = sidebar;
            s.separate_tabs = separate;
            s.list_layout = grid;
            s.browse_layout = grid;
            s.season_icon = true;
        });
        for tab in Tab::ALL {
            act(&mut h, Act::Go(tab));
            assert_eq!(h.state().tab, tab);
        }
    }
}

#[test]
fn import_replaces_and_reports_bad_files() {
    let mut h = harness();
    let json = h.state().bg.store().export(Service::AniList).unwrap();
    act(&mut h, Act::Delete(r(1, MediaKind::Anime)));
    act(&mut h, Act::Import(json));
    assert!(h.state().entry_at(r(1, MediaKind::Anime)).is_some());
    act(&mut h, Act::Import("{}".into()));
    assert!(h.state().toast.as_ref().unwrap().error);
}

#[test]
fn muting_a_title_is_remembered() {
    let mut h = harness();
    let id = r(1, MediaKind::Anime);
    act(&mut h, Act::ToggleMute(id));
    assert_eq!(h.state().bg.store().settings().unwrap().notifications.muted, [id]);
    act(&mut h, Act::ToggleMute(id));
    assert!(h.state().s.notifications.muted.is_empty());
}

#[test]
fn large_lists_only_lay_out_visible_rows() {
    let s = Store::in_memory().unwrap();
    for i in 1..=3000 {
        s.put_entry(&entry(i, MediaKind::Anime, &format!("Title {i:04}"), ListStatus::Current, 1)).unwrap();
    }
    let h = harness_with(s, [1240.0, 820.0], |_| {});
    let rows = h.get_all_by_label_contains("Title ").count();
    assert!(rows > 4 && rows < 200, "{rows}");
}

#[test]
fn interactive_elements_have_names() {
    let mut h = harness();
    h.state_mut().details.entry(r(1, MediaKind::Anime)).or_default().data =
        Some(Rc::new(detail(1, MediaKind::Anime, "Lanterns Over Saltmarsh")));
    act(&mut h, Act::Open(Rc::new(media(1, MediaKind::Anime, "Lanterns Over Saltmarsh"))));
    for role in [egui::accesskit::Role::Button, egui::accesskit::Role::CheckBox, egui::accesskit::Role::Tab] {
        for n in h.query_all_by_role(role) {
            let label = n.accesskit_node().label().unwrap_or_default();
            assert!(!label.trim().is_empty(), "{n:?}");
        }
    }
}

#[test]
fn kioku_opens_from_accounts_and_the_palette() {
    // Tall enough for the end of the accounts page.
    let mut h = harness_with(store(), [1240.0, 2400.0], |_| {});
    act(&mut h, Act::Go(Tab::Settings));
    act(&mut h, Act::Push(Route::Settings(SettingsPage::Accounts)));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Kioku").click();
    settle(&mut h);
    assert_eq!(h.state().routes.last(), Some(&Route::Kioku));
    assert!(h.query_by_label_contains("unofficial integration with Crunchyroll").is_some());

    let mut h = harness();
    h.state_mut().command = Some("kiok".into());
    settle(&mut h);
    click(&mut h, "Kioku · Watch history");
    assert_eq!(h.state().routes.last(), Some(&Route::Kioku));
}

#[test]
fn kioku_reviews_before_writing_and_never_imports_twice() {
    // Tall enough for the whole review.
    let mut h = harness_with(store(), [1240.0, 2400.0], |_| {});
    let source = history();
    let found = review(h.state(), &source);
    act(&mut h, Act::Push(Route::Kioku));
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::KiokuReview(Ok(found)));
    settle(&mut h);

    // Nothing is written until the change is confirmed.
    assert_eq!(progress(&h, 1), 9);
    let shown = h.state().kioku.review.clone().unwrap();
    let ticked: Vec<(u64, bool)> = shown.changes.iter().map(|c| (c.media.id, c.selected)).collect();
    // The paused title with a gap is offered, but not ticked; the finished one is not offered.
    assert_eq!(ticked, [(1, true), (5, false)]);
    assert_eq!(shown.settled, ["I24"]);
    assert_eq!(shown.unmatched.len(), 1);
    let boxes: Vec<String> = h
        .query_all_by_role(egui::accesskit::Role::CheckBox)
        .map(|n| n.accesskit_node().label().unwrap_or_default())
        .collect();
    assert_eq!(boxes, ["Lanterns Over Saltmarsh", "Glass Meridian"]);
    assert!(h.query_by_label_contains("Paused in your list").is_some());
    assert!(h.query_by_label_contains("2 episodes in between are not in the history").is_some());

    click(&mut h, "Ignore");
    click(&mut h, "Mark 1 titles");
    assert!(h.query_by_label("Mark 1 titles?").is_some());
    assert_eq!(progress(&h, 1), 9);
    click(&mut h, "Mark");

    let e = h.state().entry_at(r(1, MediaKind::Anime)).unwrap();
    assert_eq!((e.status, e.progress), (ListStatus::Current, 11));
    let done = h.state().entry_at(r(3, MediaKind::Anime)).unwrap();
    assert_eq!((done.status, done.progress), (ListStatus::Completed, 24));
    let paused = h.state().entry_at(r(5, MediaKind::Anime)).unwrap();
    assert_eq!((paused.status, paused.progress), (ListStatus::Paused, 6));
    assert!(h.state().kioku.review.is_none());

    // The same history again: only what was neither applied nor ignored comes back.
    let again = review(h.state(), &source);
    let left: Vec<u64> = again.changes.iter().map(|c| c.media.id).collect();
    assert_eq!((left, again.unmatched.len(), again.settled.len()), (vec![5], 0, 0));
    assert_eq!(progress(&h, 1), 11);
}

#[test]
fn kioku_shows_how_far_a_sync_has_got() {
    use kuro_app::backend::KiokuStep;
    let mut h = harness();
    act(&mut h, Act::Push(Route::Kioku));
    h.state_mut().kioku.syncing = true;
    h.state_mut().kioku.started = Some(h.ctx.input(|i| i.time) - 75.0);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::KiokuProgress(KiokuStep::Reading(4)));
    settle(&mut h);
    assert!(h.query_by_label("Reading the history: page 4").is_some());
    assert!(h.query_by_label_contains("Elapsed: 1:1").is_some());
    h.state_mut().handle(&ctx, Event::KiokuProgress(KiokuStep::Searching { done: 3, total: 10 }));
    settle(&mut h);
    assert!(h.query_by_label("Looking up titles: 3 of 10").is_some());
    // The result ends the progress, whatever it is.
    h.state_mut().handle(&ctx, Event::KiokuReview(Err(kuro_api::ApiError::Unauthorized)));
    settle(&mut h);
    assert!(h.state().kioku.progress.is_none() && !h.state().kioku.syncing);
    assert!(h.state().kioku.took.is_some_and(|t| t >= 75.0));
    assert!(h.query_by_label_contains("session has expired").is_some());
}

#[test]
fn kioku_titles_can_be_chosen_by_hand_and_are_remembered() {
    use kuro_app::app::PickFrom;
    let mut h = harness_with(store(), [1240.0, 2400.0], |_| {});
    let found = review(h.state(), &history());
    act(&mut h, Act::Push(Route::Kioku));
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::KiokuReview(Ok(found)));
    settle(&mut h);
    click(&mut h, "Choose title");
    let picker = h.state().kioku.picker.as_ref().unwrap();
    assert_eq!(picker.text, "A Show Nobody Has Heard Of");
    assert!(h.query_by_label("Which title is “A Show Nobody Has Heard Of”?").is_some());
    // Offline, the search answers through an event, as it would from the network.
    let text = picker.text.clone();
    h.state_mut().kioku.picker.as_mut().unwrap().sent = text.clone();
    let result = Ok(vec![media(4, MediaKind::Anime, "Midnight Ferry")]);
    h.state_mut().handle(&ctx, Event::KiokuFound { text, result });
    settle(&mut h);
    click(&mut h, "Midnight Ferry");

    let r = h.state().kioku.review.clone().unwrap();
    assert!(h.state().kioku.picker.is_none());
    assert!(r.unmatched.is_empty());
    let c = r.changes.iter().find(|c| c.media.id == 4).unwrap();
    assert_eq!(
        (c.before.as_ref().map(|b| b.status), c.after.progress, c.selected),
        (Some(ListStatus::Planning), 1, true)
    );

    // The next sync knows the choice.
    let again = review(h.state(), &history());
    assert!(again.unmatched.is_empty() && again.changes.iter().any(|c| c.media.id == 4));

    // A matched title can be changed the same way.
    let i = h.state().kioku.review.as_ref().unwrap().changes.iter().position(|c| c.media.id == 1).unwrap();
    act(&mut h, Act::KiokuPick(PickFrom::Change(i)));
    assert_eq!(h.state().kioku.picker.as_ref().unwrap().group.items.len(), 3);
}

#[test]
fn kioku_counted_episodes_are_marked() {
    let mut h = harness_with(store(), [1240.0, 2400.0], |_| {});
    let mut items: Vec<_> = (1..=3).map(|n| watched(&format!("M{n}"), "Midnight Ferry", 1, n)).collect();
    for i in &mut items {
        i.estimated = true;
    }
    let found = review(h.state(), &FakeSource(items));
    act(&mut h, Act::Push(Route::Kioku));
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::KiokuReview(Ok(found)));
    settle(&mut h);
    let c = &h.state().kioku.review.as_ref().unwrap().changes[0];
    assert!(c.estimated && c.selected && c.after.progress == 3);
    assert!(h.query_by_label("Episode numbers counted from the history").is_some());
}

#[test]
fn kioku_folds_long_lists_of_series_not_found() {
    let mut h = harness_with(store(), [1240.0, 2400.0], |_| {});
    let items = (1..=5).map(|n| watched(&format!("U{n}"), &format!("Unknown Show {n}"), 1, 1)).collect();
    let found = review(h.state(), &FakeSource(items));
    act(&mut h, Act::Push(Route::Kioku));
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::KiokuReview(Ok(found)));
    settle(&mut h);
    assert!(h.query_by_label_contains("5 series not found").is_some());
    assert!(h.query_by_label_contains("Unknown Show 1").is_none());
    click(&mut h, "Show");
    assert!(h.query_by_label_contains("Unknown Show 1").is_some());
    click(&mut h, "Ignore all");
    let r = h.state().kioku.review.as_ref().unwrap();
    assert!(r.unmatched.is_empty());
    assert_eq!(r.dismissed.len(), 5);
}

#[test]
fn kioku_prime_video_series_without_a_name_show_an_episode() {
    use kuro_api::kioku::HistorySource;
    let file = include_bytes!("../../api/tests/fixtures/kioku/amazon.csv");
    let items = kuro_api::kioku::amazon::Amazon.parse(file).unwrap();
    let mut h = harness_with(store(), [1240.0, 2400.0], |_| {});
    let found = review(h.state(), &FakeSource(items));
    act(&mut h, Act::Push(Route::Kioku));
    assert_eq!(h.get_all_by_label("Import file").count(), 2);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::KiokuReview(Ok(found)));
    settle(&mut h);
    let r = h.state().kioku.review.as_ref().unwrap();
    let nameless: Vec<_> = r.unmatched.iter().filter(|g| g.query() == "Temporada 1").collect();
    assert_eq!(nameless.len(), 2);
    if r.unmatched.len() > 3 {
        click(&mut h, "Show");
    }
    assert!(h.query_by_label("For example: Sin nombre").is_some());
    assert!(h.query_by_label("For example: Otro").is_some());
}

#[test]
fn automatic_backups_are_dated_and_old_ones_are_removed() {
    let dir = std::env::temp_dir().join(format!("kuro-backups-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for old in ["kuro-backup-2020-01-01.json", "kuro-backup-2020-01-02.json", "notes.json"] {
        std::fs::write(dir.join(old), "{}").unwrap();
    }
    let folder = dir.display().to_string();
    let mut h = harness_with(store(), [1240.0, 820.0], |s| {
        s.backup.every = kuro_core::settings::Every::Daily;
        s.backup.folder = folder;
        s.backup.keep = 2;
    });
    for _ in 0..100 {
        if h.state().last_backup.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        settle(&mut h);
    }
    let today = kuro_core::backup::file_name(kuro_app::app::today());
    assert_eq!(h.state().last_backup.as_deref(), Some(today.as_str()));
    let mut names: Vec<_> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["kuro-backup-2020-01-02.json", today.as_str(), "notes.json"]);
    let text = std::fs::read_to_string(dir.join(&today)).unwrap();
    assert!(text.contains("Lanterns Over Saltmarsh"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn action_links_change_the_list_only_when_allowed() {
    let mut h = harness();
    assert!(h.state_mut().open_link("kuro://step/anilist/anime/1?by=2"));
    settle(&mut h);
    assert_eq!(progress(&h, 1), 9, "off by default");

    h.state_mut().s.link_actions = true;
    assert!(h.state_mut().open_link("kuro://step/anilist/anime/1?by=2"));
    settle(&mut h);
    assert_eq!(progress(&h, 1), 11);
    assert!(h.state_mut().open_link("kuro://step/anilist/anime/1?by=-1"));
    settle(&mut h);
    assert_eq!(progress(&h, 1), 10);

    // A finished title stays finished, and titles outside the list are left alone.
    assert!(h.state_mut().open_link("kuro://step/anilist/anime/3"));
    assert!(h.state_mut().open_link("kuro://step/anilist/anime/999"));
    settle(&mut h);
    assert_eq!(progress(&h, 3), 24);
    assert!(h.state().entry_at(r(999, MediaKind::Anime)).is_none());

    assert!(h.state_mut().open_link("kuro://binge/anilist/anime/2"));
    settle(&mut h);
    assert_eq!(h.state().binge, Some(r(2, MediaKind::Anime)));
}

#[test]
fn the_episode_calendar_is_written() {
    let path = std::env::temp_dir().join(format!("kuro-calendar-{}.ics", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let file = path.display().to_string();
    let mut h = harness_with(store(), [1240.0, 820.0], |s| s.calendar_file = file);
    let read = |h: &mut H| {
        for _ in 0..100 {
            if let Ok(t) = std::fs::read_to_string(&path)
                && h.state().calendar_error.is_none()
            {
                return t;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            settle(h);
        }
        panic!("the calendar was not written");
    };
    let text = read(&mut h);
    assert!(text.contains("SUMMARY:Lanterns Over Saltmarsh · Episode 10"), "{text}");
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 1);
    assert!(h.state().calendar_error.is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn titles_left_behind_are_mentioned_once() {
    let s = store();
    let mut old = entry(7, MediaKind::Anime, "Quiet Harbor", ListStatus::Current, 4);
    old.updated_at = kuro_app::backend::now() - 30 * 86_400;
    s.put_entry(&old).unwrap();
    let key = kuro_core::reminders::stale_key(&old);
    let mut h = harness_with(s, [1240.0, 820.0], |s| s.notifications.stale_days = 14);
    settle(&mut h);
    assert!(h.state().bg.store().was_notified(&key).unwrap());
    let fresh = kuro_core::reminders::stale_key(&h.state().entry_at(r(1, MediaKind::Anime)).unwrap());
    assert!(!h.state().bg.store().was_notified(&fresh).unwrap(), "recent titles are left alone");
}

#[test]
fn the_widget_shows_what_was_chosen_and_stays_open() {
    let mut h = harness();
    h.state_mut().s.widget.open = true;
    for (up_next, watching, stats) in [(true, true, true), (false, false, false), (true, false, false)] {
        let w = &mut h.state_mut().s.widget;
        (w.up_next, w.watching, w.stats, w.rows) = (up_next, watching, stats, 3);
        settle(&mut h);
    }
    assert!(h.state().bg.store().settings().unwrap().widget.open, "remembered for the next start");
}

#[test]
fn an_automatic_kioku_check_waits_for_review_and_leaves_nothing_when_empty() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    let found = review(h.state(), &history());
    assert!(!found.changes.is_empty());
    h.state_mut().kioku.background = true;
    h.state_mut().handle(&ctx, Event::KiokuReview(Ok(found)));
    settle(&mut h);
    assert!(h.state().kioku.review.is_some(), "kept for the user to review");
    assert_eq!(progress(&h, 1), 9, "nothing written");

    let mut empty = review(h.state(), &FakeSource(Vec::new()));
    empty.changes.clear();
    h.state_mut().kioku.review = None;
    h.state_mut().kioku.background = true;
    h.state_mut().handle(&ctx, Event::KiokuReview(Ok(empty)));
    assert!(h.state().kioku.review.is_none() && !h.state().kioku.syncing);

    assert!(h.state_mut().open_link("kuro://tab/kioku"));
    settle(&mut h);
    assert_eq!(h.state().routes.last(), Some(&Route::Kioku));
}

#[test]
fn history_files_in_downloads_are_offered_until_handled() {
    let dir = std::env::temp_dir().join(format!("kuro-downloads-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = "Title,Date\n\"Lanterns Over Saltmarsh: Season 1: Ten\",\"11/20/26\"\n";
    std::fs::write(dir.join("NetflixViewingHistory.csv"), csv).unwrap();
    std::fs::write(dir.join("netflix-notes.csv"), "not a history").unwrap();
    let mut h = harness();
    let wait = |h: &mut H| {
        for _ in 0..100 {
            if h.state().kioku.found.is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            settle(h);
        }
    };
    h.state().bg.scan_downloads(dir.clone(), 0);
    wait(&mut h);
    let found = h.state().kioku.found.clone().expect("found");
    assert_eq!(
        (found.platform, found.name().as_str()),
        (kuro_core::kioku::Platform::Netflix, "NetflixViewingHistory.csv")
    );

    act(&mut h, Act::Push(Route::Kioku));
    assert!(h.query_by_label_contains("NetflixViewingHistory.csv").is_some());
    click(&mut h, "Not this file");
    assert!(h.state().kioku.found.is_none());

    // Forgotten files are not offered again.
    h.state().bg.scan_downloads(dir.clone(), 0);
    wait(&mut h);
    assert!(h.state().kioku.found.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toasts_use_their_id_once_and_close_on_click() {
    let mut h = harness();
    let clash = |h: &H| {
        h.output()
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("use of widget ID")))
    };
    for error in [false, true] {
        let text = "Something long enough to wrap onto a second line of the toast, surely.";
        if error {
            h.state_mut().say_error(text);
        } else {
            h.state_mut().say(text);
        }
        settle(&mut h);
        assert!(!clash(&h), "error: {error}");
        click(&mut h, text);
        assert!(h.state().toast.is_none(), "a click closes it (error: {error})");
    }
}

#[test]
fn a_title_menu_works_from_the_keyboard() {
    use egui::{Key, Modifiers};
    let mut h = harness();
    let row = "Lanterns Over Saltmarsh, Watching";
    h.get_by_label_contains(row).focus();
    settle(&mut h);
    assert!(h.query_by_label("Add one +").is_none(), "closed");

    // The Menu key opens it with the focus on its first entry; Enter runs it.
    h.key_press(Key::Menu);
    settle(&mut h);
    assert!(h.query_by_label("Add one +").is_some(), "opened by keyboard");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(progress(&h, 1), 10);
    assert!(h.query_by_label("Add one +").is_none(), "closed after the action");

    // The focus is back on the title, so Shift+F10 opens it again; arrows reach the
    // status submenu (Add one, Remove one, Status), Right enters it.
    h.key_press_modifiers(Modifiers::SHIFT, Key::F10);
    settle(&mut h);
    assert!(h.query_by_label("Add one +").is_some(), "the title kept the focus");
    for k in [Key::ArrowDown, Key::ArrowDown, Key::ArrowRight, Key::ArrowDown, Key::ArrowDown, Key::Enter] {
        h.key_press(k);
        settle(&mut h);
    }
    let e = h.state().entry_at(r(1, MediaKind::Anime)).unwrap();
    assert_eq!(e.status, ListStatus::Paused, "Watching → Completed → Paused");

    // Escape closes it without doing anything, and leaves the list where it was.
    h.key_press(Key::Menu);
    settle(&mut h);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label("Add one +").is_none());
    assert!(h.state().routes.is_empty());
}

#[test]
fn a_title_menu_answers_to_the_key_each_entry_shows() {
    use egui::Key;
    let mut h = harness();
    // Another title is open beside the list: its own + must not fire.
    h.state_mut().details.entry(r(2, MediaKind::Anime)).or_default().data =
        Some(Rc::new(detail(2, MediaKind::Anime, "The Mapmaker")));
    act(&mut h, Act::Push(Route::Media(r(2, MediaKind::Anime))));
    let open = progress(&h, 2);
    let row = "Lanterns Over Saltmarsh, Watching";
    let menu = |h: &mut H| {
        h.get_by_label_contains(row).focus();
        settle(h);
        h.key_press(Key::Menu);
        settle(h);
        assert!(h.query_by_label("Add one +").is_some(), "menu open");
    };
    menu(&mut h);
    h.key_press(Key::Plus);
    settle(&mut h);
    assert_eq!((progress(&h, 1), progress(&h, 2)), (10, open), "only the menu's title moves");

    menu(&mut h);
    h.key_press(Key::E);
    settle(&mut h);
    assert!(h.state().editor.as_ref().is_some_and(|e| e.entry.media.id == 1), "E edits the menu's title");
    h.state_mut().editor = None;
    settle(&mut h);

    menu(&mut h);
    h.key_press(Key::Num3);
    settle(&mut h);
    assert_eq!(h.state().entry_at(r(1, MediaKind::Anime)).unwrap().status, ListStatus::Paused);
}

#[test]
fn a_title_menu_puts_it_in_custom_lists() {
    use egui::Key;
    let mut h = harness();
    act(&mut h, Act::EditLists(ListOp::Create("Cozy".into())));
    act(&mut h, Act::Go(Tab::Anime));
    let open_lists = |h: &mut H| {
        h.get_by_label_contains("Lanterns Over Saltmarsh, Watching").focus();
        settle(h);
        h.key_press(Key::Menu);
        settle(h);
        h.get_by_label("Custom lists").click();
        settle(h);
    };
    open_lists(&mut h);
    h.get_by_label("Cozy").click();
    settle(&mut h);
    assert_eq!(h.state().entry_at(r(1, MediaKind::Anime)).unwrap().lists(), ["Cozy"]);

    h.key_press(Key::Escape);
    settle(&mut h);
    open_lists(&mut h);
    h.get_by_label("New list…").click();
    settle(&mut h);
    assert_eq!(h.state().tab, Tab::Lists);
    assert!(h.state().own_lists.naming.is_some());
}

#[test]
fn friends_show_what_they_watch_and_the_titles_in_common() {
    use kuro_core::friends::{Friend, FriendProfile};
    let mut h = harness();
    h.state_mut().friend_text = "https://myanimelist.net/profile/Reader".into();
    act(&mut h, Act::AddFriend);
    let friend = Friend { service: Service::Mal, name: "Reader".into() };
    assert_eq!(h.state().s.friends, std::slice::from_ref(&friend));
    assert!(h.state().friend_text.is_empty());
    h.state_mut().friend_text = "@reader".into();
    h.state_mut().friend_service = Service::Mal;
    act(&mut h, Act::AddFriend);
    assert_eq!(h.state().s.friends.len(), 1, "names ignore case");

    act(&mut h, Act::Go(Tab::Friends));
    assert!(h.query_by_label_contains("Open Reader’s profile").is_some());
    // Their list is on MyAnimeList; one title is also on the user's AniList list.
    let theirs = |id: u64, title: &str, score| {
        let mut m = media(id, MediaKind::Anime, title);
        (m.service, m.anilist_id, m.mal_id) = (Service::Mal, None, Some(id));
        let mut e = ListEntry::new(m);
        (e.status, e.progress, e.score) = (ListStatus::Current, 3, score);
        e
    };
    let profile = FriendProfile {
        name: "Reader".into(),
        avatar: None,
        entries: vec![theirs(1001, "Lanterns Over Saltmarsh", 80), theirs(5555, "Paper Comet", 0)],
    };
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::Friend { friend: friend.clone(), result: Ok(profile), fresh: true });
    settle(&mut h);
    assert!(h.query_by_label_contains("Ep 3 Paper Comet").is_some());

    click(&mut h, "Open Reader’s profile");
    assert_eq!(h.state().routes.last(), Some(&Route::Friend(friend.clone())));
    assert!(h.query_by_label_contains("In common · 1").is_some());
    assert!(h.query_by_label_contains("Lanterns Over Saltmarsh, Them 8 · You").is_some());

    act(&mut h, Act::RemoveFriend(friend));
    assert!(h.state().s.friends.is_empty());
    assert!(h.state().routes.is_empty());
}

#[test]
fn friends_compare_tastes_and_recommend_what_they_loved() {
    use kuro_core::friends::{Friend, FriendProfile};
    let mut h = harness();
    let mut mine = (*h.state().entry_at(r(2, MediaKind::Anime)).unwrap()).clone();
    mine.score = 70;
    h.state_mut().save(&mine);
    let friend = Friend { service: Service::Mal, name: "Reader".into() };
    h.state_mut().s.friends.push(friend.clone());
    let theirs = |id: u64, title: &str, status, score| {
        let mut m = media(id, MediaKind::Anime, title);
        (m.service, m.anilist_id, m.mal_id) = (Service::Mal, None, Some(id));
        let mut e = ListEntry::new(m);
        (e.status, e.score) = (status, score);
        e
    };
    // Scored by both: 90/80, 85/85 and 70/60.
    let entries = vec![
        theirs(1001, "Lanterns Over Saltmarsh", ListStatus::Completed, 80),
        theirs(1003, "Iron Orchard", ListStatus::Completed, 85),
        theirs(1002, "The Mapmaker", ListStatus::Current, 60),
        theirs(7777, "Quiet Signal", ListStatus::Completed, 95),
        theirs(8888, "Loud Noise", ListStatus::Completed, 60),
    ];
    let profile = FriendProfile { name: "Reader".into(), avatar: None, entries };
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Event::Friend { friend: friend.clone(), result: Ok(profile), fresh: true });
    act(&mut h, Act::Go(Tab::Friends));
    assert!(h.query_by_label_contains("93% taste match").is_some());
    assert!(h.query_by_label("Your friends recommend").is_some());
    assert!(h.query_by_label_contains("★ 9.5 · Reader Quiet Signal").is_some());
    assert!(h.query_by_label_contains("Loud Noise").is_none(), "only what they scored well");

    act(&mut h, Act::Push(Route::Friend(friend)));
    assert!(h.query_by_label("Loved by Reader, not in your list").is_some());
    assert!(h.query_by_label_contains("★ 9.5 Quiet Signal").is_some());
    assert!(h.query_by_label("0.7 lower than you on average").is_some());
    assert!(h.query_by_label("93%").is_some());
}

#[test]
fn a_missing_friend_says_so_and_can_be_retried() {
    use kuro_core::friends::Friend;
    let mut h = harness();
    h.state_mut().friend_text = "nobody".into();
    act(&mut h, Act::AddFriend);
    act(&mut h, Act::Go(Tab::Friends));
    let friend = Friend { service: h.state().s.primary, name: "nobody".into() };
    let ctx = h.ctx.clone();
    h.state_mut()
        .handle(&ctx, Event::Friend { friend: friend.clone(), result: Err(ApiError::NotFound), fresh: true });
    settle(&mut h);
    assert!(h.query_by_label_contains("No user with this name").is_some());
    click(&mut h, "Retry");
    assert!(h.state().friends[&friend].loading);
}

fn comic(dir: &std::path::Path, pages: usize) -> std::path::PathBuf {
    use std::io::Write;
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 6, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let path = dir.join("Saltmarsh vol 1.cbz");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 1..=pages {
        zip.start_file(format!("{i}.png"), options).unwrap();
        zip.write_all(&png).unwrap();
    }
    zip.finish().unwrap();
    path
}

/// Lets the background threads of the reader answer.
fn wait(h: &mut H, done: impl Fn(&App) -> bool) {
    for _ in 0..200 {
        settle(h);
        if done(h.state()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(done(h.state()), "the reader did not get there");
}

#[test]
fn a_comic_opens_and_pages_stop_at_the_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Manga));
    act(&mut h, Act::OpenReaderFile(comic(dir.path(), 3)));
    wait(&mut h, |a| a.reader.is_some());
    assert_eq!(h.state().routes.last(), Some(&Route::Reader));
    wait(&mut h, |a| {
        a.reader
            .as_ref()
            .is_some_and(|r| matches!(r.slots.get(&0), Some(kuro_app::app::ReaderSlot::Ready(_))))
    });
    assert!(h.query_by_label("Page 1 of 3").is_some());
    act(&mut h, Act::ReaderMove(1));
    assert!(h.query_by_label("Page 2 of 3").is_some());
    act(&mut h, Act::ReaderMove(5));
    assert!(h.query_by_label("Page 3 of 3").is_some());
    act(&mut h, Act::ReaderMove(-9));
    assert!(h.query_by_label("Page 1 of 3").is_some());
    act(&mut h, Act::Back);
    assert!(h.state().reader.is_none());
    assert!(h.state().routes.is_empty());
}

#[test]
fn a_file_that_is_not_a_comic_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.cbz");
    std::fs::write(&bad, b"nope").unwrap();
    let mut h = harness();
    act(&mut h, Act::OpenReaderFile(bad));
    wait(&mut h, |a| a.toast.as_ref().is_some_and(|t| t.error));
    assert!(h.state().reader.is_none());
    assert!(h.state().routes.is_empty());
}

fn open_comic(h: &mut H, dir: &std::path::Path, pages: usize) {
    act(h, Act::Go(Tab::Manga));
    act(h, Act::OpenReaderFile(comic(dir, pages)));
    wait(h, |a| {
        a.reader
            .as_ref()
            .is_some_and(|r| r.slots.values().any(|s| matches!(s, kuro_app::app::ReaderSlot::Ready(_))))
    });
}

#[test]
fn right_to_left_turns_pages_the_other_way_round() {
    use kuro_core::settings::ReadMode;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open_comic(&mut h, dir.path(), 5);
    act(&mut h, Act::ReaderMode(ReadMode::PagedRtl));
    assert_eq!(h.state().reader.as_ref().unwrap().prefs.mode, ReadMode::PagedRtl);
    // The arrow on the right goes back, the one on the left goes on.
    click(&mut h, "Previous page");
    assert!(h.query_by_label("Page 1 of 5").is_some());
    click(&mut h, "Next page");
    assert!(h.query_by_label("Page 2 of 5").is_some());
    let r = h.state().reader.as_ref().unwrap();
    assert!(r.slots.len() <= 3, "paged keeps a page and its neighbours");
}

#[test]
fn continuous_mode_scrolls_and_keeps_few_pages_in_memory() {
    use kuro_core::settings::ReadMode;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open_comic(&mut h, dir.path(), 60);
    act(&mut h, Act::ReaderMode(ReadMode::Continuous));
    wait(&mut h, |a| {
        a.reader
            .as_ref()
            .is_some_and(|r| r.slots.values().any(|s| matches!(s, kuro_app::app::ReaderSlot::Ready(_))))
    });
    act(&mut h, Act::ReaderPage(30));
    wait(&mut h, |a| {
        a.reader
            .as_ref()
            .is_some_and(|r| matches!(r.slots.get(&30), Some(kuro_app::app::ReaderSlot::Ready(_))))
    });
    settle(&mut h);
    let r = h.state().reader.as_ref().unwrap();
    assert_eq!(r.page, 30);
    assert!(r.slots.len() <= kuro_app::app::CONTINUOUS_MAX, "{} pages alive", r.slots.len());
    assert!(r.slots.keys().all(|&i| (28..=34).contains(&i)));
    act(&mut h, Act::ReaderPage(999));
    assert!(h.query_by_label("Page 60 of 60").is_some());
}

#[test]
fn fit_and_zoom_change_without_losing_the_page() {
    use kuro_core::settings::ReadFit;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open_comic(&mut h, dir.path(), 3);
    act(&mut h, Act::ReaderFit(ReadFit::Width));
    act(&mut h, Act::ReaderZoom(1.25));
    act(&mut h, Act::ReaderZoom(1.25));
    let r = h.state().reader.as_ref().unwrap();
    assert_eq!(r.prefs.fit, ReadFit::Width);
    assert!((r.prefs.zoom - 1.5625).abs() < 1e-4);
    act(&mut h, Act::ReaderZoom(0.0));
    assert_eq!(h.state().reader.as_ref().unwrap().prefs.zoom, 1.0);
    act(&mut h, Act::ReaderFit(ReadFit::Actual));
    assert!(h.query_by_label("Page 1 of 3").is_some());
}

#[test]
fn a_comic_opens_with_the_default_mode_from_settings() {
    use kuro_core::settings::{ReadFit, ReadMode};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    h.state_mut().s.reader_mode = ReadMode::PagedRtl;
    h.state_mut().s.reader_fit = ReadFit::Height;
    open_comic(&mut h, dir.path(), 2);
    let r = h.state().reader.as_ref().unwrap();
    assert_eq!((r.prefs.mode, r.prefs.fit), (ReadMode::PagedRtl, ReadFit::Height));
}

fn comic_in(dir: &std::path::Path, name: &str, pages: usize) -> std::path::PathBuf {
    let sub = dir.join(name);
    std::fs::create_dir_all(&sub).unwrap();
    comic(&sub, pages)
}

fn stored(h: &H, path: &std::path::Path) -> kuro_core::library::Book {
    h.state().bg.store().book_by_path(path).unwrap().unwrap()
}

#[test]
fn a_book_is_remembered_with_its_page_and_view_and_resumes() {
    use kuro_core::settings::{ReadFit, ReadMode};
    let dir = tempfile::tempdir().unwrap();
    let path = comic_in(dir.path(), "a", 5);
    let mut h = harness();
    act(&mut h, Act::OpenReaderFile(path.clone()));
    wait(&mut h, |a| a.reader.is_some());
    let book = stored(&h, &path);
    assert_eq!((book.pages, book.last_page, book.title.as_str()), (5, 0, "Saltmarsh vol 1"));
    act(&mut h, Act::ReaderMove(3));
    act(&mut h, Act::ReaderMode(ReadMode::PagedRtl));
    act(&mut h, Act::ReaderFit(ReadFit::Width));
    // Closing saves what is pending, whatever the spacing of the writes.
    act(&mut h, Act::Back);
    let book = stored(&h, &path);
    assert_eq!(book.last_page, 3);
    assert_eq!(book.mode.as_deref(), Some("rtl/width/1.00"));

    // Reading it again goes where it was left, in the same mode.
    act(&mut h, Act::OpenReaderFile(path.clone()));
    wait(&mut h, |a| a.reader.is_some());
    let r = h.state().reader.as_ref().unwrap();
    assert_eq!((r.page, r.prefs.mode, r.prefs.fit), (3, ReadMode::PagedRtl, ReadFit::Width));
    assert!(h.query_by_label("Page 4 of 5").is_some());
}

#[test]
fn views_are_not_kept_when_the_setting_is_off() {
    use kuro_core::settings::ReadMode;
    let dir = tempfile::tempdir().unwrap();
    let path = comic_in(dir.path(), "a", 3);
    let mut h = harness();
    h.state_mut().s.reader_remember = false;
    act(&mut h, Act::OpenReaderFile(path.clone()));
    wait(&mut h, |a| a.reader.is_some());
    act(&mut h, Act::ReaderMove(1));
    act(&mut h, Act::ReaderMode(ReadMode::Continuous));
    act(&mut h, Act::Back);
    let book = stored(&h, &path);
    assert_eq!((book.last_page, book.mode), (1, None));
}

#[test]
fn a_damaged_view_in_the_library_falls_back_to_the_defaults() {
    use kuro_core::settings::ReadMode;
    let dir = tempfile::tempdir().unwrap();
    let path = comic_in(dir.path(), "a", 3);
    let mut h = harness();
    act(&mut h, Act::OpenReaderFile(path.clone()));
    wait(&mut h, |a| a.reader.is_some());
    act(&mut h, Act::Back);
    let id = stored(&h, &path).id;
    h.state().bg.store().set_book_mode(id, Some("sideways/???")).unwrap();
    h.state_mut().s.reader_mode = ReadMode::PagedRtl;
    act(&mut h, Act::OpenReaderFile(path));
    wait(&mut h, |a| a.reader.is_some());
    assert_eq!(h.state().reader.as_ref().unwrap().prefs.mode, ReadMode::PagedRtl);
}

#[test]
fn the_library_tab_lists_books_latest_first_and_continues_reading() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (comic_in(dir.path(), "a", 4), comic_in(dir.path(), "b", 9));
    let mut h = harness();
    h.state().bg.store().add_book(&book_of("Older", &a, 4), 100).unwrap();
    h.state().bg.store().add_book(&book_of("Newer", &b, 9), 200).unwrap();
    h.state().bg.store().set_book_page(2, 4, 300).unwrap();
    act(&mut h, Act::Go(Tab::Library));
    wait(&mut h, |a| !a.shelf.checking && a.shelf.status.len() == 2);
    assert!(h.query_by_label_contains("Open book: Newer").is_some());
    assert!(
        h.query_by_label_contains("5 / 9 · Reading").is_some()
            || h.query_by_label_contains("5 / 9").is_some()
    );
    assert_eq!(h.state().shelf.books[0].title, "Newer");
    assert_eq!(h.state().shelf.latest().unwrap().path, b);
    click(&mut h, "Continue reading");
    wait(&mut h, |a| a.reader.is_some());
    assert_eq!(h.state().reader.as_ref().unwrap().page, 4);
}

fn book_of(title: &str, path: &std::path::Path, pages: u32) -> kuro_core::library::NewBook {
    kuro_core::library::NewBook {
        path: path.to_owned(),
        kind: kuro_core::library::BookKind::Archive,
        title: title.into(),
        pages,
        size: std::fs::metadata(path).ok().map(|m| m.len()),
    }
}

#[test]
fn an_empty_library_says_so() {
    let mut h = harness();
    act(&mut h, Act::Go(Tab::Library));
    assert!(h.query_by_label_contains("Your library is empty").is_some());
    assert!(h.query_by_label("Add a file").is_some());
    assert!(h.query_by_label("Add a folder").is_some());
}

#[test]
fn a_deleted_book_is_marked_and_can_be_removed_but_never_opened() {
    let dir = tempfile::tempdir().unwrap();
    let path = comic_in(dir.path(), "a", 3);
    let mut h = harness();
    let id = h.state().bg.store().add_book(&book_of("Gone", &path, 3), 100).unwrap().id;
    std::fs::remove_file(&path).unwrap();
    act(&mut h, Act::Go(Tab::Library));
    wait(&mut h, |a| a.shelf.status.contains_key(&id));
    assert!(h.query_by_label_contains("Missing").is_some());
    assert!(h.query_by_label("Locate…").is_some());
    assert!(h.state().shelf.latest().is_none());
    click(&mut h, "Remove Gone from the library");
    assert!(h.state().bg.store().book(id).unwrap().is_none());
    assert!(h.query_by_label_contains("Your library is empty").is_some());
}

#[test]
fn a_moved_book_is_found_and_relocated_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let (moved, other) = (comic_in(dir.path(), "a", 3), comic_in(dir.path(), "b", 3));
    let mut h = harness();
    let id = h.state().bg.store().add_book(&book_of("Moved", &moved, 3), 100).unwrap().id;
    // Another book in the folder where the first one will be.
    let other = {
        let o = other.with_file_name("other.cbz");
        std::fs::rename(comic_in(dir.path(), "b", 3), &o).unwrap();
        o
    };
    h.state().bg.store().add_book(&book_of("Other", &other, 3), 50).unwrap();
    let new = other.with_file_name(moved.file_name().unwrap());
    std::fs::rename(&moved, &new).unwrap();
    act(&mut h, Act::Go(Tab::Library));
    wait(&mut h, |a| a.shelf.status.contains_key(&id));
    assert!(matches!(h.state().shelf.status[&id], kuro_core::library::Status::Moved(_)));
    click(&mut h, "Use the new location");
    assert_eq!(h.state().bg.store().book(id).unwrap().unwrap().path, new);
    wait(&mut h, |a| matches!(a.shelf.status.get(&id), Some(kuro_core::library::Status::Present)));
}

#[test]
fn a_folder_of_images_becomes_a_book() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Chapter 1");
    std::fs::create_dir(&folder).unwrap();
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 6, image::Rgba([1, 2, 3, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    for i in 1..=2 {
        std::fs::write(folder.join(format!("{i}.png")), &png).unwrap();
    }
    let mut h = harness();
    act(&mut h, Act::OpenReaderFile(folder.clone()));
    wait(&mut h, |a| a.reader.is_some());
    let book = stored(&h, &folder);
    assert_eq!(
        (book.kind, book.title.as_str(), book.pages),
        (kuro_core::library::BookKind::Folder, "Chapter 1", 2)
    );
}

#[test]
fn settings_offer_the_library_in_the_reader_section() {
    let mut h = harness();
    act(&mut h, Act::Push(Route::Settings(SettingsPage::Reader)));
    assert!(!h.query_all_by_label("Remember the view of each book").collect::<Vec<_>>().is_empty());
    assert!(h.query_by_label_contains("Books in your library").is_some());
}

// Progress and the link with My Manga

fn manga(id: u64) -> MediaRef {
    r(id, MediaKind::Manga)
}

/// Opens a comic called `name` (a title the list can be matched with) and links it to `to`.
fn open_linked(h: &mut H, dir: &std::path::Path, name: &str, pages: usize, to: Option<MediaRef>) -> i64 {
    let path = comic_in(dir, name, pages);
    let titled = path.with_file_name(format!("{name}.cbz"));
    std::fs::rename(&path, &titled).unwrap();
    act(h, Act::OpenReaderFile(titled.clone()));
    wait(h, |a| a.reader.is_some());
    let id = stored(h, &titled).id;
    if let Some(to) = to {
        act(h, Act::LinkChoose(id, to));
    }
    id
}

fn manga_progress(h: &H, id: u64) -> (u32, u32) {
    let e = h.state().entry_at(manga(id)).unwrap();
    (e.progress, e.progress_volumes)
}

#[test]
fn a_book_is_linked_shown_and_unlinked() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let id = open_linked(&mut h, dir.path(), "Ink Chapter 60", 3, None);
    assert!(h.query_by_label("Link to My Manga…").is_some());
    act(&mut h, Act::LinkBook(id));
    h.get_by_label_contains("Ink & Ember").click();
    settle(&mut h);
    assert!(h.state().link_pick.is_none());
    assert_eq!(h.state().bg.store().book(id).unwrap().unwrap().link, Some(manga(20)));
    assert!(h.query_by_label_contains("Linked to Ink & Ember").is_some());
    // The tab shows it too.
    act(&mut h, Act::Go(Tab::Library));
    assert!(h.query_by_label_contains("Linked to Ink & Ember").is_some());
    act(&mut h, Act::LinkRemove(id));
    assert_eq!(h.state().bg.store().book(id).unwrap().unwrap().link, None);
}

#[test]
fn reaching_the_last_page_asks_once_and_confirming_marks_the_chapter() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open_linked(&mut h, dir.path(), "Ink Chapter 60", 3, Some(manga(20)));
    act(&mut h, Act::ReaderMove(1));
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
    act(&mut h, Act::ReaderMove(1));
    assert!(h.query_by_label_contains("Mark chapter 60 of Ink & Ember as read?").is_some());
    assert_eq!(manga_progress(&h, 20).0, 57);
    click(&mut h, "Mark as read");
    assert_eq!(manga_progress(&h, 20).0, 60);
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
    // The usual toast can undo it.
    click(&mut h, "Undo");
    assert_eq!(manga_progress(&h, 20).0, 57);
    // Going away and back to the last page does not ask again.
    act(&mut h, Act::ReaderPage(0));
    act(&mut h, Act::ReaderMove(9));
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
    assert_eq!(manga_progress(&h, 20).0, 57);
}

#[test]
fn dismissing_the_question_changes_nothing_and_does_not_ask_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open_linked(&mut h, dir.path(), "Ink Chapter 60", 2, Some(manga(20)));
    act(&mut h, Act::ReaderMove(1));
    click(&mut h, "Not now");
    assert_eq!(manga_progress(&h, 20).0, 57);
    act(&mut h, Act::ReaderPage(0));
    act(&mut h, Act::ReaderPage(1));
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
}

#[test]
fn the_automatic_setting_marks_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    h.state_mut().s.reader_auto_mark = true;
    open_linked(&mut h, dir.path(), "Ink Chapter 60", 2, Some(manga(20)));
    act(&mut h, Act::ReaderMove(1));
    assert_eq!(manga_progress(&h, 20).0, 60);
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
    assert!(h.query_by_label("Undo").is_some());
    // Reading it again does not mark twice.
    act(&mut h, Act::Back);
    open_linked(&mut h, dir.path(), "Ink Chapter 60", 2, None);
    act(&mut h, Act::ReaderPage(0));
    act(&mut h, Act::ReaderMove(1));
    assert_eq!(manga_progress(&h, 20).0, 60);
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
}

#[test]
fn chapters_already_read_are_not_asked_about_and_volumes_move_the_volumes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    // Chapter 10 is behind chapter 57.
    open_linked(&mut h, dir.path(), "Ink Chapter 10", 2, Some(manga(20)));
    act(&mut h, Act::ReaderMove(1));
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
    act(&mut h, Act::Back);

    // A volume marks volumes only, and never the chapters.
    h.state_mut().s.reader_auto_mark = true;
    open_linked(&mut h, dir.path(), "Ink Vol 9", 2, Some(manga(20)));
    act(&mut h, Act::ReaderMove(1));
    assert_eq!(manga_progress(&h, 20), (57, 9));
}

#[test]
fn a_book_without_a_number_asks_for_the_next_chapter_and_never_marks_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    h.state_mut().s.reader_auto_mark = true;
    open_linked(&mut h, dir.path(), "Ink", 2, Some(manga(20)));
    act(&mut h, Act::ReaderMove(1));
    assert_eq!(manga_progress(&h, 20).0, 57);
    assert!(h.query_by_label_contains("Mark chapter 58 of Ink & Ember as read?").is_some());
    click(&mut h, "Mark as read");
    assert_eq!(manga_progress(&h, 20).0, 58);
}

#[test]
fn a_link_to_a_removed_entry_is_broken_and_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let id = open_linked(&mut h, dir.path(), "Ink Chapter 60", 2, Some(manga(20)));
    act(&mut h, Act::Delete(manga(20)));
    // The store keeps the link; the screen says it is broken.
    assert_eq!(h.state().bg.store().book(id).unwrap().unwrap().link, Some(manga(20)));
    assert!(h.query_by_label_contains("Broken link").is_some());
    act(&mut h, Act::ReaderMove(1));
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
    // The link can be replaced.
    act(&mut h, Act::LinkChoose(id, manga(21)));
    assert!(h.query_by_label_contains("Linked to Hollow Bell").is_some());
    act(&mut h, Act::ReaderPage(0));
    act(&mut h, Act::ReaderMove(1));
    // Hollow Bell is complete: chapter 60 is behind, nothing to ask.
    assert!(h.state().reader.as_ref().unwrap().prompt.is_none());
}

#[test]
fn a_link_to_another_kind_of_title_is_broken() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let id = open_linked(&mut h, dir.path(), "Ink Chapter 60", 2, None);
    h.state().bg.store().link_book(id, Some(r(1, MediaKind::Anime))).unwrap();
    act(&mut h, Act::Back);
    open_linked(&mut h, dir.path(), "Ink Chapter 60", 2, None);
    assert!(matches!(h.state().link_state(Some(r(1, MediaKind::Anime))), kuro_app::app::LinkState::Broken));
}

#[test]
fn marking_a_chapter_queues_it_for_the_services_when_signed_in() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let tokens = kuro_api::Tokens { access: "t".into(), refresh: None, expires_at: i64::MAX, device: None };
    h.state().bg.api.accept_login(Service::AniList, &UserProfile::default(), &tokens).unwrap();
    open_linked(&mut h, dir.path(), "Ink Chapter 60", 2, Some(manga(20)));
    act(&mut h, Act::ReaderMove(1));
    click(&mut h, "Mark as read");
    assert_eq!(manga_progress(&h, 20).0, 60);
    let stored = h.state().bg.store().entry(manga(20)).unwrap().unwrap();
    assert_eq!(stored.progress, 60);
    // Offline or not, the change is kept until the service has it.
    assert!(h.state().unsynced >= 1 || !h.state().bg.store().pending().unwrap().is_empty());
}

#[test]
fn the_reader_settings_offer_the_automatic_mark() {
    let mut h = harness();
    act(&mut h, Act::Push(Route::Settings(SettingsPage::Reader)));
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Mark chapters as read on the last page")
        .click();
    settle(&mut h);
    assert!(h.state().s.reader_auto_mark);
}

// PDF and EPUB

/// A PDF with `pages` pages, each a small raw RGB picture. Built here, byte by byte.
fn pdf_file(dir: &std::path::Path, name: &str, pages: usize) -> std::path::PathBuf {
    let mut objects: Vec<Vec<u8>> = vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()];
    let kids: String = (0..pages).map(|i| format!("{} 0 R ", 3 + i * 3)).collect();
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>").into_bytes());
    for i in 0..pages {
        let page = 3 + i * 3;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",
                page + 2,
                page + 1
            )
            .into_bytes(),
        );
        let draw = b"q 200 0 0 300 0 0 cm /Im0 Do Q";
        let mut content = format!("<< /Length {} >>\nstream\n", draw.len()).into_bytes();
        content.extend(draw);
        content.extend(b"\nendstream");
        objects.push(content);
        let pixels = [(i * 40) as u8, 90, 200, 10, 20, 30, 200, 100, 50, 0, 0, 0];
        let mut image = format!(
            "<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",
            pixels.len()
        )
        .into_bytes();
        image.extend(pixels);
        image.extend(b"\nendstream");
        objects.push(image);
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1)
            .into_bytes(),
    );
    let path = dir.join(format!("{name}.pdf"));
    std::fs::write(&path, out).unwrap();
    path
}

/// An EPUB of `pages` picture pages. The spine runs backwards through the file
/// names, which is how the reading order is told apart from the alphabetical one.
fn epub_file(dir: &std::path::Path, name: &str, pages: usize) -> std::path::PathBuf {
    use std::io::Write;
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(4, 6, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let path = dir.join(format!("{name}.epub"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut put = |name: &str, data: &[u8]| {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    };
    put("mimetype", b"application/epub+zip");
    put(
        "META-INF/container.xml",
        br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    );
    let manifest: String = (1..=pages)
        .map(|i| {
            format!(
                r#"<item id="p{i}" href="p{i:02}.xhtml" media-type="application/xhtml+xml"/><item id="i{i}" href="img{i:02}.png" media-type="image/png"/>"#
            )
        })
        .collect();
    let spine: String = (1..=pages).rev().map(|i| format!(r#"<itemref idref="p{i}"/>"#)).collect();
    put(
        "OEBPS/content.opf",
        format!(r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><manifest>{manifest}</manifest><spine>{spine}</spine></package>"#)
            .as_bytes(),
    );
    for i in 1..=pages {
        put(
            &format!("OEBPS/p{i:02}.xhtml"),
            format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><img src="img{i:02}.png"/></body></html>"#
            )
            .as_bytes(),
        );
        put(&format!("OEBPS/img{i:02}.png"), &png);
    }
    zip.finish().unwrap();
    path
}

fn all_pages_ready(h: &mut H, pages: usize) {
    wait(h, |a| {
        a.reader.as_ref().is_some_and(|r| {
            (0..pages.min(2)).all(|i| matches!(r.slots.get(&i), Some(kuro_app::app::ReaderSlot::Ready(_))))
        })
    });
}

#[test]
fn a_pdf_opens_pages_resumes_and_lands_in_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = pdf_file(dir.path(), "Saltmarsh vol 2", 3);
    let mut h = harness();
    act(&mut h, Act::OpenReaderFile(path.clone()));
    wait(&mut h, |a| a.reader.is_some());
    assert_eq!(h.state().routes.last(), Some(&Route::Reader));
    all_pages_ready(&mut h, 3);
    assert!(h.query_by_label("Page 1 of 3").is_some());
    let book = stored(&h, &path);
    assert_eq!((book.pages, book.last_page, book.title.as_str()), (3, 0, "Saltmarsh vol 2"));
    act(&mut h, Act::ReaderMove(1));
    assert!(h.query_by_label("Page 2 of 3").is_some());
    act(&mut h, Act::ReaderMove(9));
    assert!(h.query_by_label("Page 3 of 3").is_some());
    wait(&mut h, |a| {
        a.reader
            .as_ref()
            .is_some_and(|r| matches!(r.slots.get(&2), Some(kuro_app::app::ReaderSlot::Ready(_))))
    });
    act(&mut h, Act::ReaderMove(-9));
    assert!(h.query_by_label("Page 1 of 3").is_some());
    act(&mut h, Act::ReaderMove(1));
    act(&mut h, Act::Back);
    assert_eq!(stored(&h, &path).last_page, 1);
    // It resumes where it was left, and the library tab lists it.
    act(&mut h, Act::OpenReaderFile(path));
    wait(&mut h, |a| a.reader.is_some());
    assert!(h.query_by_label("Page 2 of 3").is_some());
    act(&mut h, Act::Back);
    act(&mut h, Act::Go(Tab::Library));
    assert!(h.query_all_by_label_contains("Saltmarsh vol 2").next().is_some());
}

#[test]
fn an_epub_opens_in_spine_order_pages_resumes_and_lands_in_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = epub_file(dir.path(), "Saltmarsh vol 3", 4);
    let mut h = harness();
    act(&mut h, Act::OpenReaderFile(path.clone()));
    wait(&mut h, |a| a.reader.is_some());
    all_pages_ready(&mut h, 4);
    // The spine runs from the last image file to the first.
    assert_eq!(
        h.state().reader.as_ref().unwrap().book.pages,
        ["OEBPS/img04.png", "OEBPS/img03.png", "OEBPS/img02.png", "OEBPS/img01.png"]
    );
    assert!(h.query_by_label("Page 1 of 4").is_some());
    assert_eq!(stored(&h, &path).pages, 4);
    act(&mut h, Act::ReaderMove(1));
    assert!(h.query_by_label("Page 2 of 4").is_some());
    act(&mut h, Act::ReaderMove(9));
    assert!(h.query_by_label("Page 4 of 4").is_some());
    act(&mut h, Act::ReaderMove(-2));
    act(&mut h, Act::Back);
    assert_eq!(stored(&h, &path).last_page, 1);
    act(&mut h, Act::OpenReaderFile(path));
    wait(&mut h, |a| a.reader.is_some());
    assert!(h.query_by_label("Page 2 of 4").is_some());
    act(&mut h, Act::Back);
    act(&mut h, Act::Go(Tab::Library));
    assert!(h.query_all_by_label_contains("Saltmarsh vol 3").next().is_some());
}

#[test]
fn modes_work_the_same_on_a_pdf_and_an_epub() {
    use kuro_core::settings::ReadMode;
    let dir = tempfile::tempdir().unwrap();
    for path in [pdf_file(dir.path(), "m", 5), epub_file(dir.path(), "m", 5)] {
        let mut h = harness();
        act(&mut h, Act::OpenReaderFile(path));
        wait(&mut h, |a| a.reader.is_some());
        all_pages_ready(&mut h, 5);
        act(&mut h, Act::ReaderMode(ReadMode::PagedRtl));
        click(&mut h, "Next page");
        assert!(h.query_by_label("Page 2 of 5").is_some());
        act(&mut h, Act::ReaderMode(ReadMode::Continuous));
        act(&mut h, Act::ReaderPage(4));
        assert!(h.query_by_label("Page 5 of 5").is_some());
        assert!(h.state().reader.as_ref().unwrap().slots.len() <= kuro_app::app::CONTINUOUS_MAX);
    }
}

#[test]
fn reaching_the_last_page_of_a_pdf_or_an_epub_asks_to_mark_the_chapter() {
    let dir = tempfile::tempdir().unwrap();
    for (i, path) in [pdf_file(dir.path(), "Ink Chapter 58", 2), epub_file(dir.path(), "Ink Chapter 59", 2)]
        .into_iter()
        .enumerate()
    {
        let mut h = harness();
        act(&mut h, Act::OpenReaderFile(path.clone()));
        wait(&mut h, |a| a.reader.is_some());
        let id = stored(&h, &path).id;
        act(&mut h, Act::LinkChoose(id, manga(20)));
        act(&mut h, Act::ReaderMove(1));
        let chapter = 58 + i as u32;
        assert!(
            h.query_by_label_contains(&format!("Mark chapter {chapter} of Ink & Ember as read?")).is_some(),
            "chapter {chapter}"
        );
        click(&mut h, "Mark as read");
        assert_eq!(manga_progress(&h, 20).0, chapter);
    }
}

#[test]
fn files_that_cannot_be_read_are_reported_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    let mut bad = Vec::new();
    // Empty, fake and truncated files under the new extensions.
    for (name, bytes) in
        [("a.pdf", &b""[..]), ("b.pdf", b"not a pdf"), ("c.epub", b""), ("d.epub", b"not an epub")]
    {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        bad.push(p);
    }
    let good = pdf_file(dir.path(), "good", 2);
    let cut = dir.path().join("cut.pdf");
    std::fs::write(&cut, &std::fs::read(&good).unwrap()[..40]).unwrap();
    bad.push(cut);
    // A text EPUB.
    let text = dir.path().join("novel.epub");
    {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&text).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("META-INF/container.xml", options).unwrap();
        zip.write_all(br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf"/></rootfiles></container>"#).unwrap();
        zip.start_file("c.opf", options).unwrap();
        zip.write_all(br#"<package xmlns="http://www.idpf.org/2007/opf"><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#).unwrap();
        zip.start_file("a.xhtml", options).unwrap();
        zip.write_all(b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>Words.</p></body></html>")
            .unwrap();
        zip.finish().unwrap();
    }
    bad.push(text);
    for path in bad {
        let mut h = harness();
        act(&mut h, Act::OpenReaderFile(path.clone()));
        wait(&mut h, |a| a.toast.as_ref().is_some_and(|t| t.error));
        assert!(h.state().reader.is_none(), "{path:?}");
        assert!(h.state().routes.is_empty(), "{path:?}");
        assert!(h.state().bg.store().book_by_path(&path).unwrap().is_none(), "{path:?}");
    }
}

#[test]
fn the_reader_errors_for_the_new_formats_are_worded() {
    use kuro_app::app::reader_error;
    use kuro_app::cbz::Error;
    assert_eq!(reader_error(&Error::Encrypted), "This file is protected and cannot be opened.");
    assert!(reader_error(&Error::TextOnly).contains("text"));
}
