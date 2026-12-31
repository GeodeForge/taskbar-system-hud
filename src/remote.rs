//! Another computer's meters, read once a second from the web page that Taskbar System HUD for Linux serves, or from
//! the figures another Windows computer shares (share.rs), and shown beside this computer's own. Only its /now address is
//! read (now.rs).

use crate::now::{Got, Where, EVERY};
pub use crate::other::{parse, Reading, STALE};
use crate::{Name, OWN_KEY};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::System::Registry::*;

/// The 0.2.0 setting: one address. It is read once as the first of the list, and still written with the first address,
/// so that going back to 0.2.0 keeps it.
pub const ADDRESS: Name = name!("RemoteAddress");
/// One line for each other computer: its address, then `|` and how it is shown, such as 100.64.0.5:8770|graphs.
pub const ADDRESSES: Name = name!("RemoteAddresses");
/// How this computer's own meters are shown, in the same words as another's: graphs, small or panel.
pub const OWN_SHOW: Name = name!("OwnShow");
/// Where on the taskbar the meters go (place::Spot).
pub const SPOT: Name = name!("MeterSpot");
/// How many other computers the meters can show.
pub const MOST: usize = crate::pack::OTHERS;
/// Each computer's four meters: CPU, RAM, GPU and Net, in place::Modules from 4 + 4k. Its GPU shows only once it has
/// reported one.
pub const fn first_meter(k: usize) -> usize {
    4 + 4 * k
}
pub const fn bits(k: usize) -> u128 {
    0b1011 << first_meter(k)
}
pub const fn gpu_bit(k: usize) -> u128 {
    1 << (first_meter(k) + 2)
}

/// Where a computer's meters are shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Show {
    /// On the taskbar with graphs, which they keep longest when room runs out, and in the panel.
    #[default]
    Graphs,
    /// On the taskbar without graphs, and in the panel.
    Small,
    /// Only in the panel.
    Panel,
    /// On the taskbar as four small bars over the start of its name, and in the panel.
    Mini,
}

impl Show {
    pub const ALL: [(Show, &'static str); 4] = [
        (Show::Graphs, texts!("taskbar graphs")),
        (Show::Small, texts!("taskbar, no graphs")),
        (Show::Mini, texts!("mini bars")),
        (Show::Panel, texts!("panel only")),
    ];

    pub fn word(self) -> &'static str {
        match self {
            Show::Graphs => "graphs",
            Show::Small => "small",
            Show::Panel => "panel",
            Show::Mini => "mini",
        }
    }

    pub fn from_word(word: &str) -> Show {
        match word.trim() {
            "small" => Show::Small,
            "panel" => Show::Panel,
            "mini" => Show::Mini,
            _ => Show::Graphs,
        }
    }
}

/// One other computer, as listed in Settings.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Wanted {
    pub address: String,
    pub show: Show,
}

/// The list as saved: one line for each computer, empty places kept so each computer keeps its place in the log.
pub fn decode(text: &str) -> [Wanted; MOST] {
    let mut list: [Wanted; MOST] = Default::default();
    for (place, line) in list.iter_mut().zip(text.split('\n')) {
        let (address, show) = line.split_once('|').unwrap_or((line, ""));
        *place = Wanted { address: address.trim().to_string(), show: Show::from_word(show) };
    }
    list
}

pub fn encode(list: &[Wanted]) -> String {
    let lines: Vec<String> = list.iter().take(MOST).map(|w| format!("{}|{}", w.address.trim(), w.show.word())).collect();
    lines.join("\n")
}

/// How this computer's meters are shown; with graphs, until it is set.
pub fn own_show() -> Show {
    Show::from_word(&read_text(OWN_SHOW))
}

pub fn save_own_show(show: Show) -> bool {
    save_text(OWN_SHOW, show.word())
}

/// Where on the taskbar the meters go, as chosen in Settings.
pub fn spot() -> crate::place::Spot {
    crate::place::Spot::from_word(&read_text(SPOT))
}

/// The place Settings names: the chosen one or, until one is chosen, where the meters are then. With the taskbar's
/// icons on the left that is the right, so that saving another setting does not move them.
pub fn spot_shown() -> crate::place::Spot {
    use crate::place::Spot;
    match spot() {
        Spot::Unchosen if icons_on_the_left() => Spot::Right,
        Spot::Unchosen => Spot::Left,
        chosen => chosen,
    }
}

fn icons_on_the_left() -> bool {
    let (mut value, mut size) = (1u32, size_of::<u32>() as u32);
    let key = windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let name = windows::core::w!("TaskbarAl");
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut value as *mut u32 as *mut _), Some(&mut size)) };
    read.is_ok() && value == 0
}

pub fn save_spot(spot: crate::place::Spot) -> bool {
    save_text(SPOT, spot.word())
}

/// The other computers listed in Settings, in their places.
pub fn saved() -> [Wanted; MOST] {
    match read_long_text(ADDRESSES) {
        Some(text) => decode(&text),
        None => decode(&read_text(ADDRESS)),
    }
}

