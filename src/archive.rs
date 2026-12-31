//! Where the finished days of the log are kept: at first in Documents, in a folder for this computer, which both the
//! Store copy and the download use, and which stays when either is removed. Settings can choose another place.
//!
//! The place last used is saved, so that a change of any kind (another choice, a new name for the computer, Documents
//! moved elsewhere) is noticed and the days are brought along (log.rs).

use crate::log::Places;
use crate::remote::{read_long_text, save_text};
use crate::Name;
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::UI::Shell::FOLDERID_Documents;

const CHOSEN: Name = w!("LogArchivePlace");
const LAST: Name = w!("LogArchiveLast");
/// Places that still hold days, with `|` between them, which no path has.
const BEFORE: Name = w!("LogArchiveBefore");
/// The number of the drive that each of these places was last seen on: `number path`, with `|` between them.
const DRIVES: Name = w!("LogArchiveDrives");
/// The folder in Documents whose days a person said are not this computer's.
const NOT_OURS: Name = w!("LogArchiveNotOurs");
const FOLDER: &str = "Taskbar System HUD";
/// In an archive's folder, the mark of the computer whose days it holds. Two computers can have one name and share one
/// Documents folder, and each must leave the other's days alone.
const MARK: &str = "computer.id";

fn read(name: Name) -> String {
    read_long_text(name).unwrap_or_default()
}

/// A test that moves days without settings of its own saves none, so it leaves the person's alone.
fn save(name: Name, text: &str) -> bool {
    #[cfg(test)]
    if crate::trial::none() {
        return true;
    }
    save_text(name, text)
}

fn computer() -> String {
    let name: String = std::env::var("COMPUTERNAME").unwrap_or_default().chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).collect();
    if name.is_empty() { "PC".into() } else { name }
}

/// The place in Documents. Windows only says where that is, without a look at it: it may be on a share that is slow or away.
fn first() -> Option<PathBuf> {
    let documents = || crate::setup::known_folder_unseen(&FOLDERID_Documents);
    #[cfg(test)]
    let documents = || crate::trial::documents().or_else(documents);
    Some(documents()?.join(FOLDER).join(computer()))
}

fn wanted() -> Option<PathBuf> {
    match read(CHOSEN) {
        chosen if chosen.is_empty() => first(),
        chosen => Some(chosen.into()),
    }
}

/// The place chosen in Settings, or the one in Documents; beside it, if that one is another computer's. It looks into
/// up to nine folders, which a slow drive or share holds up, so no window calls it on its own thread.
pub fn place() -> Option<PathBuf> {
    Some(own_one(wanted()?, &own_mark(), Path::new(&read(LAST))))
}

/// The same from what is saved, without a look at any folder, for a window to show until `place` has answered.
pub fn place_unseen() -> Option<PathBuf> {
    let (wanted, last) = (wanted()?, PathBuf::from(read(LAST)));
    let beside = (2..10).any(|i| same(&numbered(&wanted, i), &last));
    Some(if beside { last } else { wanted })
}

/// A number for this computer that stays the same when the program is removed and installed again, and that says nothing
/// about the computer: it is made from the one Windows gave itself, which cannot be had back from it.
fn own_mark() -> String {
    use windows::Win32::System::Registry::*;
    static KNOWN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let make = || {
        let mut text = [0u16; 64];
        let mut size = size_of_val(&text) as u32;
        let (at, name) = (w!("SOFTWARE\\Microsoft\\Cryptography"), w!("MachineGuid"));
        let into = Some(text.as_mut_ptr() as *mut _);
        let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, at, name, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, None, into, Some(&mut size)) };
        let guid = if read.is_ok() { String::from_utf16_lossy(&text).trim_end_matches('\0').to_string() } else { computer() };
        format!("{:016x}", crate::alert::owner(&format!("archive {guid}")))
    };
    KNOWN.get_or_init(make).clone()
}

