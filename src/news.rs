//! Two notes about the program itself, shown as notices from the icon by the clock: what is new after an update, and
//! that there is a newer version. The second is a choice in the menu. The Store copy asks the Store once a day, through
//! Windows, and speaks up only when the Store has not installed the update by itself; there the choice begins ticked.
//! The download asks GitHub for the number of the latest release, and only once the person has ticked it.

use crate::lang::{fill, tr, Lang};
use crate::{read_number, save_number, Name, OWN_KEY};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{h, w, HSTRING};
use windows::Data::Json::JsonObject;
use windows::Services::Store::StoreContext;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const NOW: &str = env!("CARGO_PKG_VERSION");
/// The version that WHATS_NEW is about. A test fails until both are renewed for the next one.
#[cfg(test)]
const ABOUT: &str = "1.2.0";
/// Windows shows no more than four lines of a notice, so this is short. The second is left out while all alerts are off.
const WHATS_NEW: &str = texts!("Finished days of your log now go to Documents, where a service like OneDrive may copy them.");
const BATTERY: &str = texts!("Battery warnings are on.");
const WHERE: &str = texts!("Click for Settings.");
const WAITING: &str = texts!("A newer version is waiting in the Microsoft Store. Click here to open the Store and update.");

const OUT: &str = texts!("Version {0} is out. Click here to open its page.");

/// Whether to tell of newer versions; ticked or not in the menu.
const TELL: Name = w!("TellNewVersion");
const VERSION: Name = w!("Version");
/// The day an update was first seen waiting, and the day the person was last told; counted from 1970, 0 for none.
const SEEN: Name = w!("UpdateSeen");
const TOLD: Name = w!("UpdateTold");
/// The version those days are about, from GitHub; the Store does not say which one waits.
const WHICH: Name = w!("UpdateVersion");
/// The day it last asked whether there is a newer version.
const ASKED: Name = w!("UpdateAsked");
/// The Store installs most updates by itself within this many days, so nobody is told before.
const PATIENCE: u32 = 3;
const DAY: Duration = Duration::from_secs(86_400);
const AGAIN: u32 = 30;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    /// The program's own settings.
    Settings,
    /// The releases on GitHub.
    Releases,
    Store,
}

/// When the last note went out. The next one waits as an alert does, or it would take the first one's place at once.
static LAST_NOTE: Mutex<Option<Instant>> = Mutex::new(None);
static WAITING_NOTES: Mutex<VecDeque<(String, Page)>> = Mutex::new(VecDeque::new());
/// What a click on the notice that is on show opens; none when it is an alert's, which opens the panel.
static ON_SHOW: Mutex<Option<Page>> = Mutex::new(None);

/// Called first of all, before anything saves a choice of its own.
pub fn start() {
    let used_before = unsafe {
        let mut key = HKEY::default();
        let there = RegOpenKeyExW(HKEY_CURRENT_USER, OWN_KEY, None, KEY_READ, &mut key).is_ok();
        if there {
            let _ = RegCloseKey(key);
        }
        there
    };
    // An uninstall takes the choices away and leaves the log, if the person says so. Its days are a sign of an older version too.
    // They are in the program's own folder. The archive is not looked for here: it can be slow or away, and the meters wait.
    let used_before = used_before || crate::log::folder().is_some_and(|own| crate::log::older_days(&own, crate::dates::day_of(crate::dates::now())));
    let saved = read_number(OWN_KEY, VERSION);
    if is_news(saved, used_before, number(NOW)) {
        let (text, page) = updated(crate::lang::current(), NOW, crate::alert::on());
        add(text, page);
        if saved.is_none_or(|before| before < number("1.2.0")) && crate::choices::was_cut() {
            add(tr("Your log was set to keep days for more than ten years. Ten years is now the longest, so it keeps them for ten.").to_string(), Page::Settings);
        }
    }
    if saved != Some(number(NOW)) {
        save_number(VERSION, number(NOW));
    }
    std::thread::spawn(keep_asking);
}

pub fn on() -> bool {
    read_number(OWN_KEY, TELL).map_or(crate::store::packaged(), |v| v == 1)
}

pub fn set_on(on: bool) -> bool {
    save_number(TELL, on as u32)
}

