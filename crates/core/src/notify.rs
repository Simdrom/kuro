//! Decides which notifications are due.

use jiff::tz::TimeZone;

use crate::model::{FuzzyDate, ListEntry, ListStatus, Media, MediaKind, ReleaseStatus};
use crate::settings::NotificationSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    Episode(u32),
    Premiere,
    /// The premiere is this many days away.
    PremiereSoon(u32),
    Finished,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    /// Stable id, so each notification fires once.
    pub key: String,
    pub at: i64,
    pub event: Event,
    pub entry: ListEntry,
}

/// Alerts older than this are dropped rather than shown late.
const MAX_AGE: i64 = 12 * 3600;

fn local_at(d: FuzzyDate, hour: i8, tz: &TimeZone) -> Option<i64> {
    let at = tz.to_timestamp(d.exact()?.at(hour, 0, 0, 0)).ok()?;
    Some(at.as_second())
}

/// When a series not yet out premieres; `None` if the date is only a year or month.
fn premiere_at(m: &Media, hour: i8, tz: &TimeZone) -> Option<i64> {
    match m.next_airing {
        Some(n) if n.episode == 1 => Some(n.at),
        Some(_) => None,
        None if m.release == ReleaseStatus::NotYetReleased => m.start.and_then(|d| local_at(d, hour, tz)),
        None => None,
    }
}

/// Whole calendar days from today until the premiere, if it is still ahead.
pub fn days_until_premiere(m: &Media, now: i64, tz: &TimeZone) -> Option<u32> {
    let at = premiere_at(m, 0, tz)?;
    let day = |t: i64| Some(jiff::Timestamp::from_second(t).ok()?.to_zoned_datetime(tz.clone()).date());
    let days = (day(at)? - day(now)?).get_days();
    u32::try_from(days).ok()
}

/// Every notification for `entries`, past or future, that settings allow.
pub fn plan(entries: &[ListEntry], s: &NotificationSettings, tz: &TimeZone) -> Vec<Due> {
    let mut out = Vec::new();
    if !s.enabled {
        return out;
    }
    let hour = s.date_hour.min(23) as i8;
    for e in entries.iter().filter(|e| e.media.kind == MediaKind::Anime) {
        let m = &e.media;
        let wanted = match e.status {
            ListStatus::Current => true,
            ListStatus::Planning => s.include_planning,
            _ => false,
        };
        // A series about to premiere is usually in Planning, whatever `include_planning` says.
        let soon = s.premieres
            && s.premiere_days > 0
            && matches!(e.status, ListStatus::Current | ListStatus::Planning)
            && premiere_at(m, hour, tz).is_some();
        if !(wanted || soon) || s.muted.contains(&m.media_ref()) {
            continue;
        }
        let mut push = |suffix: String, at, event| {
            let key = format!("{}:{}:{suffix}", m.service.key(), m.id);
            out.push(Due { key, at, event, entry: e.clone() });
        };
        if soon && let Some(at) = premiere_at(m, hour, tz) {
            let ahead = i64::from(s.premiere_days) * 86_400;
            push(
                format!("premiere-soon:{}", s.premiere_days),
                at - ahead,
                Event::PremiereSoon(s.premiere_days),
            );
        }
        if !wanted {
            continue;
        }
        if let Some(n) = m.next_airing {
            let at = n.at + i64::from(s.delay_minutes) * 60;
            if n.episode == 1 && s.premieres {
                push("premiere".into(), at, Event::Premiere);
            } else if s.episodes && e.status == ListStatus::Current {
                push(format!("ep{}", n.episode), at, Event::Episode(n.episode));
            }
            if s.finished && m.episodes == Some(n.episode) && n.episode > 1 {
                push("finished".into(), at, Event::Finished);
            }
        } else {
            if s.premieres
                && m.release == ReleaseStatus::NotYetReleased
                && let Some(at) = m.start.and_then(|d| local_at(d, hour, tz))
            {
                push("premiere".into(), at, Event::Premiere);
            }
            if s.finished
                && m.release == ReleaseStatus::Releasing
                && let Some(at) = m.end.and_then(|d| local_at(d, hour, tz))
            {
                push("finished".into(), at, Event::Finished);
            }
        }
    }
    out.sort_by_key(|d| d.at);
    out
}