#[cfg(test)]
thread_local! {
    /// How often this thread looked into a folder for its mark.
    pub static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone, PartialEq, Debug)]
enum Marked {
    /// No computer has the folder.
    Free,
    By(String),
    /// There is a mark, or may be one, and it cannot be read now: nobody knows whose the folder is.
    Unknown,
}

fn mark_in(place: &Path) -> Marked {
    #[cfg(test)]
    LOOKS.set(LOOKS.get() + 1);
    match std::fs::read_to_string(place.join(MARK)) {
        // A power cut can leave zeros in place of the text.
        Ok(text) => Some(text.trim_matches(|c: char| c.is_whitespace() || c == '\0')).filter(|t| !t.is_empty()).map_or(Marked::Free, |t| Marked::By(t.into())),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => Marked::Free,
        Err(_) => Marked::Unknown,
    }
}

/// Whether a folder holds another computer's days, or this one's from before Windows was installed again.
pub fn is_anothers(place: &Path) -> bool {
    matches!(mark_in(place), Marked::By(m) if m != own_mark())
}

/// Marks a folder as this computer's, if no computer has.
pub fn claim(place: &Path) {
    if place.is_dir() && mark_in(place) == Marked::Free {
        take_over(place);
    }
}

/// Marks a folder as this computer's, whoever had it. Says whether it could.
pub fn take_over(place: &Path) -> bool {
    std::fs::write(place.join(MARK), own_mark()).is_ok()
}

/// The folder in Documents with this computer's name, when it holds days under another mark: another computer's, or
/// this one's from before Windows was installed again, which gave it another number. Only the person knows which, so
/// they are asked once. A folder chosen by hand was asked about when it was chosen.
pub fn whose() -> Option<PathBuf> {
    if is_chosen() {
        return None;
    }
    first().filter(|f| !same(f, Path::new(&read(NOT_OURS))) && is_anothers(f) && crate::log::has_days(f))
}

/// Keeps the answer that the days in a folder are not this computer's.
pub fn not_ours(place: &Path) -> bool {
    save(NOT_OURS, &place.to_string_lossy())
}

/// Takes the mark away from a folder with no days left in it.
pub fn give_up(place: &Path) {
    if mark_in(place) == Marked::By(own_mark()) {
        let _ = std::fs::remove_file(place.join(MARK));
    }
}

/// A folder itself, or "name (2)", "name (3)" beside it.
fn numbered(folder: &Path, i: u32) -> PathBuf {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    if i == 1 { folder.into() } else { folder.with_file_name(format!("{name} ({i})")) }
}

/// The folder at `wanted`, or the first of those beside it that no other computer has. While the drive is away, or the mark of
/// the one used last cannot be read, nothing says whose they are, and that one stands. Another one whose mark cannot be read
/// may be another computer's, and is not taken.
fn own_one(wanted: PathBuf, mine: &str, last: &Path) -> PathBuf {
    let named = |i: u32| numbered(&wanted, i);
    if !wanted.exists() {
        if let Some(used) = (2..10).map(named).find(|p| same(p, last)) {
            return used;
        }
    }
    let marks: Vec<_> = (1..10).map(|i| (named(i), mark_in(&named(i)))).collect();
    let one = |fits: &dyn Fn(&(PathBuf, Marked)) -> bool| marks.iter().find(|m| fits(m)).map(|m| m.0.clone());
    let used = one(&|m| m.1 == Marked::Unknown && same(&m.0, last));
    used.or_else(|| one(&|m| m.1 == Marked::By(mine.into()))).or_else(|| one(&|m| m.1 == Marked::Free)).unwrap_or(wanted)
}

/// The number of the drive a place is on, which Windows gives it when it is formatted.
fn drive(place: &Path) -> Option<u32> {
    #[cfg(test)]
    if let Some(number) = crate::trial::drive(place) {
        return Some(number);
    }
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};
    let (mut root, mut number) = ([0u16; 1024], 0u32);
    unsafe {
        GetVolumePathNameW(&HSTRING::from(place), &mut root).ok()?;
        GetVolumeInformationW(windows::core::PCWSTR(root.as_ptr()), None, Some(&mut number), None, None, None).ok()?;
    }
    Some(number)
}