pub fn save(list: &[Wanted]) -> bool {
    let first = list.iter().map(|w| w.address.trim()).find(|a| !a.is_empty()).unwrap_or("");
    save_text(ADDRESSES, &encode(list)) && save_text(ADDRESS, first)
}

/// Each place's last reading, when it came and the address it came from.
static LATEST: Mutex<[Option<(Reading, Instant, (String, u16))>; MOST]> = Mutex::new([const { None }; MOST]);

/// The last reading of place k, if it is recent and came from the address now in Settings. For the two seconds before
/// the place's thread sees a changed address, the old computer's reading is not taken for the new one's, so a notice
/// never names the old computer as silent at the new address.
pub fn latest(k: usize, address: &str) -> Option<Reading> {
    let wanted = parse(address)?;
    LATEST.lock().unwrap().get(k)?.as_ref().filter(|(_, at, from)| at.elapsed() < STALE && *from == wanted).map(|r| r.0.clone())
}

/// A longer piece of text, such as the list of addresses, or None if it has never been saved.
pub fn read_long_text(name: Name) -> Option<String> {
    let mut text = vec![0u16; 8192];
    let mut size = (text.len() * 2) as u32;
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, crate::key_here(OWN_KEY), name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as *mut _), Some(&mut size))
    };
    if read.is_err() {
        return None;
    }
    Some(String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1).min(text.len())]).to_string())
}

/// A piece of text saved under the program's own key, such as an address.
pub fn read_text(name: Name) -> String {
    let mut text = [0u16; 256];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, crate::key_here(OWN_KEY), name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as *mut _), Some(&mut size))
    };
    if read.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1).min(text.len())]).trim().to_string()
}

pub fn save_text(name: Name, text: &str) -> bool {
    #[cfg(test)]
    crate::trial::count();
    #[cfg(test)]
    if crate::trial::refused() {
        return false;
    }
    let wide: Vec<u16> = text.trim().encode_utf16().chain([0]).collect();
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, crate::key_here(OWN_KEY), name, REG_SZ.0, Some(wide.as_ptr() as *const _), (wide.len() * 2) as u32)
            .is_ok()
    }
}

/// The computers in the list that answer with something else than their readings, as the meters last found it, for Settings:
/// a line for each, its address as it is saved, then `|` and the status of its answer.
pub const REFUSALS: Name = name!("RemoteRefusals");
static REFUSED: Mutex<[Option<(String, u16)>; MOST]> = Mutex::new([const { None }; MOST]);

/// Notes what place k answers with in place of readings, or that it gives them.
fn refused(k: usize, what: Option<(&str, u16)>) {
    let mut all = REFUSED.lock().unwrap();
    let what = what.map(|(address, status)| (address.to_string(), status));
    if all[k] != what {
        all[k] = what;
        let lines: Vec<String> = all.iter().flatten().map(|(address, status)| format!("{address}|{status}")).collect();
        let _ = save_text(REFUSALS, &lines.join("\n"));
    }
}

/// How long a computer that refused may say nothing before that is no longer told of it.
const SILENT: Duration = Duration::from_secs(15);

/// Keeps what Settings says of place k in step with what the computer there says, and since when it says nothing.
fn note(k: usize, address: &str, got: &Got, heard: &mut Instant) {
    match got {
        Got::Nothing if heard.elapsed() < SILENT => return,
        Got::Nothing => refused(k, None),
        Got::Refused(status) => refused(k, Some((address, *status))),
        Got::Readings(_) => refused(k, None),
    }
    *heard = Instant::now();
}

/// What Settings says of the first computer in this list that gives no readings, if there is one.
pub fn refusal(listed: &[String]) -> Option<String> {
    let text = read_long_text(REFUSALS)?;
    let all: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once('|')).collect();
    let (address, status) = listed.iter().find_map(|a| all.iter().find(|(address, _)| !address.is_empty() && *address == a.trim()))?;
    if *status == "200" {
        return Some(crate::lang::fill("{0} answers, but with the page of another program. Type the address and port at which it shares its meters.", &[address]));
    }
    Some(crate::lang::fill("{0} answers, but not with its readings ({1}). Type the address and port at which it shares its meters.", &[address, status]))
}