/// Planned notifications that should fire right now.
pub fn due(plan: Vec<Due>, now: i64, already: impl Fn(&str) -> bool) -> Vec<Due> {
    plan.into_iter().filter(|d| d.at <= now && now - d.at <= MAX_AGE && !already(&d.key)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Airing, Media};

    fn airing(id: u64, ep: u32, at: i64, total: Option<u32>) -> ListEntry {
        ListEntry {
            status: ListStatus::Current,
            ..ListEntry::new(Media {
                id,
                episodes: total,
                next_airing: Some(Airing { episode: ep, at }),
                ..Media::default()
            })
        }
    }
    fn on() -> NotificationSettings {
        NotificationSettings { enabled: true, ..NotificationSettings::default() }
    }

    #[test]
    fn fires_once_inside_the_window() {
        let p = plan(&[airing(1, 5, 1000, Some(12))], &on(), &TimeZone::UTC);
        assert_eq!(p[0].event, Event::Episode(5));
        assert!(due(p.clone(), 999, |_| false).is_empty());
        assert_eq!(due(p.clone(), 1000, |_| false).len(), 1);
        assert!(due(p.clone(), 1000, |k| k == "anilist:1:ep5").is_empty());
        assert!(due(p, 1000 + MAX_AGE + 1, |_| false).is_empty());
    }

    #[test]
    fn long_running_without_total_still_alerts() {
        assert_eq!(plan(&[airing(1, 1150, 10, None)], &on(), &TimeZone::UTC)[0].event, Event::Episode(1150));
    }

    #[test]
    fn premiere_and_finale() {
        let s = NotificationSettings { premiere_days: 0, ..on() };
        assert_eq!(plan(&[airing(1, 1, 10, Some(12))], &s, &TimeZone::UTC)[0].event, Event::Premiere);
        let p = plan(&[airing(1, 12, 10, Some(12))], &s, &TimeZone::UTC);
        assert!(p.iter().any(|d| d.event == Event::Finished));
    }

    #[test]
    fn muted_disabled_and_dropped_are_silent() {
        let e = airing(1, 2, 10, None);
        let mut s = on();
        s.muted.push(e.media.media_ref());
        assert!(plan(std::slice::from_ref(&e), &s, &TimeZone::UTC).is_empty());
        let off = NotificationSettings { enabled: false, ..on() };
        assert!(plan(std::slice::from_ref(&e), &off, &TimeZone::UTC).is_empty());
        let dropped = ListEntry { status: ListStatus::Dropped, ..e };
        assert!(plan(&[dropped], &on(), &TimeZone::UTC).is_empty());
    }

    #[test]
    fn date_only_premiere_uses_preferred_hour() {
        let e = ListEntry {
            status: ListStatus::Current,
            ..ListEntry::new(Media {
                release: ReleaseStatus::NotYetReleased,
                start: FuzzyDate::parse("2027-01-02"),
                ..Media::default()
            })
        };
        let s = NotificationSettings { date_hour: 9, premiere_days: 0, ..on() };
        let at = "2027-01-02T09:00:00Z".parse::<jiff::Timestamp>().unwrap().as_second();
        assert_eq!(plan(&[e], &s, &TimeZone::UTC)[0].at, at);
    }

    fn unreleased(status: ListStatus, start: &str) -> ListEntry {
        ListEntry {
            status,
            ..ListEntry::new(Media {
                id: 7,
                release: ReleaseStatus::NotYetReleased,
                start: FuzzyDate::parse(start),
                ..Media::default()
            })
        }
    }
    fn ts(s: &str) -> i64 {
        s.parse::<jiff::Timestamp>().unwrap().as_second()
    }
    fn soon(p: &[Due]) -> Vec<&Due> {
        p.iter().filter(|d| matches!(d.event, Event::PremiereSoon(_))).collect()
    }

    #[test]
    fn premiere_soon_fires_once_inside_its_window() {
        let e = unreleased(ListStatus::Current, "2027-01-10");
        let p = plan(&[e], &on(), &TimeZone::UTC);
        let d = soon(&p)[0].clone();
        assert_eq!(d.event, Event::PremiereSoon(3));
        assert_eq!(d.key, "anilist:7:premiere-soon:3");
        let at = ts("2027-01-07T10:00:00Z");
        assert_eq!(d.at, at);
        assert!(due(p.clone(), at - 1, |_| false).iter().all(|x| x.event != Event::PremiereSoon(3)));
        assert!(due(p.clone(), at + 60, |_| false).iter().any(|x| x.event == Event::PremiereSoon(3)));
        assert!(due(p.clone(), at + 60, |k| k == d.key).is_empty());
        assert!(due(p, at + MAX_AGE + 1, |_| false).is_empty());
    }

    #[test]
    fn premiere_soon_ignores_include_planning_but_not_other_events() {
        let s = NotificationSettings { include_planning: false, ..on() };
        let p = plan(&[unreleased(ListStatus::Planning, "2027-01-10")], &s, &TimeZone::UTC);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].event, Event::PremiereSoon(3));
        assert!(plan(&[unreleased(ListStatus::Dropped, "2027-01-10")], &s, &TimeZone::UTC).is_empty());
    }

    #[test]
    fn premiere_soon_needs_an_exact_date_and_a_setting() {
        let vague = unreleased(ListStatus::Planning, "2027-01");
        assert!(plan(&[vague], &on(), &TimeZone::UTC).is_empty());
        let e = unreleased(ListStatus::Planning, "2027-01-10");
        let off = NotificationSettings { premiere_days: 0, ..on() };
        assert!(soon(&plan(std::slice::from_ref(&e), &off, &TimeZone::UTC)).is_empty());
        let mut muted = on();
        muted.muted.push(e.media.media_ref());
        assert!(plan(&[e], &muted, &TimeZone::UTC).is_empty());
    }

    #[test]
    fn countdown_counts_calendar_days() {
        let e = unreleased(ListStatus::Planning, "2027-01-10");
        let now = ts("2027-01-05T23:00:00Z");
        assert_eq!(days_until_premiere(&e.media, now, &TimeZone::UTC), Some(5));
        assert_eq!(days_until_premiere(&e.media, ts("2027-01-10T08:00:00Z"), &TimeZone::UTC), Some(0));
        assert_eq!(days_until_premiere(&e.media, ts("2027-01-11T08:00:00Z"), &TimeZone::UTC), None);
        let vague = unreleased(ListStatus::Planning, "2027-01");
        assert_eq!(days_until_premiere(&vague.media, now, &TimeZone::UTC), None);
    }
}