fn drive_in(kept: &str, place: &Path) -> Option<u32> {
    let of = |part: &str| part.split_once(' ').and_then(|(number, path)| same(Path::new(path), place).then(|| number.parse().ok())?);
    kept.split('|').find_map(of)
}

/// Whether a place that is missing was last seen on another drive than the one there now, as when another stick has
/// taken the letter.
pub fn on_another_drive(place: &Path) -> bool {
    !place.exists() && drive_in(&read(DRIVES), place).is_some_and(|before| drive(place).is_some_and(|now| now != before))
}

/// Whether a place that is missing is gone for good: its own drive is there, and the folder is not on it. Where the
/// drive's number was never seen, nothing says that it is the same drive.
pub fn is_gone(place: &Path) -> bool {
    place.try_exists().is_ok_and(|there| !there) && drive_in(&read(DRIVES), place).is_some_and(|before| drive(place) == Some(before))
}

/// Keeps the number of the drive that is there now as the one meant for a place: once a person has chosen the place on
/// it, and before the first day goes there. A drive that gives no number cannot be told from another. Says whether it
/// is kept.
pub fn accept_drive(place: &Path) -> bool {
    let kept = read(DRIVES);
    let now = drive(place).map(|number| format!("{number} {}", place.display()));
    let others = kept.split('|').filter(|part| !part.is_empty() && drive_in(part, place).is_none()).map(String::from);
    let all: Vec<String> = others.chain(now).collect();
    all.join("|") == kept || save(DRIVES, &all.join("|"))
}

fn is_in(list: &str, place: &Path) -> bool {
    list.split('|').any(|p| !p.is_empty() && same(Path::new(p), place))
}

/// Whether days have gone to a place. One that was only chosen has none to miss.
pub fn was_used(place: &Path) -> bool {
    is_in(&read(LAST), place) || is_in(&read(BEFORE), place)
}

/// Takes a place down as one that holds days, and the number of its drive, before the first day goes there: by the next
/// day another stick may have its letter. Says whether both are kept; until they are, no day goes.
pub fn about_to_use(place: &Path) -> bool {
    let (last, before) = (read(LAST), read(BEFORE));
    if !is_in(&last, place) {
        if !last.is_empty() && !is_in(&before, Path::new(&last)) {
            let with = if before.is_empty() { last } else { format!("{before}|{last}") };
            if !save(BEFORE, &with) {
                return false;
            }
        }
        if !save(LAST, &place.to_string_lossy()) {
            return false;
        }
    }
    drive_in(&read(DRIVES), place).is_some() || accept_drive(place)
}

/// Forgets every place that held days, once all days are deleted.
pub fn none_left() {
    let _ = save(BEFORE, "") && save(LAST, "");
}

/// Saves a place chosen in Settings; the one in Documents is saved as no choice, so that it follows Documents.
pub fn save_place(place: &Path) -> bool {
    let chosen = if first().is_some_and(|f| same(&f, place)) { String::new() } else { place.to_string_lossy().into_owned() };
    save_choice(&chosen)
}

/// The choice as it is saved: a folder, or nothing for the one in Documents.
pub fn choice() -> String {
    read(CHOSEN)
}

pub fn save_choice(chosen: &str) -> bool {
    save_text(CHOSEN, chosen)
}

/// Whether the place is one a person chose, which a later install does not know of.
pub fn is_chosen() -> bool {
    !read(CHOSEN).is_empty()
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'))
}

pub fn places(own: PathBuf) -> Places {
    places_with(own, place())
}

/// The places if the archive were at `now`, as Settings asks before it saves one.
pub fn places_with(own: PathBuf, now: Option<PathBuf>) -> Places {
    arranged(own, now, &read(LAST), &read(BEFORE))
}

