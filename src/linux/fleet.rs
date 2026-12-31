//! The other computers that the person listed, on Linux: each is asked for its /now once a second, as the Windows meters
//! ask theirs (remote.rs), so that one computer that is always on can log, show and watch them all. Nothing is asked
//! until there is a list, and nothing is sent but the request.
//!
//! Each computer has a thread of its own, so one that hangs holds up neither the others nor the readings of this
//! computer, which only pick up what is there.

use crate::alert::owner;
use crate::log::Places;
use crate::now::{Got, Where, EVERY};
use crate::other::{parse, Reading, Seen, STALE};
use crate::warn::Heard;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const COMPUTERS: &str = "Computers";
const MAY_BE_OFF: &str = "ComputersMayBeOff";
const UNPLUGGED_OFF: &str = "ComputersUnpluggedOff";
/// How many computers can be listed: as many as the log has room for.
pub const MOST: usize = crate::pack::OTHERS;
/// One that has been silent for a minute is asked less often.
const SILENT: Duration = Duration::from_secs(60);
const EVERY_SILENT: Duration = Duration::from_secs(5);

/// A computer of the list.
#[derive(Clone, Debug, PartialEq)]
struct Listed {
    host: String,
    port: u16,
    /// Often asleep or switched off, so its silence is no news.
    may_be_off: bool,
    /// Nothing is sent when it is unplugged.
    unplugged_off: bool,
}

/// What a line of the settings says of the computers it names.
type Mark = fn(&mut Listed);

impl Listed {
    /// Its address as it is asked for, and what tells it from every other.
    fn address(&self) -> String {
        if self.host.contains(':') { format!("[{}]:{}", self.host, self.port) } else { format!("{}:{}", self.host, self.port) }
    }
}

/// The addresses in a line of the settings, and those that are none.
fn addresses(text: &str) -> Vec<Result<Listed, &str>> {
    let one = |t| parse(t).map(|(host, port)| Listed { host: host.to_ascii_lowercase(), port, may_be_off: false, unplugged_off: false }).ok_or(t);
    crate::watched::each(text).map(one).collect()
}

/// The computers in the list with what the other lines say of them, and in words what stands there and is not used. `own` is this computer's web page.
fn listed(computers: &str, may_be_off: &str, unplugged_off: &str, own: Option<SocketAddr>) -> (Vec<Listed>, Vec<String>) {
    let mut found: Vec<Listed> = Vec::new();
    let mut wrong = Vec::new();
    let no_address = |name: &str, text: &str| format!("{name}: {text} is not an address and a port, such as 100.64.0.5:8770, so it is left out.");
    for one in addresses(computers) {
        match one {
            Err(text) => wrong.push(no_address(COMPUTERS, text)),
            Ok(one) if own.is_some_and(|o| o.port() == one.port && one.host.parse() == Ok(o.ip())) => {
                wrong.push(format!("{COMPUTERS}: {} is this computer's own web page, so it is left out.", one.address()));
            }
            Ok(one) if found.contains(&one) => wrong.push(format!("{COMPUTERS}: {} is there twice, so it is read once.", one.address())),
            Ok(one) if found.len() >= MOST => wrong.push(format!("{COMPUTERS}: at most {MOST} computers are read, so {} is left out.", one.address())),
            Ok(one) => found.push(one),
        }
    }
    let lines: [(&str, &str, Mark); 2] = [(MAY_BE_OFF, may_be_off, |f| f.may_be_off = true), (UNPLUGGED_OFF, unplugged_off, |f| f.unplugged_off = true)];
    for (name, text, mark) in lines {
        for one in addresses(text) {
            match one {
                Err(text) => wrong.push(no_address(name, text)),
                Ok(one) => match found.iter_mut().find(|f| f.host == one.host && f.port == one.port) {
                    Some(f) => mark(f),
                    None => wrong.push(format!("{name}: {} is not under {COMPUTERS}, so nothing is read from it. Please add it there too, or take it out here.", one.address())),
                },
            }
        }
    }
    (found, wrong)
}

/// The last answer of a computer, and when it came.
type Latest = Mutex<Option<(Reading, Instant)>>;

struct One {
    listed: Listed,
    /// Its thread ends once this is gone.
    latest: Arc<Latest>,
    /// The name it gave last, also before this program started.
    name: Option<String>,
}