/// Reads each other computer once a second while its address is saved, each on a thread of its own, so a computer
/// that does not answer does not hold up the others. A new address is taken up within seconds.
pub fn start() {
    let _ = save_text(REFUSALS, "");
    for k in 0..MOST {
        std::thread::spawn(move || {
            let mut checked = Instant::now() - Duration::from_secs(60);
            let mut address = None;
            let mut written = String::new();
            let mut learned = None;
            let mut place = Where::default();
            let mut answered = Instant::now();
            let mut heard = Instant::now();
            loop {
                if checked.elapsed() >= Duration::from_secs(2) {
                    let text = saved()[k].address.clone();
                    let now = parse(&text);
                    if now != address {
                        LATEST.lock().unwrap()[k] = None;
                        address = now;
                        learned = None;
                        (place, answered) = (Where::default(), Instant::now());
                        refused(k, None);
                    }
                    written = text;
                    checked = Instant::now();
                }
                let began = Instant::now();
                if let Some((host, port)) = &address {
                    let got = place.ask(host, *port, answered.elapsed());
                    note(k, &written, &got, &mut heard);
                    if let Got::Readings(reading) = got {
                        answered = Instant::now();
                        let (mac, early) = (reading.more.mac, reading.more.early());
                        LATEST.lock().unwrap()[k] = Some((reading, Instant::now(), (host.clone(), *port)));
                        // Once a minute is enough to keep the address that wakes it.
                        if learned.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(60)) {
                            learned = Some(Instant::now());
                            // Under the address it was read from, also when the list has just changed.
                            crate::wake::learn(&written, mac, early);
                        }
                    }
                }
                std::thread::sleep(EVERY.saturating_sub(began.elapsed()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_from_the_old_address_is_not_taken_for_the_new_one() {
        let k = MOST - 1;
        LATEST.lock().unwrap()[k] = Some((Reading { host: "old".into(), ..Default::default() }, Instant::now(), ("100.64.0.5".into(), 8770)));
        assert_eq!(latest(k, "100.64.0.5:8770").map(|r| r.host), Some("old".into()));
        assert!(latest(k, "100.64.0.9:8770").is_none());
        assert!(latest(k, "").is_none());
        LATEST.lock().unwrap()[k] = None;
    }

    /// The list keeps each computer's place and choice, reads what 0.2.0 saved, and is written back the same.
    #[test]
    fn the_list_of_computers_keeps_places_and_choices() {
        let list = decode("100.64.0.5:8770|graphs\n|small\nnas.local:8770|panel\nlaptop:8770|small");
        assert_eq!(list[0], Wanted { address: "100.64.0.5:8770".into(), show: Show::Graphs });
        assert_eq!(list[1], Wanted { address: "".into(), show: Show::Small });
        assert_eq!((list[2].show, list[3].show), (Show::Panel, Show::Small));
        assert_eq!(decode(&encode(&list)), list);
        // 0.2.0's one address, with no choice, is the first, with graphs.
        let old = decode("nas:8770");
        assert_eq!(old[0], Wanted { address: "nas:8770".into(), show: Show::Graphs });
        assert!(old[1..].iter().all(|w| w.address.is_empty()));
        // A fifth line is not kept, and a word it does not know means graphs.
        assert_eq!(decode("a:1\nb:1\nc:1\nd:1\ne:1").len(), MOST);
        assert_eq!(decode("a:1|bigger")[0].show, Show::Graphs);
        assert!(Show::ALL.iter().all(|(s, _)| Show::from_word(s.word()) == *s));
        assert_eq!((bits(0), gpu_bit(0), bits(3)), (0b1011 << 4, 1 << 6, 0b1011 << 16));
    }

    #[test]
    #[ignore = "reads a real computer's page; set REMOTE_ADDRESS"]
    fn live_fetch() {
        let (host, port) = parse(&std::env::var("REMOTE_ADDRESS").unwrap()).unwrap();
        match Where::default().ask(&host, port, Duration::ZERO) {
            Got::Nothing => panic!("no answer"),
            Got::Refused(status) => println!("no readings: {status}"),
            Got::Readings(reading) => println!("{reading:?}"),
        }
    }

    /// One that answers without readings is named in Settings with what it answers, until it gives them or is no longer
    /// in the list.
    #[test]
    fn one_that_gives_no_readings_is_named_in_settings() {
        let _own = crate::trial::Settings::new("refusals");
        let list = ["nas:8770".to_string(), String::new(), " desk.lan:80 ".into()];
        assert_eq!(refusal(&list), None);
        refused(MOST - 2, Some(("desk.lan:80", 404)));
        let said = refusal(&list).unwrap();
        assert!(said.contains("desk.lan:80") && said.contains("404"), "{said}");
        assert_eq!(refusal(&list[..2]), None, "another address is typed there");
        refused(MOST - 2, None);
        assert_eq!(refusal(&list), None);
        // Another program that says 200 to everything has a sentence of its own.
        let mut heard = Instant::now();
        note(MOST - 2, "desk.lan:80", &Got::Refused(200), &mut heard);
        let said = refusal(&list).unwrap();
        assert!(said.contains("desk.lan:80") && !said.contains("200"), "{said}");
        // It goes once the computer is silent, and not for one answer that is missing.
        note(MOST - 2, "desk.lan:80", &Got::Nothing, &mut heard);
        assert!(refusal(&list).is_some());
        heard = Instant::now().checked_sub(SILENT).unwrap();
        note(MOST - 2, "desk.lan:80", &Got::Nothing, &mut heard);
        assert_eq!(refusal(&list), None);
        note(MOST - 2, "desk.lan:80", &Got::Refused(404), &mut heard);
        note(MOST - 2, "desk.lan:80", &Got::Readings(Reading::default()), &mut heard);
        assert_eq!(refusal(&list), None);
    }
}