fn arranged(own: PathBuf, now: Option<PathBuf>, last: &str, before: &str) -> Places {
    let archive = now.filter(|n| !same(n, &own));
    let mut kept: Vec<PathBuf> = Vec::new();
    for old in before.split('|').chain([last]).filter(|p| !p.is_empty()).map(PathBuf::from) {
        if !same(&old, &own) && !is_anothers(&old) && archive.as_ref().is_none_or(|a| !same(a, &old)) && !kept.iter().any(|k| same(k, &old)) {
            kept.push(old);
        }
    }
    Places { own, archive, before: kept }
}

/// Keeps the places that still hold days, and then the one in use, if days have gone there. In this order, a stop
/// between the two forgets none. With the log `on`, a folder that is there counts as one in use. With it off that says nothing: the
/// copy from the Store may have made it, and days that wait for the person's choice do not go there.
pub fn remember(places: &Places, on: bool) {
    let kept = read(DRIVES);
    let seen = |p: &PathBuf| drive(p).filter(|_| p.exists()).or_else(|| drive_in(&kept, p)).map(|n| format!("{n} {}", p.display()));
    let drives: Vec<String> = places.archive.iter().chain(&places.before).filter_map(seen).collect();
    if drives.join("|") != kept {
        save(DRIVES, &drives.join("|"));
    }
    let last = read(LAST);
    let used = places.archive.as_ref().filter(|a| was_used(a) || on && a.exists());
    let before: Vec<String> = places.before.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let before = before.join("|");
    if read(BEFORE) != before && !save(BEFORE, &before) {
        return;
    }
    // The one used last is among those before while the one chosen since has no day yet; emptied, it is forgotten.
    let now = used.map_or_else(|| if is_in(&before, Path::new(&last)) { last.clone() } else { String::new() }, |a| a.to_string_lossy().into_owned());
    if last != now {
        save(LAST, &now);
    }
}

/// The folder for this computer's days inside one that a person picked. One that holds days, or that is plainly this
/// program's, is taken as it is, so that an archive from before is found again.
pub fn inside(picked: &Path) -> PathBuf {
    inside_for(picked, &computer())
}

fn inside_for(picked: &Path, computer: &str) -> PathBuf {
    let named = |p: Option<&Path>, name: &str| p.and_then(Path::file_name).is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name));
    if crate::log::has_days(picked) || (named(Some(picked), computer) && named(picked.parent(), FOLDER)) {
        picked.into()
    } else if named(Some(picked), FOLDER) {
        picked.join(computer)
    } else {
        picked.join(FOLDER).join(computer)
    }
}