/// The names that computers had last, by their marks (alert.rs, owner). The diary beside the log has the two together for
/// each day on which one answered. What is more than a year old is in no graph.
fn last_names(places: &Places, marks: &[u64]) -> HashMap<u64, String> {
    use crate::diary::What;
    let mut found = HashMap::new();
    let mut files = crate::log::diaries(places);
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, file) in files.into_iter().take(366) {
        if marks.iter().all(|m| found.contains_key(m)) {
            break;
        }
        let mut of_day = HashMap::new();
        for line in crate::diary::parse(&std::fs::read(file).unwrap_or_default()) {
            let Some(mark) = line.figure("id").map(|id| id as u64).filter(|id| marks.contains(id)) else { continue };
            match line.what {
                What::Up | What::Started => of_day.insert(mark, line.who),
                What::Named => of_day.insert(mark, line.about),
                _ => None,
            };
        }
        for (mark, name) in of_day {
            // The second of one name has its place behind it there.
            let place = name.rsplit_once(" (").filter(|(_, n)| n.strip_suffix(')').is_some_and(|n| n.parse::<u8>().is_ok()));
            found.entry(mark).or_insert(place.map_or(name.as_str(), |p| p.0).to_string());
        }
    }
    found
}

/// The computers in the settings, in their order.
#[derive(Default)]
pub struct Fleet {
    all: Vec<One>,
    heard: Heard,
    /// What was last said to be wrong in the settings.
    told: Vec<String>,
    /// Where the log is, which knows the names from before.
    places: Option<Places>,
}

impl Fleet {
    pub fn new() -> Fleet {
        let mut fleet = Fleet { places: crate::log::places(), ..Default::default() };
        fleet.reload();
        fleet
    }

    /// Reads the settings again. A computer that stays in the list goes on as it was, wherever it stands now.
    pub fn reload(&mut self) {
        let text = |name| super::setting(name).unwrap_or_default();
        let (list, wrong) = listed(&text(COMPUTERS), &text(MAY_BE_OFF), &text(UNPLUGGED_OFF), super::web::address());
        for new in wrong.iter().filter(|w| !self.told.contains(w)) {
            eprintln!("{new}");
        }
        self.told = wrong;
        self.take(list);
    }

    fn take(&mut self, list: Vec<Listed>) {
        let mut before = std::mem::take(&mut self.all);
        let marks: Vec<u64> = list.iter().map(Listed::address).filter(|a| !before.iter().any(|b| b.listed.address() == *a)).map(|a| owner(&a)).collect();
        let mut names = self.places.as_ref().filter(|_| !marks.is_empty()).map(|p| last_names(p, &marks)).unwrap_or_default();
        for listed in list {
            if let Some(at) = before.iter().position(|b| b.listed.address() == listed.address()) {
                self.all.push(One { listed, ..before.swap_remove(at) });
                continue;
            }
            let latest = Arc::new(Latest::default());
            let (listed_there, for_it) = (listed.clone(), Arc::downgrade(&latest));
            // A computer without room for one more thread asks it at the next reading of the settings.
            match std::thread::Builder::new().stack_size(512 * 1024).spawn(move || ask(&listed_there, &for_it)) {
                Ok(_) => self.all.push(One { name: names.remove(&owner(&listed.address())), listed, latest }),
                Err(why) => eprintln!("{COMPUTERS}: {} cannot be read yet ({why}).", listed.address()),
            }
        }
    }

    /// Lets go of what was read: this computer slept or its clock was set, so it is not from now.
    pub fn forget(&self) {
        for one in &self.all {
            *one.latest.lock().unwrap() = None;
        }
    }