pub fn number(version: &str) -> u32 {
    version.split('.').take(3).fold(0, |n, part| n << 8 | part.parse::<u32>().unwrap_or(0).min(255))
}

/// Versions before 1.1.0 saved no number, so their choices are the only sign of them.
fn is_news(saved: Option<u32>, used_before: bool, now: u32) -> bool {
    saved.map_or(used_before, |before| before < now)
}

/// What the notice after an update says, and what a click on it opens.
fn updated(lang: Lang, version: &str, alerts: bool) -> (String, Page) {
    let all = [Some(lang.fill("Updated to version {0}.", &[&version])), Some(lang.tr(WHATS_NEW).into()), alerts.then(|| lang.tr(BATTERY).into()), Some(lang.tr(WHERE).into())];
    (all.into_iter().flatten().collect::<Vec<String>>().join(" "), Page::Settings)
}

fn add(text: String, page: Page) {
    WAITING_NOTES.lock().unwrap().push_back((text, page));
}

fn keep_asking() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    loop {
        // Not in the rush after sign-in. Then a tick in the menu counts within some minutes.
        std::thread::sleep(Duration::from_secs(300));
        // Once a day, kept between runs, so that restarting the meters does not ask again.
        let today = day_now();
        if on() && ask_today(read_number(OWN_KEY, ASKED), today) {
            save_number(ASKED, today);
            if crate::store::packaged() {
                ask_the_store();
            } else {
                ask_github();
            }
        }
    }
}

fn ask_the_store() {
    let waiting = StoreContext::GetDefault()
        .and_then(|store| store.GetAppAndOptionalStorePackageUpdatesAsync())
        .and_then(|asked| asked.join())
        .and_then(|updates| updates.Size());
    // No answer, such as without a network, says nothing either way.
    // The tick is read again now: it may have been turned off while the Store answered.
    if let Some(count) = waiting.ok().filter(|_| on()) {
        if told_now(count > 0, PATIENCE) {
            add(tr(WAITING).to_string(), Page::Store);
        }
    }
}

fn ask_github() {
    let Some(name) = latest_release().filter(|_| on()) else { return };
    let newer = number(&name) > number(NOW);
    if newer && read_number(OWN_KEY, WHICH) != Some(number(&name)) {
        // Another one than last time, so it is told afresh.
        save_number(SEEN, 0);
        save_number(TOLD, 0);
        save_number(WHICH, number(&name));
    }
    if told_now(newer, 0) {
        add(fill(OUT, &[&name]), Page::Releases);
    }
}

/// The number of the latest release on GitHub, such as 1.1.0.
fn latest_release() -> Option<String> {
    let answer = crate::speed::get(w!("api.github.com"), h!("/repos/GeodeForge/taskbar-system-hud/releases/latest"))?;
    let mut text = Vec::new();
    let mut piece = [0u8; 16 * 1024];
    loop {
        match answer.read(&mut piece)? {
            0 => break,
            got => text.extend(&piece[..got]),
        }
        if text.len() > 1 << 20 {
            return None;
        }
    }
    version_in(&String::from_utf8(text).ok()?)
}

fn version_in(answer: &str) -> Option<String> {
    let tag = JsonObject::Parse(&HSTRING::from(answer)).and_then(|a| a.GetNamedString(h!("tag_name"))).ok()?.to_string();
    let name = tag.strip_prefix('v').unwrap_or(&tag);
    // It is shown in a notice, so nothing but a plain number is taken.
    let parts: Vec<&str> = name.split('.').collect();
    let plain = parts.len() == 3 && parts.iter().all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    plain.then(|| name.to_string())
}

/// Today, counted in days since 1970.
fn day_now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| (t.as_secs() / DAY.as_secs()) as u32)
}

/// Whether to ask today: not yet asked today, or the clock was put back since.
fn ask_today(asked: Option<u32>, today: u32) -> bool {
    asked.is_none_or(|day| day != today)
}

fn told_now(waiting: bool, patience: u32) -> bool {
    let today = day_now();
    let before = (read_number(OWN_KEY, SEEN).unwrap_or(0), read_number(OWN_KEY, TOLD).unwrap_or(0));
    let (after, tell) = look(waiting, before, today, patience);
    if after != before {
        save_number(SEEN, after.0);
        save_number(TOLD, after.1);
    }
    tell
}

