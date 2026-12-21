# Kuro 黒

[![CI](https://github.com/Simdrom/kuro/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/Simdrom/kuro/actions/workflows/ci.yml?query=branch%3Adevelop)
[![Release](https://github.com/Simdrom/kuro/actions/workflows/release.yml/badge.svg)](https://github.com/Simdrom/kuro/releases/latest)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](Cargo.toml)
![Windows](https://img.shields.io/badge/platform-Windows-0078D4)

*Kuro* is Japanese for black, like the ink of manga.

Unofficial anime and manga tracker for Windows, written in Rust. It works with
AniList and MyAnimeList, or with a list that stays on your computer.

**[Website](https://simdrom.github.io/kuro/)** ·
**[Download](https://github.com/Simdrom/kuro/releases/latest)** ·
[Privacy policy](https://simdrom.github.io/kuro/privacy.html)

Inspired by **ManGo**, the anime and manga tracker for iOS made by
RocketScience IT: its design was the starting point for this app.

Independent project. Not affiliated with RocketScience IT, AniList or
MyAnimeList, and built without any of their code or artwork.

![Kuro: your anime list with a title open beside it](docs/screenshots/list-and-detail.png)

<sub>Every screenshot in this README is rendered by the test suite
(`cargo test -p kuro-anime --test shots -- --ignored --test-threads=1`) from
invented titles, so no cover art appears.</sub>

## Contents

- [Highlights](#highlights)
- [New since 0.6](#new-since-06)
- [A tour of Kuro](#a-tour-of-kuro)
- [Install](#install)
- [Run from source](#run-from-source)
- [Kioku](#kioku)
- [Automation](#automation)
- [Project structure](#project-structure) · [Security](#security) · [Tests](#tests) ·
  [Branches and releases](#branches-and-releases)

## Highlights

- **Your list, where you want it.** Sign in to AniList or MyAnimeList and
  every change is sent at once (and retried while offline), or keep a list
  that never leaves this computer.
- **Anime, manga and local reading.** Episodes, or volumes and chapters, with
  status, score, dates, rewatches, notes and your own custom lists or tags.
  Every change made in the window can be undone from the message it shows. Open
  local `.cbz`, `.cbr`, `.pdf` or `.epub` files, or folders of images, in the
  built-in reader and track them in **My Reading**.
- **Made for the desktop.** A sidebar or tab bar, a detail panel beside the
  list, three layouts, a Ctrl+K palette, and a menu on every title that also
  opens from the keyboard.
- **Know what airs next.** The next episode and how far behind you are, a
  **Not yet released** tab, early premiere warnings with a countdown, a
  calendar tab that points out delays and breaks, an `.ics` file or a Google
  Calendar of its own, and Windows notifications with the cover and a button
  to mark the episode.
- **Discover.** Seasonal charts (filterable by your list), rankings and search
  across the whole catalogue, with the platforms where each title streams and
  its openings and endings.
- **Friends.** Add people by their AniList or MyAnimeList name to see what
  they are watching, their statistics, the titles you share, how alike your
  tastes are, and what they loved that is not in your list yet.
- **Statistics.** Days watched by status, and a closer look: how your scores
  spread, your median, your genres and studios and how you score them, formats
  and the titles you completed each year.
- **Kioku.** Marks as watched what you watched on Crunchyroll, Netflix or
  Prime Video, after you review every change.
- **Works on its own.** Desktop widget, binge sessions, daily or weekly
  backups, background sync, reminders, and `kuro://` links for a Stream Deck
  or a hotkey tool.
- **Your way.** System, light, dark and pure black themes, your Windows accent
  color, cover-colored title pages, density, corner style and high contrast,
  24- or 12-hour time, and the interface in English, Spanish, French, German,
  Italian, Norwegian and Korean.
- **Small and private.** One native Rust program, no analytics and no ads,
  sign-in tokens in the Windows Credential Manager. It tells you when a newer
  version is out, and lets you check for updates and install them right from
  **Settings › About**.

## New since 0.6

`develop` is currently on **0.14.0**; the highlights added from **0.7.0**
through **0.13.0** are:

| Version | Feature | What it does |
| --- | --- | --- |
| 0.13.0 | Update check & progress | Manual **Check for updates** button in **Settings › About**, plus download and install progress while updating |
| 0.12.0 | Local comic/manga reader | Open `.cbz`, `.cbr`, `.pdf`, `.epub` files or image folders from **My Manga** or the command palette |
| 0.12.0 | My Reading & progress | New **My Reading** tab that remembers each book's page and view, detects moved/missing files, and links books to **My Manga** to prompt or auto-mark chapters read |
| 0.12.0 | Reader modes & settings | Left-to-right, right-to-left and continuous scroll reading, fit and zoom options, with defaults in **Settings › Reader** |
| 0.12.0 | Premiere countdown | Early warning and countdown for series about to premiere |
| 0.11.0 | Not yet released | Titles not out yet are grouped below a divider in your lists and gathered in a **Not yet released** tab |
| 0.10.0 | In-app updates | Install a newer version right from **Settings › About** and reopen automatically, without downloading manually |
| 0.9.0 | Google Calendar reuse | Reuses your existing Kuro calendar instead of creating duplicates, and offers to clean up old ones |
| 0.8.0 | Faster update checks & cache | Immediate notifications when a new version is out, plus an **App data** option in **Settings › Sync & backup › Caches** |
| 0.7.0 | Appearance & Settings | Windows accent color, cover-colored title pages, compact/normal/spacious density, rounded/square corners, higher contrast, 24/12h clock, reorganized Settings pages, seasonal list filter, and faster/smaller cover caching |

Earlier in **0.6.0**:

| Feature | What it does | More |
| --- | --- | --- |
| Undo | Every change made in the window (an episode, a status, the editor, a removal) shows a message with **Undo**, which puts the title back as it was | [Your lists](#your-lists) |
| Custom lists and tags | AniList custom lists or MyAnimeList tags: ticked or named in the editor, shown on the title, and a filter of the list | [Your lists](#your-lists) |
| More statistics | Score spread, median, genres, studios, formats, finished rather than dropped, completed by year | [Statistics](#statistics) |
| Friends compared | Taste match with each friend, and **Your friends recommend**: what they scored 8 or more and you do not have | [Friends](#friends) |
| Delays and breaks | **Schedule changes** in My Calendar, and one notification for a title you watch | [My Calendar](#my-calendar) |
| New versions | Said once with a notification, then in the sidebar and in **Settings › About** with **Download** and **Skip this version** | [New versions](#new-versions) |

## A tour of Kuro

### Your lists

**My Anime** and **My Manga** group your titles by status (watching,
completed, on hold, dropped, planned) with a count on each chip. Every title
shows your progress, the average score and yours, and, while it airs, the
next episode and how many you are behind. **+ Ep** marks the next one; the
pencil opens the editor.

Every change you make here, from **+ Ep** to a removal, shows a message at
the bottom with **Undo**: it puts the title back as it was, or takes it out
again when the change added it, and sends that to your account like any edit.
The message stays while the pointer is on it. Changes Kuro makes on its own
(links, notifications, Kioku) do not offer it.

Put titles in your own lists, such as *To rewatch* or *Cozy*: custom lists
on AniList (made on its website, ticked in Kuro) or tags on MyAnimeList and on
a list kept on this computer (named right in the editor). The filter shows one
of them at a time, and the title names them.

| Undo | Custom lists in the editor |
| --- | --- |
| ![A message after adding an episode, with Undo](docs/screenshots/undo.png) | ![The editor with the custom lists Cozy and To rewatch ticked](docs/screenshots/editor-lists.png) |

Search in your list, filter, sort, see what you changed recently, and pick
the layout that suits the moment:

| Cards | Table |
| --- | --- |
| ![Cards layout, filtered to the titles being watched](docs/screenshots/list-cards.png) | ![Table layout with progress, scores and next episode](docs/screenshots/list-table.png) |

| Posters, light theme | Manga, light theme |
| --- | --- |
| ![Posters layout in the light theme, with the tab bar on top](docs/screenshots/list-posters-light.png) | ![My Manga, with volumes and chapters](docs/screenshots/manga-light.png) |

The sidebar can fold into a tab bar on top, and a narrow window switches to
one column with a bottom bar, so Kuro still works snapped to a quarter of the
screen. Titles that are not out yet are set apart below a divider in your
lists, and a **Not yet released** tab gathers all of them.

### Local reader & My Reading

Open local `.cbz`, `.cbr`, `.pdf` or `.epub` files, or a folder of images,
from **My Manga** or the command palette. The **My Reading** tab keeps your
local books, remembers the page and view of each one so you can continue where
you left off, and notices moved or missing files.

Read left to right, right to left or in one continuous scroll, with fit and
zoom options (defaults live in **Settings › Reader**). Link a book to a title
in **My Manga** and Kuro offers to mark the chapter read when you reach the
last page — or marks it automatically if enabled in **Settings › Reader**.

### A title, up close

A title opens beside the list, or full width with the expand button: score,
rank and popularity, your progress with **−** and **+**, the synopsis and
information, the streaming platforms with their logos, related titles,
characters and voice actors, staff, reviews, recommendations, and openings
and endings with a link to listen to them. **Complete series overview** puts
every season, film and special of a franchise in order, with your status on
each.

**Start binge session** opens a small always-on-top window to mark episodes
one after another while you watch.

<table>
  <tr>
    <td width="68%"><img src="docs/screenshots/editor.png" alt="The editor: status, episodes, score, dates, rewatching and notes"></td>
    <td width="32%"><img src="docs/screenshots/narrow.png" alt="A title in a narrow window, with the bottom bar"></td>
  </tr>
  <tr>
    <td>The editor: status, progress, score (rounded the way your service
    keeps it), start and finish dates, rewatches and notes.</td>
    <td>The same title in a narrow window.</td>
  </tr>
</table>

### Seasonal, Ranking and Search

**Seasonal** walks through the anime of each season, new or continuing, with
arrows to move between seasons and filters by your list (like **Ranking**).
**Ranking** lists the top titles overall, airing, upcoming, most popular, most
favourited, trending or by format. **Search** covers the whole catalogue of
your service. Every card adds its title to your list with one click.

![Seasonal chart in a wide window](docs/screenshots/seasonal.png)

### My Calendar

The coming episodes of everything you watch or plan to watch, day by day, in
your own time. Series about to premiere show an early warning and a countdown.
Click an episode to open its title. The same schedule can go to an `.ics` file
or to a Google Calendar of its own (reusing your existing Kuro calendar instead
of creating duplicates; see [Automation](#automation)).

**Schedule changes**, at the top, names an episode that moved later (from
when to when), a title on a break and a week without an episode coming up, and
a title you are watching says so once with a notification. Delays are seen
when the time of the same episode moves; breaks, when more than ten days
separate two episodes.

| The week | Schedule changes |
| --- | --- |
| ![My Calendar, with the next episode on Sunday](docs/screenshots/calendar.png) | ![A delayed episode and a week without one, above the days](docs/screenshots/calendar-changes.png) |

### Streaming history (Kioku)

Kioku reads your history on streaming platforms and proposes the episodes to
mark, with the source and how sure each match is. Nothing is written until
you confirm. [How it works](#kioku).

![Kioku with Crunchyroll, Netflix and Prime Video, and a change to review](docs/screenshots/kioku.png)

### Friends

The **Friends** tab shows what each friend is watching or reading, with how
alike your tastes are once you both scored a few of the same titles, and
**Your friends recommend**: the titles they scored 8 or more and you do not
have, those more friends loved first. A friend's profile compares you in
detail (taste match, titles in common, whether they score higher or lower)
and lists what they loved that is not in your list.

![The Friends tab with recommendations, and a friend's profile compared with you](docs/screenshots/friend-profile.png)

### Command palette

**Ctrl+K** jumps to any title in your lists, a tab or a setting, and runs
actions such as refresh, a random title or Kioku, without touching the mouse.

![The Ctrl+K palette over the posters layout](docs/screenshots/palette.png)

### Statistics

Settings opens with your statistics: titles and days in each status, and your
average score. **More statistics**, under each list (or **Anime statistics**
in the Ctrl+K palette), goes further: titles, episodes or chapters and time,
the median score beside the average, how your scores spread from 1 to 10, the
genres and studios you watch most with how you score them, formats, how many
titles you finished rather than dropped, and the titles you completed each
year. Plans are left out.

![More statistics: an overview, the spread of scores and the top genres](docs/screenshots/stats.png)

### New versions

Kuro asks GitHub whether a newer version is out (and you can check manually
at any time with the button in **Settings › About**). A new version is
announced once with a notification and waits in the sidebar (**New version**)
and in **Settings › About**, where you can install it in place (with download
and install progress, reopening automatically), open the release page, or
**Skip this version**. Nothing is installed without your action, nothing about
you or your list is sent, and **Check for new versions** turns automatic checks
off.

![Settings › About with Kuro 0.7.0 available, and New version in the sidebar](docs/screenshots/update.png)

### Settings and automation

The pages of Settings cover **General** (including 24- or 12-hour time),
**Accounts**, **Appearance** (Windows accent color, cover-colored title pages,
density, corner style and higher contrast), **Lists & titles**, **Reader**,
**Notifications**, **Sync & backup** (including **App data** cache clearing),
**Integrations** (widget, automation, calendars and links), **Mouse & keyboard**
(what double-click, middle-click and drag do), and **About**.

![Widget & automation settings beside the statistics](docs/screenshots/automation.png)

### Your first minute

Without an account, Kuro starts with an empty list on this computer and
offers to sign in or to find something to add.

![The welcome screen](docs/screenshots/welcome.png)

## Install

Download `kuro-<version>-windows-x64-setup.exe` from
[Releases](https://github.com/Simdrom/kuro/releases/latest). It installs for
your user only, without administrator rights. The `.zip` holds the same
program without an installer.

The setup looks at what is on this computer and offers the one action that
fits:

| Installed | Button | What it does |
| --- | --- | --- |
| None | **Install** | Installs, with a Start menu shortcut and, if you want, a desktop one |
| Older | **Update to X** | Lists what is new since the installed version, then closes Kuro and replaces it |
| The same | **Reinstall** | Writes the program again, which repairs it |
| Newer | **Go back to X** | Installs this older version, if it can still read your lists; if a newer Kuro changed them, it says so and changes nothing |

Your lists, settings and sessions are kept in every case. The new program is
written next to the old one and checked before it replaces it.

**Uninstall…**, in the setup or in Settings → Apps, closes Kuro and removes the
program, its shortcuts and its entries. Your lists and settings, in
`%LOCALAPPDATA%\Kuro`, and your sessions, in the Windows Credential Manager, stay
unless you tick *Also delete my lists, settings and sessions*.

The files are not signed, so Windows may warn that the publisher is unknown.
`SHA256SUMS` has their checksums. The setup writes what it did to
`%TEMP%\Kuro-Setup.log`.

For scripts: `/S` (silent), `/uninstall`, `/purge` (with `/uninstall`),
`/desktop=yes|no` and `/downgrade` (silent only goes back when asked). Silent
mode ends with exit code 1 when it refused or failed.

## Run from source

    cargo run --release -p kuro-anime

Needs stable Rust with the MSVC toolchain. Nothing else is required to browse
and keep a local list.

### Signing in

Released builds of Kuro come with AniList and MyAnimeList client IDs built in:
press **Sign in** in **Settings › Accounts** and approve Kuro in your browser.
You never type your password into Kuro, and you can revoke its access from the
service's website.

If you build Kuro yourself, each service needs a client ID for your build.
Create one (free) with the redirect URL shown and paste it in
**Settings › Accounts**:

| Service | Page | Redirect URL |
| --- | --- | --- |
| AniList | https://anilist.co/settings/developer | `http://127.0.0.1:42813/anilist` |
| MyAnimeList (app type "other") | https://myanimelist.net/apiconfig | `http://127.0.0.1:42813/mal` |

To build them in, set `KURO_ANILIST_CLIENT_ID` and `KURO_MAL_CLIENT_ID` when
compiling; Settings then hides the client ID fields. No client secret is
used, so a built-in ID is safe to ship.

Google Calendar works only when it is built in: create an OAuth client of type
"Desktop app" in the Google Cloud console and set `KURO_GOOGLE_CLIENT_ID` and
`KURO_GOOGLE_CLIENT_SECRET` when compiling. Google treats that secret as
public for desktop apps; sign-in uses a loopback address on a free port, and
Kuro asks only for the calendars it creates.

## Kioku

*Kioku* (記憶) is Japanese for memory. It marks as watched the episodes you
watched on streaming platforms, after you review every change. Open it from
**Settings › Accounts** or the Ctrl+K palette.

> **Unofficial integration.** Crunchyroll has no public API. Kioku uses the
> API of Crunchyroll's own website, which can change or stop working at any
> time, and using it this way may go against Crunchyroll's terms of use. Use
> it at your own risk. Kioku is not affiliated with or endorsed by Crunchyroll.

How it works with Crunchyroll:

1. **Connect** opens Crunchyroll's own sign-in page in a private window of
   Kuro (WebView2). Your password is typed into Crunchyroll and never reaches
   Kuro. The session cookie is exchanged once for a refresh token, the only
   thing kept, in the Windows Credential Manager.
2. **Sync history** reads the history (anime episodes and films only) and
   looks up each series on your primary service. Nothing is written yet.
3. The review lists each title with its change, its source and how sure the
   match is. Unsure matches, gaps in the history and paused or dropped titles
   are not ticked; series that were not found can be ignored.
4. Changes are written only after you confirm. Progress never moves back,
   completed titles and rewatches are left alone, and imported items are
   remembered, so syncing the same history again changes nothing.

A sync shows how far it has got: the pages of history read, then the titles
looked up (about two seconds each on AniList, to respect its limits). To
follow it in a terminal too, with counts but never titles or ids, use a debug
build: release builds are windowed and have no console.

    $env:RUST_LOG = "kuro_app=info,kuro_api=info"; cargo run -p kuro-anime

Kioku appears as a device called "Kuro" in your Crunchyroll account.
**Disconnect** forgets the session in Kuro; to end it on Crunchyroll as well,
remove that device in your account settings.

**Netflix** is an import, with nothing unofficial about it: on netflix.com,
open Account › Profiles › your profile › Viewing activity, choose **Download
all** and import that file in Kioku. Nothing is sent to Netflix. The file
gives episode titles but almost never their numbers, so episodes are counted
in the order they were watched and the review says so.

Series that are not found (most of a Netflix history is not anime) are folded
into one line. Any of them, or any title matched wrongly, can be set with
**Choose title**; Kioku remembers the choice for later imports. Title lookups
are kept for 30 days, so importing again is quick.

**Prime Video** offers no download of the history. Kioku imports the file
saved by [Watch History Exporter for Amazon Prime Video](https://github.com/twocaretcat/watch-history-exporter-for-amazon-prime-video),
a community script, not from Amazon, that you run in the browser console on
primevideo.com/settings/watch-history. It reads the page and makes no
requests of its own (checked in November 2026), but read it before running
it, and expect it to break if Amazon changes that page. Its file gives
episode numbers and ids, so nothing has to be counted. Some series appear
only as "Season 1"; the review shows one of their episodes so you can
choose the right title.

Disney+ is planned as an import of the file Disney hands out, and is not
available yet.

## Automation

**Settings › Widget & automation** gathers what Kuro does on its own.

- The **desktop widget** shows the next episodes to air with a countdown,
  what you are watching and reading with a +1 button, and your statistics;
  each can be turned off. Left open, it opens again with Kuro.
- **Automatic backup** saves a copy of your list every day or week in a
  folder you choose, as `kuro-backup-<date>.json`, and deletes the oldest
  copies beyond the number you keep. Other files in the folder are never
  touched. A copy restores with **Settings › Data › Import…**.
- **Sync** can read your list from your account again every few hours, so
  changes made on the website or another device show up on their own. Your
  own changes are always sent at once, and retried while offline.
- **Calendar** writes the next episode of everything you watch or plan to
  watch to an `.ics` file you choose, and rewrites it when the list or the
  schedule changes. Import it into a calendar, or subscribe to it where the
  calendar app allows a file. Or sign in to Google and Kuro keeps the same
  episodes in a Google Calendar of its own, which you can choose or name.
- **Reminders** mention a title you are watching or reading that has not
  moved for one, two or four weeks (not one that is only waiting for its
  next episode), with a button to mark the next episode. Several at once
  come as one notification. A **weekly summary** on Monday counts what airs
  that week and the episodes you have left to catch up.
- **Kioku** can read the Crunchyroll history on its own once a day or week.
  As after **Sync history**, nothing is written: a notification says how
  many changes wait for your review, and opens Kioku.
  It can also look in your Downloads folder, about once an hour, for a
  Netflix or Prime Video history saved in the last two weeks: files with
  "netflix", "prime" or "amazon" in their name that read as that history.
  Kioku then offers to review the file; nothing is read beyond that folder,
  and a file you set aside is not offered again.
- **New versions**: Kuro checks GitHub for its latest release and notifies you
  once when a newer one is out, showing it in the sidebar and in
  **Settings › About** (which also has a manual check button). From there you
  can install it in place with download and install progress, open the release
  page, or **Skip this version**. Automatic checks can be turned off there.
- **Links** open titles, searches and tabs, and a few do things without
  bringing the window forward, so a desktop shortcut, a hotkey tool or a
  Stream Deck can use them:

  | Link | Does |
  | --- | --- |
  | `kuro://step/anilist/anime/<id>?by=1` | Adds 1 to 10 episodes or chapters (negative removes them) |
  | `kuro://binge/anilist/anime/<id>` | Opens the binge session |
  | `kuro://random/anime` | Opens a random title |
  | `kuro://refresh` | Reads the list from the account again |

  Step links change your list, so they do nothing until **Allow links that
  change my list** is on; then a title's menu copies one. They only touch
  titles already in the list, never move a finished title and answer with a
  notification when the window is not in front.

## Project structure

A Cargo workspace of four crates. Each one depends only on those above it in
this list, so the rules can be tested without a network or a window.

| Crate | Package | What it holds |
| --- | --- | --- |
| `crates/core` | `kuro-core` | The domain: model, list rules, statistics, calendar and SQLite store. No network, no interface. |
| `crates/api` | `kuro-api` | Every remote service behind one `Api`: AniList, MyAnimeList, music, Google Calendar, GitHub releases, sign-in and Kioku's sources. |
| `crates/app` | `kuro-anime` | The program: interface (egui), background work and Windows integration. |
| `crates/setup` | `kuro-setup` | The setup, with the program inside (`KURO_PAYLOAD` at build time). |

```text
kuro/
├─ crates/
│  ├─ core/src/
│  │  ├─ model.rs         ListEntry, Media, Schedule, custom list names
│  │  ├─ progress.rs      rules that turn an action into a new entry
│  │  ├─ list.rs          filtering (status, format, genre, custom list) and sorting
│  │  ├─ stats.rs         counts by status and Insights (scores, genres, years…)
│  │  ├─ calendar.rs      upcoming episodes, .ics, delays and breaks
│  │  ├─ friends.rs       friends, titles in common, taste match and picks
│  │  ├─ notify.rs        which episode notifications are due
│  │  ├─ reminders.rs     titles left behind and the weekly summary
│  │  ├─ overview.rs      every title of a franchise, in order
│  │  ├─ season.rs · links.rs · backup.rs · settings.rs · library.rs
│  │  ├─ store.rs         SQLite: library, outbox, cache, settings, books, Kioku
│  │  └─ kioku/           history items, the matcher and the review
│  ├─ api/src/
│  │  ├─ lib.rs           Api: one facade over every service
│  │  ├─ anilist.rs · mal.rs   lists, search, details, custom lists and tags
│  │  ├─ music.rs         openings and endings, and where to play them
│  │  ├─ google.rs        the Google calendar of episodes
│  │  ├─ updates.rs       the latest release on GitHub
│  │  ├─ oauth.rs · secrets.rs · http.rs · images.rs
│  │  └─ kioku/           Crunchyroll, Netflix and Prime Video histories
│  ├─ app/src/
│  │  ├─ app/             state, and what changes it:
│  │  │  ├─ mod.rs        App: library, save, undo, links
│  │  │  ├─ views.rs      the state of each screen, Act and Route
│  │  │  ├─ acts.rs       requests from the interface
│  │  │  ├─ events.rs     answers from the background, schedule changes
│  │  │  ├─ timers.rs     notifications, reminders, backups, new versions
│  │  │  ├─ calendar.rs   the .ics file and Google Calendar
│  │  │  ├─ kioku.rs      applying a Kioku review
│  │  │  ├─ library.rs    My Reading library state and actions
│  │  │  ├─ reader.rs     local reader navigation and progress
│  │  │  ├─ mark.rs       prompting/auto-marking chapters from the reader
│  │  │  └─ window.rs     keys, clipboard, settings changes, the window
│  │  ├─ backend/         work off the interface thread:
│  │  │  ├─ mod.rs        Event, the runtime and the response cache
│  │  │  ├─ sync.rs       reading the list and sending changes
│  │  │  ├─ files.rs      images, file dialogs, backups
│  │  │  ├─ google.rs     Google Calendar
│  │  │  └─ history.rs    Kioku: reading and matching a history
│  │  ├─ ui/              one file per screen: mylist, detail, browse,
│  │  │                   calendar, friends, stats, settings, kioku,
│  │  │                   library, reader, ownlists, rows, extra,
│  │  │                   dialogs (editor, palette, toasts), float (widget)
│  │  ├─ cbz.rs · cbr.rs · pdf.rs · epub.rs · folder.rs   local reader formats
│  │  ├─ confetti.rs      completion confetti effect
│  │  ├─ strings.txt      every text in 7 languages
│  │  └─ system.rs · theme.rs · widgets.rs · i18n.rs · format.rs …
│  └─ setup/src/          engine, window, texts and whats-new.txt
├─ docs/screenshots/      the pictures of this README
├─ packaging/windows/     build.ps1 (the setup, into dist\) and test.ps1
└─ .github/               CI, the release workflow and branch rules
```

Things move one way. The interface never changes state while it draws: it
asks with an `Act`, which `app/acts.rs` applies after the frame. Network and
disk work runs in `backend/` and comes back as an `Event`, which
`app/events.rs` handles. Every change to the list goes through `App::save`
(or `App::change`, which also offers to undo it): the store keeps it with an
entry in the outbox, and `backend/sync.rs` sends it, retrying while offline.

## Security

- `unsafe` code is forbidden in every crate of this workspace, except the
  setup's Start menu and desktop shortcuts (`crates/setup/src/win.rs`), which
  need COM.
- Tokens are kept in the Windows Credential Manager, never on disk or in logs.
- Sign-in listens on 127.0.0.1 only while it runs, and checks Host, Origin,
  state and a one-time nonce. MyAnimeList uses PKCE.
- HTTPS only, bounded response sizes, images only from known hosts and decoded
  within limits.
- The local reader refuses pages declaring more than 80 MP before decoding,
  caps concurrent page decoding, handles RAR 3/4 archives safely, and renders
  PDFs in pure Rust (`hayro`).
- Links from other programs must match a known form. Only web addresses are
  ever handed to the system.
- Kioku talks only to www.crunchyroll.com, follows no redirects and sends its
  own user agent (`Kuro-Kioku/<version>`). Its sign-in window only shows
  Crunchyroll's pages over HTTPS and keeps nothing on disk.
- The check for new versions asks only api.github.com for Kuro's latest
  release, with its own user agent and no redirects, and opens only Kuro's own
  release pages.
- `cargo deny check` covers advisories, licences and sources.

## Tests

    cargo test --workspace
    cargo test -p kuro-api --test live -- --ignored     # real AniList; Crunchyroll with KURO_KIOKU_ETP_RT,
                                                        # a Netflix file with KURO_KIOKU_NETFLIX_CSV
                                                        # a Prime Video file with KURO_KIOKU_AMAZON_FILE
    cargo test -p kuro-anime --test shots -- --ignored --test-threads=1 # renders every screen to target/shots
    cargo test -p kuro-anime --test shots readme -- --ignored         # the newer README pictures, to docs/screenshots
    cargo clippy --workspace --all-targets -- -D warnings

`KURO_PROFILE_DIR=<folder>` runs a separate profile.

## Branches and releases

Work happens on `develop`, the default branch. `main` holds what is published
and only moves through a release.

The version is the one in the root `Cargo.toml`, and on `develop` it is always
the next release. To publish it, run **Actions › Release** from `develop` with
*dry run* off. It runs the whole CI, fast-forwards `main`, tags it, publishes
the executable and moves `develop` to the next minor version. Nothing is
pushed until everything has been built. It needs a write deploy key in the
`RELEASE_DEPLOY_KEY` secret; the client IDs come from the repository variables
`KURO_ANILIST_CLIENT_ID` and `KURO_MAL_CLIENT_ID`.

`crates/setup/whats-new.txt` is the changelog users read. Its first section is
always the version in `Cargo.toml`, and a change users will notice adds a short
line there, in every language, in the same commit. The setup lists these lines
when it updates an older Kuro, and the GitHub release starts with their English,
followed by the commits (`git cliff`). Tests check the file; CI warns when
`feat` or `fix` commits leave it untouched; the release refuses an empty
section and starts the next version's.

After cloning, turn on the local guard for `main`, `develop` and version tags:

    git config core.hooksPath .githooks

`.github/rulesets/apply.sh` sets the same rules on GitHub, which a private
repository only allows with GitHub Pro.

### Publishing to crates.io

The release has a second box, *publish crates*, off by default. On, it also
publishes `kuro-core`, `kuro-api` and `kuro-anime` (the program: `cargo install
kuro-anime` installs `kuro`; the name `kuro` belongs to someone else) after the
release is out. With *dry run* on, it only checks that they can be published.
`kuro-setup` is never published. The crates are licensed MIT OR Apache-2.0.

It uses Trusted Publishing, so no token is stored. Once, per crate: publish the
first version by hand (`cargo publish -p <crate>` with a temporary token, then
revoke it), then on crates.io › the crate › Settings › Trusted Publishing add
repository `Simdrom/kuro`, workflow `release.yml` and environment `crates-io`
(create that environment in the repository settings; a required reviewer makes
it ask before every publish). crates.io never deletes a version, it only
yanks it.