    /// Each computer as it is now. Called once a second, with the seconds since the program started.
    pub fn look(&mut self, clock: u64) -> Vec<Seen> {
        let now: Vec<Option<Reading>> =
            self.all.iter().map(|o| o.latest.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() < STALE).map(|r| r.0.clone())).collect();
        self.seen(clock, now)
    }

    fn seen(&mut self, clock: u64, now: Vec<Option<Reading>>) -> Vec<Seen> {
        for (one, reading) in self.all.iter_mut().zip(&now) {
            if let Some(r) = reading {
                one.name = Some(r.host.clone());
            }
        }
        let asked: Vec<_> = self.all.iter().zip(&now).map(|(o, r)| (Some(o.listed.address()), r.as_ref().map(|r| r.more.battery))).collect();
        let quiet = self.heard.look(clock, &asked);
        let twice = |name: &String| self.all.iter().filter(|o| o.name.as_ref() == Some(name)).count() > 1;
        self.all
            .iter()
            .zip(now)
            .zip(quiet)
            .enumerate()
            .map(|(k, ((one, reading), quiet))| Seen {
                address: one.listed.address(),
                // Two of one name are told apart as in the report, by their places.
                name: match &one.name {
                    Some(name) if twice(name) => format!("{name} ({})", k + 1),
                    Some(name) => name.clone(),
                    None => one.listed.address(),
                },
                host: one.name.clone(),
                reading,
                quiet,
                may_be_off: one.listed.may_be_off,
                unplugged_off: one.listed.unplugged_off,
            })
            .collect()
    }
}

/// What the journal is told, once, of a computer that answers with something else than its readings.
fn refusal(told: &mut bool, listed: &Listed, status: u16) -> Option<String> {
    let new = !std::mem::replace(told, true);
    let how = if status == 200 { "answers, but with another program's page and not".into() } else { format!("answers with {status} and not") };
    new.then(|| format!("{COMPUTERS}: {} {how} with its readings. List the address and port at which it shares its meters.", listed.address()))
}

