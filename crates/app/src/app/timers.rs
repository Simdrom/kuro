//! Work done on a timer: notifications, reminders, backups and refreshes.

use super::*;

impl App {
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(std::time::Duration::from_secs(20));
        if self.time < self.next_tick {
            return;
        }
        self.next_tick = self.time + 20.0;
        self.send_notifications();
        self.send_reminders();
        let passed = self.lib[0].iter().any(|e| {
            e.status == ListStatus::Current && e.media.next_airing.is_some_and(|a| a.at + 120 < now())
        });
        let age = now() - self.airing_at;
        if age > 6 * 3600 || (passed && age > 600) {
            self.refresh_airing();
        }
        self.auto_backup();
        self.check_updates();
        self.kioku_check();
        self.scan_downloads();
        self.write_calendar();
        self.sync_google();
        if self.refreshing == 0
            && self.bg.online()
            && self.bg.api.is_signed_in(self.s.primary)
            && self.s.refresh_due(self.library_at, now())
        {
            // Not again for a while, even if this one fails.
            self.library_at = now();
            self.refresh();
        }
        if self.unsynced > 0 && self.sync_error.as_ref().is_none_or(|(_, e)| e.is_transient()) {
            self.bg.sync();
        }
    }

    /// Asks whether a newer Kuro is out at start and every few hours.
    fn check_updates(&mut self) {
        if !self.s.check_updates || !self.bg.online() || self.time < self.update_at {
            return;
        }
        self.update_at = self.time + 6.0 * 3600.0;
        self.bg.latest_release();
    }

    /// Forgets the newest release known and asks for it again now.
    pub(crate) fn clear_app_cache(&mut self) {
        self.update = None;
        self.update_at = 0.0;
        self.next_tick = 0.0;
    }

    /// Keeps a newer release unless it was skipped, and says so once per version.
    pub(super) fn found_release(&mut self, r: kuro_api::updates::Release) {
        let current = env!("CARGO_PKG_VERSION");
        if !kuro_api::updates::is_newer(&r.version, current) || r.version == self.s.skipped_version {
            self.update = None;
            return;
        }
        let key = format!("update:{}", r.version);
        let store = self.bg.store();
        let told = store.was_notified(&key).unwrap_or(true);
        if !told {
            let _ = store.mark_notified(&key, now());
        }
        drop(store);
        if !told {
            let mut n = Notice::new("Kuro", tf("Kuro {} is available", &[&r.version]));
            let install = self.installable && r.installable();
            let detail =
                if install { t("Install it now?") } else { t("Settings › About has the download.") };
            n.detail = Some(detail.into());
            n.install = install;
            n.link = Some("kuro://tab/settings".into());
            self.sys.notify(n);
        }
        self.update = Some(r);
    }

    /// Looks at the backup folder about once an hour.
    fn auto_backup(&mut self) {
        let b = &self.s.backup;
        if b.every == Every::Off || b.folder.is_empty() || self.time < self.backup_at {
            return;
        }
        self.backup_at = self.time + 3600.0;
        self.bg.auto_backup(self.s.primary, b.folder.clone().into(), b.every, b.keep, today());
    }

    fn send_notifications(&mut self) {
        let all: Vec<ListEntry> = self.lib[0].iter().map(|e| (**e).clone()).collect();
        let plan = notify::plan(&all, &self.s.notifications, &crate::format::zone());
        let store = self.bg.store();
        let due = notify::due(plan, now(), |k| store.was_notified(k).unwrap_or(true));
        for d in &due {
            let _ = store.mark_notified(&d.key, now());
        }
        drop(store);
        for d in due {
            let notice = self.notice(&d);
            self.sys.notify(notice);
        }
    }

    /// Titles left behind, and the summary of the week.
    fn send_reminders(&mut self) {
        use kuro_core::reminders;
        let n = &self.s.notifications;
        if !n.enabled {
            return;
        }
        let (days, weekly, hour) = (n.stale_days, n.weekly, n.date_hour);
        let all: Vec<ListEntry> = self.lib.iter().flatten().map(|e| (**e).clone()).collect();
        let store = self.bg.store();
        let due: Vec<&ListEntry> = reminders::stale(&all, now(), days, &n.muted)
            .into_iter()
            .filter(|e| !store.was_notified(&reminders::stale_key(e)).unwrap_or(true))
            .collect();
        for e in &due {
            let _ = store.mark_notified(&reminders::stale_key(e), now());
        }
        let week = weekly
            .then(|| reminders::week_key(now(), hour, &crate::format::zone()))
            .flatten()
            .filter(|k| !store.was_notified(k).unwrap_or(true));
        if let Some(k) = &week {
            let _ = store.mark_notified(k, now());
        }
        drop(store);
        let lang = self.s.title_language;
        match due.as_slice() {
            [] => {}
            [e] => {
                let m = &e.media;
                let mut notice = Notice::new(m.display_title(lang), tf("No progress for {} days", &[&days]));
                notice.detail = Some(format!("{} · {}", format::status(e.status, m.kind), e.progress));
                notice.image = m.cover.as_deref().and_then(|u| self.bg.images.cached(u));
                notice.link = Some(links::to_link(m.media_ref()));
                notice.mark = reminders::next_unit(e)
                    .filter(|_| m.kind == MediaKind::Anime)
                    .map(|ep| (m.media_ref(), ep));
                self.sys.notify(notice);
            }
            many => {
                let names: Vec<&str> = many.iter().take(3).map(|e| e.media.display_title(lang)).collect();
                let title = tf("{} titles with no progress for {} days", &[&many.len(), &days]);
                self.sys.notify(Notice::new(title, names.join(" · ")));
            }
        }
        if week.is_some() {
            let w = reminders::week(&self.lib[0].iter().map(|e| (**e).clone()).collect::<Vec<_>>(), now());
            if w.airing > 0 || w.behind > 0 {
                let body = tf("{} titles air this week · {} episodes to catch up", &[&w.airing, &w.behind]);
                let mut notice = Notice::new(t("Your week"), body);
                notice.link = Some("kuro://tab/anime".into());
                self.sys.notify(notice);
            }
        }
    }

    /// What a notification about a new episode says and offers.
    pub fn notice(&self, d: &notify::Due) -> Notice {
        let (e, m) = (&d.entry, &d.entry.media);
        let (body, episode) = match d.event {
            notify::Event::Episode(n) => (tf("Episode {} is out", &[&n]), Some(n)),
            notify::Event::Premiere => (t("The first episode is out").to_owned(), Some(1)),
            notify::Event::PremiereSoon(_) => {
                let text = format::premiere_in(m, now()).unwrap_or_else(|| t("Premieres today").to_owned());
                (text, None)
            }
            notify::Event::Finished => (t("The last episode is out").to_owned(), m.total()),
        };
        let total = m.total().map_or_else(|| "?".to_owned(), |n| n.to_string());
        let mut n = Notice::new(m.display_title(self.s.title_language), body);
        n.detail = Some(format!("{} · {}/{total}", format::status(e.status, m.kind), e.progress));
        n.image = m.cover.as_deref().and_then(|u| self.bg.images.cached(u));
        n.link = Some(links::to_link(m.media_ref()));
        // Only an episode still ahead of the list can be marked.
        n.mark = episode.filter(|ep| *ep > e.progress).map(|ep| (m.media_ref(), ep));
        n
    }
}