/// Whether days can be written at a place; what was made to find out is taken away again.
pub fn can_write(place: &Path) -> bool {
    let missing: Vec<&Path> = place.ancestors().take_while(|p| !p.exists()).collect();
    let probe = place.join("hud-write-test.tmp");
    let works = std::fs::create_dir_all(place).and_then(|_| std::fs::write(&probe, b"test")).is_ok();
    let _ = std::fs::remove_file(probe);
    for made in missing {
        let _ = std::fs::remove_dir(made);
    }
    works
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> PathBuf {
        text.into()
    }

    /// Two computers with one name and one Documents folder.
    #[test]
    fn another_computers_folder_is_left_alone() {
        let base = std::env::temp_dir().join(format!("hud-whose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (one, two) = (base.join("PC"), base.join("PC (2)"));
        let none = Path::new("");
        assert_eq!(own_one(one.clone(), "a", none), one);
        std::fs::create_dir_all(&one).unwrap();
        assert_eq!(own_one(one.clone(), "b", none), one, "with no mark it is free");
        std::fs::write(one.join(MARK), "a").unwrap();
        assert_eq!((own_one(one.clone(), "a", none), own_one(one.clone(), "b", none)), (one.clone(), two.clone()));
        assert!(is_anothers(&one) && arranged(p("C:\\own"), Some(two.clone()), &one.to_string_lossy(), "").before.is_empty());
        std::fs::create_dir_all(&two).unwrap();
        std::fs::write(two.join(MARK), "b").unwrap();
        std::fs::remove_file(one.join(MARK)).unwrap();
        assert_eq!(own_one(one.clone(), "b", none), two, "its own, though the first is free again");
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(own_one(one.clone(), "b", &two), two, "the drive is away");
        // Its own mark comes and goes with its days.
        std::fs::create_dir_all(&one).unwrap();
        claim(&one);
        assert!(!is_anothers(&one) && matches!(mark_in(&one), Marked::By(m) if m.len() == 16));
        give_up(&one);
        assert_eq!(mark_in(&one), Marked::Free);
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// A mark that is there and cannot be read says nothing. Its folder is not taken and not marked anew, unless this computer's days
    /// went there last.
    #[test]
    fn a_mark_that_cannot_be_read_is_no_free_folder() {
        let base = std::env::temp_dir().join(format!("hud-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (one, two, none) = (base.join("PC"), base.join("PC (2)"), Path::new(""));
        // A folder in the mark's place is one that Windows refuses to read as a file, like one that another program holds.
        std::fs::create_dir_all(one.join(MARK)).unwrap();
        assert_eq!(mark_in(&one), Marked::Unknown);
        assert_eq!((own_one(one.clone(), "a", none), own_one(one.clone(), "a", &two), own_one(one.clone(), "a", &one)), (two.clone(), two.clone(), one.clone()));
        claim(&one);
        give_up(&one);
        assert!(one.join(MARK).is_dir() && !is_anothers(&one));
        // Its own mark on the next one does not lead it away from the days that it wrote last.
        std::fs::create_dir_all(&two).unwrap();
        std::fs::write(two.join(MARK), "a").unwrap();
        assert_eq!((own_one(one.clone(), "a", &one), own_one(one.clone(), "a", none)), (one.clone(), two));
        std::fs::remove_dir_all(one.join(MARK)).unwrap();
        std::fs::write(one.join(MARK), [0; 16]).unwrap();
        assert_eq!(mark_in(&one), Marked::Free, "zeros from a power cut");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Windows was installed again and has another number, so the days in Documents bear another mark. The
    /// person is asked whose they are, once. Theirs, they are in view again and new days join them; not theirs, the
    /// folder is left alone.
    #[test]
    fn days_from_before_a_new_windows_are_asked_about() {
        for ours in [true, false] {
            let own = crate::trial::Settings::new("whose");
            let base = std::env::temp_dir().join(format!("hud-again-{ours}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            own.documents_at(base.clone());
            let old = base.join(FOLDER).join(computer());
            assert_eq!(whose(), None, "there is no folder");
            std::fs::create_dir_all(&old).unwrap();
            std::fs::write(old.join(MARK), "0123456789abcdef").unwrap();
            assert_eq!(whose(), None, "there are no days in it");
            for day in 20_000..20_300 {
                std::fs::write(old.join(crate::dates::write(day) + ".hudlog"), b"x").unwrap();
            }
            let seen = || crate::log::days(&places(base.join("own"))).len();
            assert_eq!((whose(), seen()), (Some(old.clone()), 0));
            if ours {
                assert!(take_over(&old));
                assert_eq!((whose(), place(), seen()), (None, Some(old.clone()), 300));
            } else {
                assert!(not_ours(&old));
                assert_eq!((whose(), place(), seen()), (None, Some(numbered(&old, 2)), 0));
            }
            std::fs::remove_dir_all(&base).unwrap();
        }
    }

    /// A window shows where the archive was last without a look at any folder.
    #[test]
    fn the_place_shown_first_is_the_one_used_last() {
        let own = crate::trial::Settings::new("unseen");
        own.documents_at(p("Q:\\Documents"));
        let first = p("Q:\\Documents").join(FOLDER).join(computer());
        assert_eq!(place_unseen(), Some(first.clone()));
        assert!(about_to_use(&numbered(&first, 3)));
        assert_eq!(place_unseen(), Some(numbered(&first, 3)));
        assert!(save_place(&p("Q:\\Mine\\PC")));
        assert_eq!(place_unseen(), Some(p("Q:\\Mine\\PC")));
    }

    /// Another stick with the archive's letter is not the archive's drive.
    #[test]
    fn a_drive_is_known_by_its_number() {
        let kept = "12 E:\\Taskbar System HUD\\PC|7 C:\\Users\\a b\\PC";
        assert_eq!((drive_in(kept, &p("e:\\taskbar system hud\\pc\\")), drive_in(kept, &p("C:\\Users\\a b\\PC")), drive_in(kept, &p("E:\\"))), (Some(12), Some(7), None));
        let here = std::env::temp_dir();
        assert!(drive(&here).is_some() && drive(&here) == drive(&here.join("not there")));
    }

    #[test]
    fn a_change_of_place_remembers_the_one_before() {
        let own = || p("C:\\own\\Logs");
        let none = arranged(own(), Some(p("D:\\A\\PC")), "", "");
        assert_eq!((none.archive, none.before), (Some(p("D:\\A\\PC")), vec![]));
        assert!(arranged(own(), Some(p("D:\\A\\PC")), "d:\\a\\pc\\", "").before.is_empty(), "the same place");
        assert_eq!(arranged(own(), Some(p("E:\\B\\PC")), "D:\\A\\PC", "").before, [p("D:\\A\\PC")]);
        // Changed again before the first move was over, then back to the first.
        assert_eq!(arranged(own(), Some(p("F:\\C\\PC")), "E:\\B\\PC", "D:\\A\\PC").before, [p("D:\\A\\PC"), p("E:\\B\\PC")]);
        assert_eq!(arranged(own(), Some(p("D:\\A\\PC")), "F:\\C\\PC", "D:\\A\\PC|E:\\B\\PC").before, [p("E:\\B\\PC"), p("F:\\C\\PC")]);
        // The log's own folder is no archive.
        let own_picked = arranged(own(), Some(own()), "D:\\A\\PC", "");
        assert_eq!((own_picked.archive, own_picked.before), (None, vec![p("D:\\A\\PC")]));
        // Without a Documents folder, what was used last is still read.
        assert_eq!(arranged(own(), None, "D:\\A\\PC", "").before, [p("D:\\A\\PC")]);
    }

    #[test]
    fn an_archive_from_before_is_found_by_picking_it_or_a_folder_above() {
        let base = std::env::temp_dir().join(format!("hud-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mine = base.join(FOLDER).join("PC");
        std::fs::create_dir_all(&mine).unwrap();
        for picked in [base.clone(), base.join(FOLDER), mine.clone()] {
            assert_eq!(inside_for(&picked, "PC"), mine, "{}", picked.display());
        }
        // Another computer's empty folder is not taken; one with days, picked on purpose, is.
        let other = base.join(FOLDER).join("OLDPC");
        std::fs::create_dir_all(&other).unwrap();
        assert_ne!(inside_for(&other, "PC"), other);
        std::fs::write(other.join("2026-12-18.hudlog"), b"x").unwrap();
        assert_eq!(inside_for(&other, "PC"), other);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_place_is_tried_without_leaving_anything_behind() {
        let base = std::env::temp_dir().join(format!("hud-try-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert!(can_write(&base.join("a").join("b")));
        assert!(!base.join("a").exists() && base.exists());
        std::fs::write(base.join("a"), b"a file").unwrap();
        assert!(!can_write(&base.join("a").join("b")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_first_place_is_in_documents_with_a_folder_for_this_computer() {
        let first = first().unwrap();
        println!("{}", first.display());
        assert!(first.parent().unwrap().ends_with(FOLDER) && !computer().contains(['\\', '/', '.', '|']));
    }
}