/// Asks one computer for as long as it is listed.
fn ask(listed: &Listed, latest: &Weak<Latest>) {
    let mut place = Where::default();
    let mut refused = false;
    let mut answered = Instant::now();
    while latest.strong_count() > 0 {
        let began = Instant::now();
        match place.ask(&listed.host, listed.port, answered.elapsed()) {
            Got::Nothing => {}
            Got::Refused(status) => {
                if let Some(why) = refusal(&mut refused, listed, status) {
                    eprintln!("{why}");
                }
            }
            Got::Readings(reading) => {
                answered = Instant::now();
                let Some(latest) = latest.upgrade() else { return };
                *latest.lock().unwrap() = Some((reading, answered));
            }
        }
        let every = if answered.elapsed() >= SILENT { EVERY_SILENT } else { EVERY };
        std::thread::sleep(every.saturating_sub(began.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::warn::Quiet;
    use crate::now::tests::{stand_in, until, whole};
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::atomic::Ordering;

    const FIRST: &str = "100.64.0.7:8770";

    fn names(list: &[Listed]) -> Vec<String> {
        list.iter().map(Listed::address).collect()
    }

    #[test]
    fn the_list_is_read_and_what_is_wrong_in_it_is_told() {
        let own = "100.64.0.5:8770".parse().ok();
        let (list, wrong) = listed(" 100.64.0.7:8770, http://Desk.example:8770/ ,[FD7A::1]:80", "desk.example:8770", "", own);
        assert_eq!((names(&list), wrong.len()), (vec![FIRST.into(), "desk.example:8770".into(), "[fd7a::1]:80".into()], 0));
        assert_eq!(list.iter().map(|l| l.may_be_off).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(listed("", "", "", own), (vec![], vec![]));
        // The rest of the list holds.
        let (list, wrong) = listed("nas.local, 100.64.0.5:8770, 100.64.0.7:8770, 100.64.0.7:8770, https://x:443", "100.64.0.9:1, y", "", own);
        assert_eq!(names(&list), [FIRST]);
        let said = ["nas.local is not an address", "100.64.0.5:8770 is this computer's own", "100.64.0.7:8770 is there twice", "https://x:443 is not", "100.64.0.9:1 is not under Computers", "ComputersMayBeOff: y is not an address"];
        assert_eq!(wrong.len(), said.len(), "{wrong:?}");
        assert!(wrong.iter().zip(said).all(|(w, s)| w.contains(s)), "{wrong:?}");
        let many: Vec<String> = (1..=18).map(|i| format!("100.64.1.{i}:8770")).collect();
        let (list, wrong) = listed(&many.join(","), "", "", None);
        assert_eq!((list.len(), wrong.len()), (16, 2));
        assert!(wrong[0].contains("at most 16 computers are read, so 100.64.1.17:8770"), "{wrong:?}");
    }

    /// The line for the unplugged ones is read and complained of as the one before it, each by
    /// its own name, and what it says reaches the phone at the next reading of the settings, without a start.
    #[test]
    fn the_unplugged_line_is_read_like_the_other() {
        let (list, wrong) = listed("100.64.0.7:8770, Desk.example:8770", "100.64.0.7:8770", "http://desk.EXAMPLE:8770/", None);
        assert_eq!(list.iter().map(|l| (l.may_be_off, l.unplugged_off)).collect::<Vec<_>>(), [(true, false), (false, true)]);
        assert!(wrong.is_empty(), "{wrong:?}");
        let (list, wrong) = listed(FIRST, "", "tablet, 100.64.0.9:8770, 100.64.0.7:8770", None);
        assert!(list[0].unplugged_off && !list[0].may_be_off, "the rest of the line holds");
        assert_eq!(wrong, [
            "ComputersUnpluggedOff: tablet is not an address and a port, such as 100.64.0.5:8770, so it is left out.",
            "ComputersUnpluggedOff: 100.64.0.9:8770 is not under Computers, so nothing is read from it. Please add it there too, or take it out here.",
        ]);
        let mut fleet = Fleet::default();
        let mut now = |unplugged_off: &str| {
            fleet.take(listed("127.0.0.1:9", "", unplugged_off, None).0);
            fleet.look(1)[0].unplugged_off
        };
        assert_eq!([now(""), now("127.0.0.1:9"), now("")], [false, true, false]);
    }

    fn to(at: SocketAddr) -> Listed {
        Listed { host: at.ip().to_string(), port: at.port(), may_be_off: false, unplugged_off: false }
    }

    /// One that answers, one that hangs and one where nothing listens: the first is read each second all the same, and
    /// looking never waits. One taken off the list is not asked again.
    #[test]
    fn one_that_hangs_holds_up_nobody() {
        let (good, calls, _) = stand_in(|n, s| {
            let _ = s.write_all(whole(&format!(r#"{{"host":"desk","cpu":{n}}}"#)).as_bytes());
        });
        let (stuck, stuck_calls, _) = stand_in(|_, _| std::thread::sleep(Duration::from_secs(60)));
        let nobody = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let mut fleet = Fleet::default();
        fleet.take(vec![to(stuck), to(nobody), to(good)]);
        let began = Instant::now();
        until("four answers", || calls.load(Ordering::SeqCst) >= 4);
        assert!(began.elapsed() < Duration::from_secs(6), "{:?}", began.elapsed());
        let look = Instant::now();
        let seen = fleet.look(4);
        assert!(look.elapsed() < Duration::from_millis(200), "{:?}", look.elapsed());
        assert_eq!(seen.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), [stuck.to_string(), nobody.to_string(), "desk".into()]);
        assert_eq!(seen.iter().map(|s| s.reading.is_some()).collect::<Vec<_>>(), [false, false, true]);
        assert!(stuck_calls.load(Ordering::SeqCst) >= 1);
        // In another place it goes on without a break.
        fleet.take(vec![to(good), to(nobody)]);
        assert!(fleet.look(5)[0].reading.is_some());
        fleet.forget();
        assert!(fleet.look(6)[0].reading.is_none(), "what was read before a sleep is let go");
        until("read again", || fleet.look(7)[0].reading.is_some());
        fleet.take(vec![to(nobody)]);
        std::thread::sleep(Duration::from_millis(1500));
        let left = calls.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!(calls.load(Ordering::SeqCst), left, "still asked after it left the list");
    }

    /// A reading of a few seconds ago still stands, since one answer can come late. An older one is not shown as if it were now.
    #[test]
    fn an_old_reading_is_let_go() {
        let read = |seconds| {
            let latest = Mutex::new(Some((Reading { host: "desk".into(), ..Default::default() }, Instant::now() - Duration::from_secs(seconds))));
            let one = One { listed: to("127.0.0.1:1".parse().unwrap()), latest: Arc::new(latest), name: None };
            Fleet { all: vec![one], ..Default::default() }.look(9)[0].reading.is_some()
        };
        assert_eq!([0, 3, 6, 60].map(read), [true, true, false, false]);
    }

    /// The same: one that refuses all the same is told in the journal, once and not every second.
    #[test]
    fn a_computer_that_refuses_is_told_once() {
        let desk = Listed { host: "desk.lan".into(), port: 8770, may_be_off: false, unplugged_off: false };
        let mut told = false;
        let said = refusal(&mut told, &desk, 421).unwrap();
        assert!(said.starts_with("Computers: desk.lan:8770 answers with 421 and not with its readings."), "{said}");
        // Another program that says 200 to everything.
        let said = refusal(&mut false, &desk, 200).unwrap();
        assert!(said.starts_with("Computers: desk.lan:8770 answers, but with another program's page") && !said.contains("200"), "{said}");
        assert_eq!((refusal(&mut told, &desk, 421), refusal(&mut told, &desk, 404)), (None, None));
    }

    /// A computer that is off when the program starts keeps the name it gave before, by its address and not
    /// by its place in the list, so the page finds its past.
    #[test]
    fn a_computer_that_is_off_keeps_its_name() {
        use crate::diary::{Kind, Line, What};
        let folder = crate::diary::tests::place("fleet");
        let [desk, attic, pi, new] = ["127.0.0.1:1", "127.0.0.1:2", "127.0.0.1:3", "127.0.0.1:4"];
        let line = |at: i64, what, who: &str, about: &str, address: &str| Line::new(at, what, Kind::Computer, who, about).with("id", owner(address) as i64);
        let day = 20_800;
        let at = day * 86_400 + 100;
        let days = [
            (day, vec![line(at, What::Up, "attic", "", attic), line(at, What::Up, "old", "", desk)]),
            (day + 1, vec![line(at + 86_400, What::Up, "desktop", "", desk), line(at + 86_400, What::Started, "pi (3)", "", pi), line(at + 86_500, What::Named, "desktop", "desk", desk)]),
        ];
        for (day, lines) in &days {
            crate::diary::add(&folder, *day, lines).unwrap();
        }
        let listed = |address: &str| {
            let (host, port) = parse(address).unwrap();
            Listed { host, port, may_be_off: false, unplugged_off: false }
        };
        let mut fleet = Fleet { places: Some(Places::only(folder.clone())), ..Default::default() };
        fleet.take(vec![listed(pi), listed(new), listed(desk)]);
        let names = |seen: Vec<Seen>| seen.into_iter().map(|s| (s.name, s.host)).collect::<Vec<_>>();
        let known = |name: &str| (name.to_string(), Some(name.to_string()));
        assert_eq!(names(fleet.look(0)), [known("pi"), (new.into(), None), known("desk")]);
        assert!(fleet.look(1).iter().all(|s| s.quiet.is_none() && s.reading.is_none()), "none of them has answered since the start");
        // One that is added later, too.
        fleet.take(vec![listed(attic), listed(pi)]);
        assert_eq!(names(fleet.look(2)), [known("attic"), known("pi")]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Names, and since when one is silent. Two of one name are told apart, and one that never answered is not silent.
    #[test]
    fn the_computers_are_named_and_their_silence_is_counted() {
        let one = |address: &str| {
            let (host, port) = parse(address).unwrap();
            One { listed: Listed { host, port, may_be_off: false, unplugged_off: false }, latest: Default::default(), name: None }
        };
        let mut fleet = Fleet { all: vec![one("100.64.0.7:1"), one("100.64.0.8:1"), one("100.64.0.9:1")], ..Default::default() };
        let from = |host: &str| Some(Reading { host: host.into(), ..Default::default() });
        let mut look = |at, now: Vec<Option<Reading>>| -> Vec<(String, Option<Quiet>)> { fleet.seen(at, now).into_iter().map(|s| (s.name, s.quiet)).collect() };
        assert_eq!(look(0, vec![from("pi"), None, from("desk")]), [("pi".into(), None), ("100.64.0.8:1".into(), None), ("desk".into(), None)]);
        let quiet = |seconds| Some(Quiet { seconds, charge: None });
        assert_eq!(look(60, vec![None, from("pi"), from("desk")]), [("pi (1)".into(), quiet(60)), ("pi (2)".into(), None), ("desk".into(), None)]);
    }
}