/// From whether an update waits and the days it was seen and told: the days to keep, and whether to tell now.
fn look(waiting: bool, (seen, told): (u32, u32), today: u32, patience: u32) -> ((u32, u32), bool) {
    if !waiting {
        return ((0, 0), false);
    }
    // A clock that was put back starts the count again.
    let seen = if seen == 0 || seen > today { today } else { seen };
    // Told on a day still to come means told by a clock that was ahead: counted as told today, not told again.
    let told = told.min(today);
    let tell = today - seen >= patience && (told == 0 || today - told >= AGAIN);
    ((seen, if tell { today } else { told }), tell)
}

/// Shows the next notice by the way given: an alert first; a note only when no alert waits or has just gone out, so
/// that a note never takes an alert's place.
pub fn next(now: Instant, mut notify: impl FnMut(&str, bool) -> bool) {
    if let Some(notice) = crate::alert::take(now) {
        if notify(&notice, true) {
            replaced();
        } else {
            crate::alert::give_back(&notice);
        }
    } else if crate::alert::quiet(now) {
        show(now, |note| notify(note, false));
    }
}

/// Shows the next note, if there is one and none went out just now, by the way given; it waits when that says it could not be
/// shown.
fn show(now: Instant, notify: impl FnOnce(&str) -> bool) {
    let mut last = LAST_NOTE.lock().unwrap();
    if last.is_some_and(|last| now.duration_since(last) < crate::alert::NEXT_AFTER) {
        return;
    }
    let mut notes = WAITING_NOTES.lock().unwrap();
    if let Some((text, page)) = notes.pop_front() {
        if notify(&text) {
            *ON_SHOW.lock().unwrap() = Some(page);
            *last = Some(now);
        } else {
            notes.push_front((text, page));
        }
    }
}

/// An alert's notice has taken the place of the note.
fn replaced() {
    *ON_SHOW.lock().unwrap() = None;
}

/// Opens the page of the note that was clicked, or the settings by the way given. False when the notice was not one of these.
pub fn clicked(settings: impl FnOnce()) -> bool {
    let Some(page) = ON_SHOW.lock().unwrap().take() else { return false };
    let page: &HSTRING = match page {
        Page::Settings => {
            settings();
            return true;
        }
        Page::Releases => h!("https://github.com/GeodeForge/taskbar-system-hud/releases"),
        Page::Store => h!("ms-windows-store://downloadsandupdates"),
    };
    unsafe {
        ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_new_is_about_this_version() {
        assert_eq!(ABOUT, NOW, "write WHATS_NEW for this version, with its translations");
    }

    #[test]
    fn only_a_newer_version_is_news() {
        let v = number;
        assert!(v("1.1.0") > v("1.0.9") && v("2.0.0") > v("1.200.7"));
        assert!(is_news(Some(v("1.0.0")), true, v("1.1.0")));
        assert!(!is_news(Some(v("1.1.0")), true, v("1.1.0")));
        assert!(!is_news(Some(v("1.2.0")), true, v("1.1.0")));
        assert!(is_news(None, true, v("1.1.0")));
        assert!(!is_news(None, false, v("1.1.0")), "a first install is not an update");
    }

    #[test]
    fn a_waiting_update_is_told_after_some_days_and_then_once_a_month() {
        let mut kept = (0, 0);
        let mut told = Vec::new();
        for day in 1000..1070 {
            let (after, tell) = look(true, kept, day, PATIENCE);
            kept = after;
            if tell {
                told.push(day);
            }
        }
        assert_eq!(told, [1003, 1033, 1063]);
        assert_eq!(look(false, kept, 1070, PATIENCE), ((0, 0), false));
        // A clock that was ahead and is put right neither tells again nor waits again.
        assert_eq!(look(true, (2000, 2000), 1070, PATIENCE), ((1070, 1070), false));
        assert_eq!(look(true, (2000, 2000), 1070, 0), ((1070, 1070), false));
        assert_eq!(look(true, (0, 0), 1070, 0), ((1070, 1070), true));
    }

    #[test]
    fn it_asks_once_a_day_whatever_the_restarts() {
        assert!(ask_today(None, 1000));
        assert!(!ask_today(Some(1000), 1000), "asked already today, before a restart");
        assert!(ask_today(Some(999), 1000));
        assert!(ask_today(Some(1005), 1000), "the clock was put back");
    }

    #[test]
    fn the_notes_fit_a_notice_in_every_language() {
        for lang in Lang::ALL {
            for text in [updated(lang, "10.10.10", true).0, lang.tr(WAITING).to_string(), lang.fill(OUT, &[&"10.10.10"])] {
                assert!(text.encode_utf16().count() <= 255, "{lang:?}: {text}");
            }
        }
    }

    #[test]
    fn only_a_plain_version_is_taken_from_the_answer() {
        assert_eq!(version_in(r#"{"id":1,"tag_name":"v1.2.0","name":"x"}"#).as_deref(), Some("1.2.0"));
        assert_eq!(version_in(r#"{"tag_name":"1.10.3"}"#).as_deref(), Some("1.10.3"));
        for wrong in ["", "[]", "{}", r#"{"tag_name":7}"#, r#"{"tag_name":"v1.2"}"#, r#"{"tag_name":"v1.2.0-beta"}"#, r#"{"tag_name":"v1.2.0 click now"}"#, r#"{"tag_name":"v1.2.99999"}"#] {
            assert_eq!(version_in(wrong), None, "{wrong}");
        }
    }

    #[test]
    #[ignore = "asks GitHub; run with --ignored --nocapture"]
    fn live_latest_release() {
        println!("latest release {:?}, this is {NOW}", latest_release());
    }

    #[test]
    fn a_note_that_could_not_be_shown_waits() {
        add("one".into(), Page::Store);
        let start = Instant::now();
        show(start, |_| false);
        assert_eq!(WAITING_NOTES.lock().unwrap().len(), 1);
        show(start, |text| text == "one");
        assert!(WAITING_NOTES.lock().unwrap().is_empty());
        assert_eq!(*ON_SHOW.lock().unwrap(), Some(Page::Store));
        replaced();
        assert!(!clicked(|| panic!("no note is on show")));
        // The one after an update opens the settings, once.
        add("two".into(), Page::Settings);
        // Not at once after the first, whose place it would take.
        show(start + Duration::from_secs(9), |_| panic!("too soon"));
        show(start + Duration::from_secs(10), |text| text == "two");
        let mut opened = 0;
        assert!(clicked(|| opened += 1) && !clicked(|| panic!("clicked already")) && opened == 1);
    }

    /// Windows shows no more than four lines of a notice's text, and a notice is 364 wide at 100%, with 16 left free at
    /// each side. A picture beside the text can take 64 more. Measured in the fonts that Windows writes these languages in.
    #[test]
    fn what_is_new_is_shown_whole() {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::*;
        let lines = |lang: Lang, text: &str| unsafe {
            let face = match lang {
                Lang::Zh => w!("Microsoft YaHei UI"),
                Lang::Ja => w!("Yu Gothic UI"),
                _ => w!("Segoe UI"),
            };
            let dc = CreateCompatibleDC(None);
            let font = CreateFontW(-56, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, face);
            let before = SelectObject(dc, font.into());
            let high = |text: &str| {
                let mut area = RECT { right: 4 * 268, ..Default::default() };
                DrawTextW(dc, &mut text.encode_utf16().collect::<Vec<_>>(), &mut area, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
                area.bottom
            };
            let lines = high(text) / high("A");
            SelectObject(dc, before);
            let _ = (DeleteObject(font.into()), DeleteDC(dc));
            lines
        };
        for lang in Lang::ALL {
            let (whole, page) = updated(lang, NOW, true);
            assert_eq!(page, Page::Settings);
            assert!((2..=4).contains(&lines(lang, &whole)), "{lang:?}: {} lines: {whole}", lines(lang, &whole));
            // Settings is called what it is called elsewhere.
            assert!(lang.tr(WHERE).contains(lang.tr("Settings")), "{lang:?}");
            assert!(!updated(lang, NOW, false).0.contains(lang.tr(BATTERY)) && whole.contains(lang.tr(BATTERY)));
        }
        assert!(lines(Lang::En, "A short one.") == 1 && lines(Lang::En, &"A long line of plain words. ".repeat(12)) > 4, "it counts lines");
    }
}
