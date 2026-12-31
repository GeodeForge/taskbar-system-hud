//! Answers the other computers before anybody signs in, and after the meters are closed: a small Windows service of its
//! own, off until a person asks for it in the meters' menu and Windows approves. It gives the same readings as the meters do
//! while they share (share.rs), at one address, and takes nothing else in. While the meters run they have the port (turn.rs),
//! and the service reads nothing.
//!
//! It runs as LOCAL SERVICE with next to no rights, from its own copy of the program in Program Files. What it needs to know
//! stands in its own command line, which only an administrator can change. It reads no person's settings and no file, and it
//! saves nothing.

use crate::aside::Aside;
use crate::helper::{self, Handle};
use crate::lang::{fill, safe_question, tr};
use crate::own::Image;
use crate::place::{Modules, CPU, GPU};
use crate::share::Now;
use crate::turn::{self, Port};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, BSTR, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WindowsFirewall::*;
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{LookupAccountSidW, SidTypeUser, PSID, SID_NAME_USE};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Services::*;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_YESNO, SW_SHOWNORMAL};

const ADD: &str = "--add-before-sign-in";
const REMOVE: &str = "--remove-before-sign-in";
/// The service's command line: this word, the address, what is switched off, who added it and the version. The order and the
/// meaning are a promise for every 1.x version, since newer meters read what an older one wrote.
const SERVE: &str = "--before-sign-in";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const SERVICE: PCWSTR = w!("TaskbarSystemHudBeforeSignIn");
const TITLE: PCWSTR = w!("Taskbar System HUD before sign-in");
const FILE: &str = "taskbar-system-hud-before-sign-in.exe";
/// The firewall rule is found again by this name, so an earlier version's has to be called the same.
const RULE: &str = "Taskbar System HUD before sign-in";

/// How soon the service sees that the meters want the port or have gone, and how often it tries an address that is not there
/// yet, such as a VPN's.
const PACE: crate::serve::Pace = crate::serve::Pace { look: LOOK, quick: Duration::ZERO, again: Duration::from_secs(5) };
const LOOK: Duration = Duration::from_millis(250);
const SECOND: Duration = Duration::from_secs(1);

/// Windows' own number for a service whose rights to write are cut down to what is given to the service itself. The library
/// knows only the other kinds.
const SERVICE_SID_TYPE_RESTRICTED: u32 = 3;

/// Both services at once, this one and the temperature's, so that Windows asks for approval once.
const REMOVE_BOTH: &str = "--remove-both-services";
/// Asked of the installed program by its own installer, where the service is from an earlier version.
pub const RENEW: &str = "--renew-before-sign-in";

// The lines of the meters' menu. The question that each leads to has its English with it (lang::SAFETY).
const LINE: &str = texts!("Share at {0} even while nobody is signed in (Windows asks for approval)");
const OLDER: &str = texts!("Share at {0} even while nobody is signed in (older version: choose this line to remove it, and add it again)");
/// The person shows less now than when the service was added, and it still goes by that time.
const MORE: &str = texts!("Share at {0} even while nobody is signed in (shares more than you show now: choose this line to remove it, and add it again)");
const OLDER_MORE: &str = texts!("Share at {0} even while nobody is signed in (older version, and shares more than you show now: choose this line to remove it, and add it again)");
const ELSEWHERE: &str = texts!("A service still shares this computer's readings at {0} (choose this line to remove it)");
const ELSEWHERE_OLDER: &str = texts!("An older service still shares this computer's readings at {0} (choose this line to remove it)");
/// In the Store's copy, which cannot remove it.
const IN_STORE: &str = texts!("A service from the download shares this computer's readings at {0} (choose this line to read how to remove it)");
const LEFT: &str = texts!("Remove what is left of the service for the time when nobody is signed in (Windows asks for approval)");
const ASK_ADD: &str = texts!("Share these meters even while nobody is signed in? There is no password: anybody who can reach {0} can read them \
    at any hour.\n\n\
    Yes: a small Windows service is added to this computer. A service is a program that runs in the background. After \
    a restart, and whenever these meters are closed, this one shares the main readings at {0}. It shares the meters \
    and the temperatures that you show now. If you later hide one of them, the service goes on sharing it until you \
    remove the service and add it again. It does not share the power used, waiting updates, the health of the disks, \
    the wear of the battery, the top speed or what you have watched. Windows will ask for your approval once.\n\n\
    No: nothing is added.");
const ASK_REMOVE: &str = texts!("Remove the service that shares these meters while nobody is signed in?\n\n\
    Yes: the service, its program file and its firewall rule are removed. Windows will ask for your approval. After \
    that, your other computers get no readings from this one while nobody is signed in.\n\n\
    No: the service stays as it is.");
const ASK_MOVE: &str = texts!("The service that shares these meters while nobody is signed in still uses {0}. Do you want to move it to {1}?\n\n\
    Yes: it shares them only at {1}. Windows will ask for your approval.\n\n\
    No: the service stays at {0}. It then shares them there at any hour, also while you are signed in. You can remove \
    it in the meters' menu.");
/// The same, where this computer has not got the new address now.
const ASK_MOVE_AWAY: &str = texts!("The service that shares these meters while nobody is signed in still uses {0}. This computer does not have the \
    address {2} at the moment. Do you want to move the service to {1} anyway?\n\n\
    Yes: it stops sharing them at {0}. It shares them at {1} once this computer has that address, for example after a \
    VPN connects. Windows will ask for your approval.\n\n\
    No: the service stays at {0}. It then shares them there at any hour, also while you are signed in. You can remove \
    it in the meters' menu.");
const ASK_STOP: &str = texts!("You have stopped sharing these meters with other computers. But the service that you added for the time when \
    nobody is signed in still shares them at {0}. It runs in the background, apart from the meters. Do you want to \
    remove that service too?\n\n\
    Yes: the service, its program file and its firewall rule are removed, and nothing is shared any more. Windows \
    will ask for your approval.\n\n\
    No: the service stays. It then shares them at {0} at any hour, also while you are signed in. You can remove it \
    later in the meters' menu.");
const ASK_RENEW: &str = texts!("The service that shares these meters while nobody is signed in is still version {0}. Do you want to update it to \
    version {1}?\n\n\
    Yes: it is updated and goes on sharing at {2}. Windows will ask for your approval.\n\n\
    No: version {0} stays and goes on sharing. The meters' menu says that it is older. To update it later:\n\
    1. Remove it there.\n\
    2. Add it again.");
const ADDED: &str = texts!("The service is added. It answers at {0} whenever nobody is signed in or these meters are closed.\n\n\
    To remove it, choose the same line in the menu again.");
const CHANGED: &str = texts!("The service now answers at {0} whenever nobody is signed in or these meters are closed.");
const LATER: &str = texts!("The service is changed, but this computer does not have the address {0} at the moment. Once it does, the service answers there whenever nobody is signed in or these meters are closed.");
const REFUSED: &str = texts!("The service stays as it was, because the approval was not given. It still shares these meters at {0}. It now does so at any hour, also while you are signed in. You can remove it in the meters' menu.");
const REMOVED: &str = texts!("The service, its program file and its firewall rule are removed.");
/// Asked by the uninstaller, after the person or Windows did not let it be removed, or it could not be.
pub const STAYS: &str = texts!("The service that shares these meters while nobody is signed in was not removed. Do you want to remove the meters without it?\n\n\
    Yes: the meters are removed and the service stays. It goes on sharing this computer's readings with anybody who can reach its address.\n\n\
    No: nothing more is removed, and you can try again.");
/// The same for this service and the temperature's together.
pub const BOTH_STAY: &str = texts!("Two services were not removed: the CPU temperature service, and the service that shares these meters while nobody \
    is signed in. Do you want to remove the meters without them?\n\n\
    Yes: the meters are removed and both services stay. The CPU temperature service serves everyone who uses this \
    computer. The other one goes on sharing this computer's readings with anybody who can reach its address.\n\n\
    No: nothing is removed, and you can try again.");
/// The same where the service is gone and something of it is not.
pub const REST_STAYS: &str = texts!("The service that shared these meters while nobody is signed in is removed, so it no longer shares anything. Its \
    program file is still on this computer, and perhaps its firewall rule too. These two parts share nothing. Do you \
    want to remove the meters anyway?\n\n\
    Yes: the meters are removed and these parts stay. How to remove them by hand is at \
    github.com/GeodeForge/taskbar-system-hud, under \"While nobody is signed in\".\n\n\
    No: nothing more is removed, and you can try again.");
/// Said by the uninstaller where the service is not this person's.
pub const ANOTHERS: &str = texts!("A service stays on this computer when your meters are removed. Another person who uses this computer added it. It \
    shares this computer's readings at {0}, even while nobody is signed in. That person can remove it in the menu of their \
    meters. An administrator can remove it by hand. How to do that is at github.com/GeodeForge/taskbar-system-hud, \
    under \"While nobody is signed in\".");
/// Windows' firewall service does not run, so that a rule can be neither made nor taken away; {0} is what Windows calls it.
const NO_FIREWALL: &str = texts!("Nothing was changed, because the Windows service \"{0}\" is not running. The service that shares your meters \
    needs a rule in Windows' firewall, and Windows cannot make that rule now.\n\n\
    1. Restart Windows.\n\
    2. Try again.\n\n\
    If that does not help, \"{0}\" may be disabled on this computer. An administrator then has to enable it first.");
const RULE_LEFT: &str = texts!("The service is removed and no longer shares anything. Its firewall rule and its program file are still on this \
    computer, because the Windows service \"{0}\" is not running.\n\n\
    1. Restart Windows.\n\
    2. Right-click the meters.\n\
    3. Choose the line that begins with \"Remove what is left of the service\".\n\n\
    If that does not help, \"{0}\" may be disabled on this computer. An administrator then has to enable it first.");
const NOT_ADDED: &str = texts!("The service could not be added, and nothing of it is left on this computer.");
const NOT_REMOVED: &str = texts!("The service could not be removed completely.\n\n1. Restart Windows.\n2. Right-click the meters.\n3. Choose the line about this service.");

/// What the service was added with.
#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    pub address: SocketAddr,
    pub off: Off,
    /// The account number of the person whose meters may take the port.
    person: String,
    pub version: String,
}

/// What the person had switched off in the meters, a bit each: the four meters in their order, then the temperatures.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Off(u8);

impl Off {
    const HEAT: u8 = 1 << 4;
    const ALL: u8 = 0b1_1111;

    pub fn of(meters: Modules, heat: bool) -> Off {
        Off(!meters.0 as u8 & Modules::ALL.0 as u8 | if heat { 0 } else { Off::HEAT })
    }

    /// As the person's settings have it, for a window that runs apart from the meters.
    fn saved() -> Off {
        let read = |name| crate::read_number(crate::OWN_KEY, name);
        Off::of(Modules::from_saved(read(crate::MODULES_NAME)), crate::heat::Unit::from_saved(read(crate::HEAT_NAME)) != crate::heat::Unit::Off)
    }

    /// What either of the two keeps back. A service that is moved or updated goes on keeping back what it kept back before, also
    /// where the person has shown it again since: they are not asked about that.
    fn and(self, other: Off) -> Off {
        Off(self.0 | other.0)
    }

    fn meters(self) -> Modules {
        Modules(!self.0 as u128 & Modules::ALL.0)
    }

    fn unit(self) -> crate::heat::Unit {
        if self.0 & Off::HEAT == 0 { crate::heat::Unit::Celsius } else { crate::heat::Unit::Off }
    }
}

impl Added {
    fn words(&self) -> String {
        format!("{} {} {} {}", self.address, self.off.0, self.person, self.version)
    }

    /// Every part is checked again here, since the words may have come from any program that the person runs.
    fn read<'a>(words: impl IntoIterator<Item = &'a str>) -> Option<Added> {
        let mut words = words.into_iter();
        let mut next = || words.next();
        let address = crate::share::parse(next()?).filter(|a| usable(a.ip()))?;
        let off = Off(next()?.parse().ok().filter(|n| *n <= Off::ALL)?);
        let person = person(next()?)?;
        let version = next().filter(|v| v.len() <= 16 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.') && !v.is_empty())?.to_string();
        next().is_none().then_some(Added { address, off, person, version })
    }

    /// From the whole command line, as Windows keeps it.
    fn from_command(command: &str) -> Option<Added> {
        let mut words = command.strip_prefix('"')?.split_once('"')?.1.split_whitespace();
        (words.next()? == SERVE).then_some(())?;
        Added::read(words)
    }
}

/// Whether another computer can be answered at it.
fn usable(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast()
}

/// An account number as Windows writes it, if it is a person's: of this computer, of a company's network or of Microsoft's.
/// Never a group such as Everyone, which would let all of them take the port. Some groups have a number like a person's; the
/// approved copy asks Windows about those (`is_group`).
fn person(text: &str) -> Option<String> {
    let written = unsafe {
        let mut sid = PSID::default();
        ConvertStringSidToSidW(&HSTRING::from(text), &mut sid).ok()?;
        let written = crate::own::written(sid);
        let _ = LocalFree(Some(HLOCAL(sid.0)));
        written?
    };
    (written == text && ["S-1-5-21-", "S-1-12-1-"].iter().any(|kind| written.starts_with(kind))).then_some(written)
}

/// Whether Windows knows this number as anything but a person's: a group such as all accounts of this computer, or the computer
/// itself. One that it does not know now, as a company's may be while its network is away, is left to pass.
fn is_group(text: &str) -> bool {
    unsafe {
        let mut sid = PSID::default();
        if ConvertStringSidToSidW(&HSTRING::from(text), &mut sid).is_err() {
            return false;
        }
        let (mut name, mut domain, mut kind) = ([0u16; 300], [0u16; 300], SID_NAME_USE::default());
        let (mut long, mut wide) = (name.len() as u32, domain.len() as u32);
        let found = LookupAccountSidW(None, sid, Some(PWSTR(name.as_mut_ptr())), &mut long, Some(PWSTR(domain.as_mut_ptr())), &mut wide, &mut kind).is_ok();
        let _ = LocalFree(Some(HLOCAL(sid.0)));
        found && kind != SidTypeUser
    }
}

pub fn run_if_asked() -> bool {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let rest = || Added::read(words[1..].iter().map(String::as_str));
    match words.first().map(String::as_str) {
        Some(ADD) => {
            say_why(rest().filter(|wanted| !is_group(&wanted.person)).ok_or(NOT_ADDED).and_then(|wanted| add(&wanted)));
        }
        Some(REMOVE) => say_why(remove()),
        Some(REMOVE_BOTH) => {
            helper::remove_or_say();
            say_why(remove());
        }
        Some(RENEW) => renew(),
        Some(SERVE) => helper::dispatch(SERVICE, service_main),
        _ => return false,
    }
    true
}

fn say_why(done: Result<(), &'static str>) {
    if let Err(why) = done {
        helper::say(&fill(why, &[&firewall_name()]));
    }
}

// What the meters ask and show.

/// What the service on this computer was added with, if there is one. Any account may read it.
pub fn there() -> Option<Added> {
    #[cfg(test)]
    if let Some(given) = stand_in::there() {
        return given;
    }
    let manager = helper::manager(SC_MANAGER_CONNECT)?;
    let service = helper::open(&manager, SERVICE, SERVICE_QUERY_CONFIG)?;
    let mut size = 0;
    unsafe {
        let _ = QueryServiceConfigW(service.0, None, 0, &mut size);
        // Room for the texts that the answer points to, in whole pieces of eight bytes as it wants them.
        let mut room = vec![0u64; (size as usize).div_ceil(8)];
        let into = room.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        QueryServiceConfigW(service.0, Some(into), size, &mut size).ok()?;
        Added::from_command(&(*into).lpBinaryPathName.to_string().ok()?)
    }
}

/// The address the service answers at.
pub fn address() -> Option<SocketAddr> {
    there().map(|a| a.address)
}

/// Whether the service or anything of it is here, also after adding or removing it was broken off. Its file is the first
/// thing made and the last thing taken away.
pub fn trace() -> bool {
    #[cfg(test)]
    if let Some(given) = stand_in::there() {
        return given.is_some() || stand_in::rest();
    }
    helper::is_there(SERVICE) || path().is_some_and(|p| p.exists())
}

/// Whose the service on this computer is, for the uninstaller, which leaves another person's alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whose {
    Own,
    Another(SocketAddr),
    /// The service is gone, and something of it is still here.
    Rest,
}

pub fn whose() -> Option<Whose> {
    let Some(added) = there() else {
        // One whose words cannot be read is still a service.
        let runs = !cfg!(test) && helper::is_there(SERVICE);
        return trace().then_some(if runs { Whose::Own } else { Whose::Rest });
    };
    Some(if crate::own::me().is_none_or(|me| me == added.person) { Whose::Own } else { Whose::Another(added.address) })
}

/// The line for the meters' menu and whether it is ticked: while there is a service, or where these meters share.
pub fn line(sharing: Option<SocketAddr>) -> Option<(String, bool)> {
    let there = there();
    if crate::store::packaged() {
        return line_in_store(there.as_ref());
    }
    let left = there.is_none() && trace();
    let more = there.as_ref().is_some_and(|a| shares_more(a, crate::own::me().as_deref(), Off::saved()));
    line_for(there.as_ref(), left, sharing, crate::share::parse(&crate::share::saved()), more)
}

/// The Store's copy cannot add a service or remove it, but it says so where one of the download answers.
fn line_in_store(added: Option<&Added>) -> Option<(String, bool)> {
    added.map(|a| (fill(IN_STORE, &[&a.address]), true))
}

/// Whether the service still shares something that the person who added it does not show any more.
fn shares_more(added: &Added, me: Option<&str>, now: Off) -> bool {
    me == Some(&added.person) && now.0 & !added.off.0 != 0
}

/// The service gives way to the meters only at the address that the settings hold. At another one it answers all the time,
/// so the line says so, above all where the person has emptied the box and may take it that nothing is shared.
fn line_for(added: Option<&Added>, left: bool, sharing: Option<SocketAddr>, wanted: Option<SocketAddr>, more: bool) -> Option<(String, bool)> {
    if let Some(added) = added {
        let text = match (wanted == Some(added.address), older(&added.version), more) {
            (true, false, false) => LINE,
            (true, true, false) => OLDER,
            (true, false, true) => MORE,
            (true, true, true) => OLDER_MORE,
            (false, false, _) => ELSEWHERE,
            (false, true, _) => ELSEWHERE_OLDER,
        };
        return Some((fill(text, &[&added.address]), true));
    }
    if left {
        return Some((tr(LEFT).into(), true));
    }
    sharing.filter(|a| usable(a.ip())).map(|a| (fill(LINE, &[&a]), false))
}

/// Whether the service was added by an earlier version than this one.
fn older(version: &str) -> bool {
    crate::news::number(version) < crate::news::number(VERSION)
}

/// The line was chosen: one question, and then Windows' own. In the Store's copy a page opens that says how to remove it.
pub fn chosen(sharing: Option<SocketAddr>, off: Off) {
    if crate::store::packaged() {
        const HELP: PCWSTR = w!("https://github.com/GeodeForge/taskbar-system-hud#while-nobody-is-signed-in");
        unsafe { ShellExecuteW(None, w!("open"), HELP, None, None, SW_SHOWNORMAL) };
        return;
    }
    std::thread::spawn(move || {
        if trace() {
            if helper::show(&safe_question(ASK_REMOVE, &[]), MB_YESNO | MB_ICONQUESTION) == IDYES && remove_and_wait() == Outcome::Done {
                helper::show(tr(REMOVED), MB_ICONINFORMATION);
            }
            return;
        }
        let Some((address, person)) = sharing.zip(crate::own::me()) else { return };
        let wanted = Added { address, off, person, version: VERSION.into() };
        if Added::read(wanted.words().split(' ')).as_ref() != Some(&wanted) {
            helper::show(tr(NOT_ADDED), MB_ICONWARNING);
        } else if helper::show(&safe_question(ASK_ADD, &[&address]), MB_YESNO | MB_ICONQUESTION) == IDYES && add_and_wait(&wanted) == Outcome::Done {
            helper::show(&fill(ADDED, &[&address]), MB_ICONINFORMATION);
        }
    });
}

/// What became of something that needs approval.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Done,
    /// The approval was not given, so nothing was changed.
    Refused,
    /// It went wrong, and the approved copy has said so.
    Failed,
}

fn with_approval(words: &str, done: impl FnOnce() -> bool) -> Outcome {
    let approved = helper::approved(words, true);
    if done() {
        Outcome::Done
    } else if approved {
        Outcome::Failed
    } else {
        Outcome::Refused
    }
}

/// Adds it with the person's approval, in the place of one that is there. Done only once it is as wanted.
fn add_and_wait(wanted: &Added) -> Outcome {
    with_approval(&format!("{ADD} {}", wanted.words()), || there().as_ref() == Some(wanted))
}

/// Removes it with the person's approval. Done only once nothing of it is left.
pub fn remove_and_wait() -> Outcome {
    with_approval(REMOVE, || !trace())
}

/// Whether this computer has this address now, so that the service can answer at it.
fn is_here(ip: IpAddr) -> bool {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetUnicastIpAddressTable, MIB_UNICASTIPADDRESS_TABLE};
    use windows::Win32::Networking::WinSock::{IpDadStateDeprecated, IpDadStatePreferred, AF_INET, AF_INET6, AF_UNSPEC};
    let ip = ip.to_canonical();
    unsafe {
        let mut table: *mut MIB_UNICASTIPADDRESS_TABLE = std::ptr::null_mut();
        if GetUnicastIpAddressTable(AF_UNSPEC, &mut table).is_err() {
            return false;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let found = rows.iter().filter(|r| [IpDadStatePreferred, IpDadStateDeprecated].contains(&r.DadState)).any(|r| match r.Address.si_family {
            AF_INET => ip == IpAddr::from(r.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()),
            AF_INET6 => ip == IpAddr::from(r.Address.Ipv6.sin6_addr.u.Byte),
            _ => false,
        });
        FreeMibTable(table as *const _);
        found
    }
}

/// What there is to say once the service was moved or renewed: that it answers now only where this computer has the address.
fn changed(address: &SocketAddr) -> String {
    fill(if is_here(address.ip()) { CHANGED } else { LATER }, &[address])
}

/// Removes this service and the temperature's with one approval.
pub fn remove_both_and_wait() {
    helper::approved(REMOVE_BOTH, true);
}

/// What the service still does after the address in Settings was changed, and what would mend it.
#[derive(Debug, PartialEq)]
pub enum Behind {
    Moves(Added),
    Stops,
}

impl Behind {
    /// After Save, with the address as it was and as it is now. Only the person who added the service is asked, since the
    /// address is theirs, and only when the address has changed, so that a "No" is not asked about again at each Save.
    pub fn after(before: &str, now: &str) -> Option<(SocketAddr, Behind)> {
        if crate::store::packaged() {
            return None;
        }
        let there = there()?;
        behind(crate::share::parse(before), crate::share::parse(now), &there, &crate::own::me()?, Off::saved()).map(|b| (there.address, b))
    }

    /// The question, about the address where the service answers still.
    pub fn question(&self, still: SocketAddr) -> String {
        match self {
            Behind::Moves(to) if is_here(to.address.ip()) => safe_question(ASK_MOVE, &[&still, &to.address]),
            Behind::Moves(to) => safe_question(ASK_MOVE_AWAY, &[&still, &to.address, &to.address.ip()]),
            Behind::Stops => safe_question(ASK_STOP, &[&still]),
        }
    }

    /// Does it with the person's approval, and gives what there is to say after it. A refused approval is said too, since the
    /// service goes on sharing at an address that the settings do not show any more.
    pub fn mend(&self) -> Option<String> {
        let (outcome, done) = match self {
            Behind::Moves(to) => (add_and_wait(to), changed(&to.address)),
            Behind::Stops => (remove_and_wait(), tr(REMOVED).into()),
        };
        match outcome {
            Outcome::Done => Some(done),
            Outcome::Refused => address().map(|still| fill(REFUSED, &[&still])),
            Outcome::Failed => None,
        }
    }
}

fn behind(before: Option<SocketAddr>, now: Option<SocketAddr>, there: &Added, me: &str, off: Off) -> Option<Behind> {
    if before == now || now == Some(there.address) || there.person != me {
        return None;
    }
    Some(match now.filter(|a| usable(a.ip())) {
        Some(address) => Behind::Moves(Added { address, off: there.off.and(off), person: there.person.clone(), version: VERSION.into() }),
        None => Behind::Stops,
    })
}

/// The service as this version would add it, where this person added it with an earlier one. Its address stays, also where
/// the person has left it behind at another than the meters'.
fn due() -> Option<(Added, Added)> {
    let old = there().filter(|a| older(&a.version) && crate::own::me().as_ref() == Some(&a.person))?;
    let new = Added { off: old.off.and(Off::saved()), version: VERSION.into(), ..old.clone() };
    Some((old, new))
}

/// Whether the installer has to ask. A program that answers the network is not to stay old without a word.
pub fn worth_renewing() -> bool {
    due().is_some()
}

fn renew() {
    let Some((old, new)) = due() else { return };
    let question = safe_question(ASK_RENEW, &[&old.version, &new.version, &new.address]);
    if helper::show(&question, MB_YESNO | MB_ICONQUESTION) == IDYES && add_and_wait(&new) == Outcome::Done {
        helper::show(&changed(&new.address), MB_ICONINFORMATION);
    }
}

/// Stands in for Windows in a test with settings of its own (trial.rs): a service that is there or not, and an approval that
/// is given or refused. So no test looks at this computer's services or asks for an administrator's rights.
#[cfg(test)]
pub mod stand_in {
    use super::*;
    use std::sync::Mutex;

    struct Windows {
        test: isize,
        service: Option<Added>,
        /// Something is left of a service that is gone.
        rest: bool,
        agrees: bool,
        asked: Vec<String>,
    }

    // By the test's own number, since a window has the approval waited for on another thread.
    static ALL: Mutex<Vec<Windows>> = Mutex::new(Vec::new());

    fn own<T>(look: impl FnOnce(&mut Windows) -> T) -> Option<T> {
        let test = crate::trial::number()?;
        let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        let at = all.iter().position(|w| w.test == test).unwrap_or_else(|| {
            all.push(Windows { test, service: None, rest: false, agrees: false, asked: Vec::new() });
            all.len() - 1
        });
        Some(look(&mut all[at]))
    }

    pub fn there() -> Option<Option<Added>> {
        own(|w| w.service.clone())
    }

    pub fn rest() -> bool {
        own(|w| w.rest).unwrap_or(false)
    }

    /// Something of the service was left behind, or not any more.
    pub fn leave(rest: bool) {
        own(|w| w.rest = rest).unwrap();
    }

    /// A service that this person added, or somebody else, and whether an approval is given from now on.
    pub fn set(service: Option<(&str, &str, Option<&str>)>, agrees: bool) {
        let made = |(address, version, person): (&str, &str, Option<&str>)| Added {
            address: address.parse().unwrap(),
            off: Off(0),
            person: person.map_or_else(|| crate::own::me().unwrap(), Into::into),
            version: version.into(),
        };
        own(|w| (w.service, w.agrees) = (service.map(made), agrees)).unwrap();
    }

    /// Does what the approved copy would, if approval is given, and says whether it was.
    pub fn approve(what: &str) -> bool {
        let done = own(|w| {
            w.asked.push(what.into());
            let words: Vec<&str> = what.split(' ').collect();
            match words[0] {
                _ if !w.agrees => {}
                ADD => w.service = Added::read(words[1..].iter().copied()),
                REMOVE | REMOVE_BOTH => (w.service, w.rest) = (None, false),
                _ => {}
            }
            w.agrees
        });
        assert!(done.is_some(), "a test without settings of its own asked for approval: {what}");
        done.unwrap()
    }

    /// What was asked of Windows since the last time.
    pub fn asked() -> Vec<String> {
        own(|w| std::mem::take(&mut w.asked)).unwrap()
    }
}

// Adding and removing, in the copy that Windows has given an administrator's rights.

fn path() -> Option<PathBuf> {
    Some(crate::setup::known_folder(&FOLDERID_ProgramFiles)?.join(helper::FOLDER).join(FILE))
}

fn add(wanted: &Added) -> Result<(), &'static str> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Read before the old one is removed.
    let public = there().is_some_and(|t| t.address == wanted.address) && rule_is_for_public();
    add_by(firewall_stopped(), remove, || create(wanted, public).is_some())
}

/// The order of it. Without its rule the service is not added, and one that is there already is then left as it is.
fn add_by(firewall_stopped: bool, mut remove: impl FnMut() -> Result<(), &'static str>, create: impl FnOnce() -> bool) -> Result<(), &'static str> {
    if firewall_stopped {
        return Err(NO_FIREWALL);
    }
    remove()?;
    if create() {
        return Ok(());
    }
    Err(remove().err().unwrap_or(NOT_ADDED))
}

const FIREWALL: PCWSTR = w!("mpssvc");

/// Whether Windows says that its firewall service does not run. Its rules can be neither read nor changed then. A firewall
/// that is only switched off takes them as ever.
fn firewall_stopped() -> bool {
    let state = helper::manager(SC_MANAGER_CONNECT).and_then(|m| helper::state(&helper::open(&m, FIREWALL, SERVICE_QUERY_STATUS)?));
    state.is_some_and(|s| s != SERVICE_RUNNING)
}

/// What Windows calls that service, in its own language.
fn firewall_name() -> String {
    let mut name = [0u16; 256];
    let mut length = name.len() as u32;
    let found = helper::manager(SC_MANAGER_CONNECT).and_then(|m| unsafe { GetServiceDisplayNameW(m.0, FIREWALL, Some(PWSTR(name.as_mut_ptr())), &mut length) }.ok());
    found.map_or("Windows Defender Firewall".into(), |_| String::from_utf16_lossy(&name[..(length as usize).min(name.len())]).trim_end_matches('\0').to_string())
}

fn create(wanted: &Added, public: bool) -> Option<()> {
    let path = path()?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, Image::hold()?.bytes()?).ok()?;
    let service = make_service(&path, wanted)?;
    unsafe {
        let policy = policy()?;
        let networks = networks(policy.CurrentProfileTypes().ok()?, public || !is_here(wanted.address.ip()));
        policy.Rules().ok()?.Add(&rule(&path, wanted.address, networks)?).ok()?;
        StartServiceW(service.0, None).ok()?;
    }
    let runs = || helper::state(&service) == Some(SERVICE_RUNNING);
    helper::wait_until(runs).then_some(())?;
    // One that ends at once is as good as none.
    std::thread::sleep(SECOND);
    runs().then_some(())
}

fn make_service(path: &Path, wanted: &Added) -> Option<Handle> {
    let command = HSTRING::from(format!("\"{}\" {SERVE} {}", path.display(), wanted.words()));
    unsafe {
        let manager = helper::manager(SC_MANAGER_CREATE_SERVICE)?;
        // Not started late, since Windows does not promise when that would be.
        let service = CreateServiceW(
            manager.0,
            SERVICE,
            TITLE,
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            &command,
            None,
            None,
            None,
            w!("NT AUTHORITY\\LocalService"),
            None,
        )
        .ok()
        .map(Handle)?;
        let set = |what, info: *const core::ffi::c_void| ChangeServiceConfig2W(service.0, what, Some(info)).ok();
        let mut text: Vec<u16> =
            "Gives this computer's readings to your other computers while nobody is signed in or the meters are closed.\0".encode_utf16().collect();
        let about = SERVICE_DESCRIPTIONW { lpDescription: PWSTR(text.as_mut_ptr()) };
        set(SERVICE_CONFIG_DESCRIPTION, &raw const about as _)?;
        let mut only: Vec<u16> = "SeChangeNotifyPrivilege\0\0".encode_utf16().collect();
        let rights = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(only.as_mut_ptr()) };
        set(SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, &raw const rights as _)?;
        // It can write almost nowhere, not even where its account otherwise could.
        let kind = SERVICE_SID_INFO { dwServiceSidType: SERVICE_SID_TYPE_RESTRICTED };
        set(SERVICE_CONFIG_SERVICE_SID_INFO, &raw const kind as _)?;
        let again = |seconds: u32| SC_ACTION { Type: SC_ACTION_RESTART, Delay: seconds * 1000 };
        let mut actions = [again(5), again(30), again(60)];
        let failed = SERVICE_FAILURE_ACTIONSW { dwResetPeriod: 86_400, cActions: actions.len() as u32, lpsaActions: actions.as_mut_ptr(), ..Default::default() };
        set(SERVICE_CONFIG_FAILURE_ACTIONS, &raw const failed as _)?;
        Some(service)
    }
}

/// Takes away the service, its rule and its file, whichever of them is there. The file goes last, so that whatever was left
/// can still be seen and removed.
fn remove() -> Result<(), &'static str> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    remove_by(helper::remove_service(SERVICE), firewall_stopped(), remove_rule, remove_file)
}

/// The order of it, and what to say of what is left. While the firewall service does not run nothing is known of the rule, so
/// the file stays too, by which the menu knows that something is left.
fn remove_by(service: bool, firewall_stopped: bool, rule: impl FnOnce() -> bool, file: impl FnOnce() -> bool) -> Result<(), &'static str> {
    // A service that stays keeps its rule: it is said then that it goes on sharing.
    let rule = service && !firewall_stopped && rule();
    if service && firewall_stopped {
        return Err(RULE_LEFT);
    }
    (service && rule && file()).then_some(()).ok_or(NOT_REMOVED)
}

fn remove_file() -> bool {
    let Some(path) = path() else { return false };
    let gone = helper::wait_until(|| !path.exists() || std::fs::remove_file(&path).is_ok());
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_dir(folder);
    }
    gone
}

fn policy() -> Option<INetFwPolicy2> {
    unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER).ok() }
}

/// The kinds of network the rule is for: at home and at work, and a public one only if the computer is on one now, since
/// many a home network is marked as public. Also (`public`) where the rule at this address was for public ones until now, or
/// where the address is not here, so that nobody knows yet what its network is: a VPN that is off must not be shut out by an
/// update.
fn networks(now: i32, public: bool) -> i32 {
    let public = if public { NET_FW_PROFILE2_PUBLIC.0 } else { now & NET_FW_PROFILE2_PUBLIC.0 };
    NET_FW_PROFILE2_DOMAIN.0 | NET_FW_PROFILE2_PRIVATE.0 | public
}

/// Whether the rule that is there now is for public networks too.
fn rule_is_for_public() -> bool {
    let kinds = policy().and_then(|p| unsafe { p.Rules().ok()?.Item(&BSTR::from(RULE)).ok()?.Profiles().ok() });
    kinds.is_some_and(|k| k & NET_FW_PROFILE2_PUBLIC.0 != 0)
}

/// Lets others reach this file, at this address and port, and nothing else.
fn rule(path: &Path, address: SocketAddr, networks: i32) -> Option<INetFwRule> {
    unsafe {
        let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER).ok()?;
        rule.SetName(&BSTR::from(RULE)).ok()?;
        rule.SetDescription(&BSTR::from("Lets your other computers read this computer's readings while nobody is signed in. It is removed with the service.")).ok()?;
        rule.SetApplicationName(&BSTR::from(path.to_str()?)).ok()?;
        rule.SetProtocol(NET_FW_IP_PROTOCOL_TCP.0).ok()?;
        rule.SetLocalPorts(&BSTR::from(address.port().to_string())).ok()?;
        rule.SetLocalAddresses(&BSTR::from(address.ip().to_canonical().to_string())).ok()?;
        rule.SetDirection(NET_FW_RULE_DIR_IN).ok()?;
        rule.SetProfiles(networks).ok()?;
        rule.SetAction(NET_FW_ACTION_ALLOW).ok()?;
        rule.SetEnabled(VARIANT_TRUE).ok()?;
        Some(rule)
    }
}

fn remove_rule() -> bool {
    let Some(rules) = policy().and_then(|p| unsafe { p.Rules() }.ok()) else { return false };
    let name = BSTR::from(RULE);
    for _ in 0..20 {
        match unsafe { rules.Item(&name) } {
            Ok(_) => {
                let _ = unsafe { rules.Remove(&name) };
            }
            Err(why) => return why.code() == ERROR_FILE_NOT_FOUND.to_hresult(),
        }
    }
    false
}

// The service.

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    helper::as_service(SERVICE, || {
        let words: Vec<String> = std::env::args().skip(2).collect();
        if let Some(added) = Added::read(words.iter().map(String::as_str)) {
            work(added, turn::NAME, turn::MAKER);
            while !helper::stopped_within(Duration::from_secs(3600)) {}
        }
    });
}

/// Whether the port is the service's now. While it is not, nothing is read.
static MINE: AtomicBool = AtomicBool::new(false);

fn mine() -> bool {
    MINE.load(Ordering::SeqCst)
}

/// Starts answering, in threads of its own.
fn work(added: Added, lock: &str, maker: &str) {
    let off = added.off;
    std::thread::spawn(move || read_on(off));
    std::thread::spawn(|| {
        let mut rooms = crate::drives::rooms();
        let mut next = Instant::now();
        loop {
            if mine() && Instant::now() >= next {
                crate::drives::look_for_room(&mut rooms);
                next = Instant::now() + crate::drives::SPACE_EVERY;
            }
            std::thread::sleep(LOOK);
        }
    });
    let mut port = Port::new(lock, maker, &added.person);
    crate::serve::keep(
        PACE,
        move |_told| {
            let free = port.is_free();
            if MINE.swap(free, Ordering::SeqCst) != free {
                crate::share::forget();
            }
            Some(added.address).filter(|_| free && crate::share::known())
        },
        |stream| {
            let _ = crate::share::handle(stream);
        },
        |_| {},
    );
}

fn read_on(off: Off) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut reader: Option<Reader> = None;
    let mut next = Instant::now();
    loop {
        if !mine() {
            reader = None;
            std::thread::sleep(LOOK);
            next = Instant::now();
            continue;
        }
        let reader = reader.get_or_insert_with(|| Reader::open(off));
        let now = Instant::now();
        next = (next + SECOND).max(now);
        std::thread::sleep(next - now);
        let read = reader.second();
        if mine() {
            crate::share::set(read);
        }
    }
}

/// Reads what the meters would, as far as it can be read while nobody is signed in and is no person's own choice. What a driver
/// answers is read aside, as the meters do.
struct Reader {
    off: Off,
    round: u32,
    cpu: Option<crate::sample::CpuTimes>,
    net: Option<(crate::sample::NetBytes, Instant)>,
    adapters: Aside<(), Option<(crate::sample::NetBytes, Instant)>>,
    gpu: Aside<(bool, bool), crate::sample::Chip>,
    disks: Aside<(), Option<(f64, f64)>>,
    battery: Aside<(), Option<crate::more::Battery>>,
    zones: Aside<(), Option<f64>>,
    amd: Aside<bool, Option<f64>>,
    /// Asks the service for Intel's temperature, where that was added, as the meters do.
    heat: helper::Wanted,
}

impl Reader {
    /// How often a counter that did not answer is asked again: at first each second, since Windows can need a while after its
    /// start, then each minute.
    const QUICK_TRIES: u32 = 60;
    const TRY_AGAIN: u32 = 60;

    fn open(off: Off) -> Reader {
        let mut adapters = crate::sample::net_aside();
        Reader {
            off,
            round: 0,
            cpu: crate::sample::read_cpu(),
            net: adapters.ask(()).flatten(),
            adapters,
            gpu: crate::sample::graphics_aside(),
            disks: Aside::each_second(Self::disks),
            battery: Aside::start(crate::aside::MOMENT, Duration::from_secs(15), || |()| crate::more::plain_battery()),
            zones: crate::heat::zones_aside(Self::QUICK_TRIES),
            amd: crate::amd::processor_aside(u32::MAX),
            heat: helper::Wanted::new(),
        }
    }

    fn shows(&self, meter: usize) -> bool {
        self.off.meters().has(meter)
    }

    fn cpu_heat(&mut self) -> Option<f64> {
        let unit = self.off.unit();
        let shown = unit != crate::heat::Unit::Off && self.shows(CPU);
        self.heat.set(shown);
        if !shown {
            return None;
        }
        let amd = self.amd.ask(true).flatten();
        let zone = self.zones.ask(()).flatten();
        crate::own_cpu_heat(helper::read().or(amd).or(zone), self.off.meters(), unit)
    }

    /// Called a second after the last time.
    fn second(&mut self) -> Now {
        use crate::sample;
        let cpu = sample::read_cpu();
        let load = self.cpu.zip(cpu).and_then(|(before, now)| sample::cpu_percent(before, now));
        self.cpu = cpu;
        let net = self.adapters.ask(()).flatten();
        let rate = self.net.as_ref().zip(net.as_ref()).and_then(|(a, b)| sample::net_rate(&a.0, &b.0, (b.1 - a.1).as_secs_f64()));
        self.net = net;
        let ram = sample::read_ram();
        let graphics = self.gpu.ask((self.shows(GPU), false)).and_then(|chip| chip.0);
        let memory = graphics.map(|g| g.memory).filter(|m| m.total > 0);
        let cpu_heat = self.cpu_heat();
        let disk = self.disks.ask(()).flatten();
        let battery = (self.round % 5 == 0).then(|| self.battery.ask(()).flatten());
        let restart = (self.round % 60 == 0).then(crate::more::restart_waits);
        crate::more::change(|m| {
            m.uptime = crate::more::uptime();
            m.blind = vec![crate::more::NOT_SIGNED_IN.into()];
            m.disk = disk;
            m.battery = battery.unwrap_or(m.battery);
            m.restart = restart.unwrap_or(m.restart);
        });
        self.round += 1;
        let read = Now {
            cpu: load,
            cpu_heat,
            ram: ram.map(|m| m.percent()),
            ram_used: ram.map(|m| m.used as f64),
            ram_total: ram.map(|m| m.total as f64),
            gpu: graphics.map(|g| g.load),
            gpu_used: memory.map(|m| m.used as f64),
            gpu_total: memory.map(|m| m.total as f64),
            gpu_heat: graphics.and_then(|g| g.celsius),
            gpu_built_in: graphics.is_some_and(|g| g.built_in),
            down: rate.map(|r| r.0),
            up: rate.map(|r| r.1),
            processes: sample::read_processes().map(f64::from),
            top: None,
            // Some temperatures come from a program that runs only after sign-in, and are not to be missed until then.
            heat_off: cpu_heat.is_none(),
        };
        crate::as_shown(read, self.off.meters(), self.off.unit())
    }

    /// The disks' speed.
    fn disks() -> impl FnMut(()) -> Option<(f64, f64)> {
        Self::reopened(crate::more::Disks::open, |d| d.read())
    }

    /// Reads a counter that is opened again while it gives nothing.
    fn reopened<C, T>(mut open: impl FnMut() -> Option<C>, read: impl Fn(&mut C) -> Option<T>) -> impl FnMut(()) -> Option<T> {
        let (mut counter, mut missed) = (open(), 0u32);
        move |()| {
            let got = counter.as_mut().and_then(&read);
            if got.is_none() {
                missed = missed.wrapping_add(1);
                counter = if missed <= Self::QUICK_TRIES || missed % Self::TRY_AGAIN == 0 { open() } else { None };
            }
            got
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.heat.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use windows::Win32::UI::WindowsAndMessaging::IDNO;
    use std::process::{Child, Command};

    const SOMEBODY: &str = "S-1-5-21-1111111111-2222222222-3333333333-1001";

    fn added() -> Added {
        Added { address: "100.64.0.5:8770".parse().unwrap(), off: Off(0), person: SOMEBODY.into(), version: "1.2.0".into() }
    }

    #[test]
    fn the_command_line_is_read_back_and_nothing_wrong_is_taken() {
        let six = Added { address: "[fd7a:115c::1]:8770".parse().unwrap(), off: Off(21), ..added() };
        for one in [added(), six] {
            let command = format!("\"C:\\Program Files\\Taskbar System HUD\\{FILE}\" {SERVE} {}", one.words());
            assert_eq!(Added::from_command(&command), Some(one));
        }
        let read = |words: &str| Added::read(words.split(' '));
        assert_eq!(read(&added().words()), Some(added()));
        for address in ["0.0.0.0:8770", "[::]:8770", "127.0.0.1:8770", "[::1]:8770", "[::ffff:127.0.0.1]:8770", "[::ffff:0.0.0.0]:8770", "224.0.0.1:8770", "100.64.0.5:0", "100.64.0.5", "pc:8770", ""] {
            assert_eq!(read(&format!("{address} 0 {SOMEBODY} 1.2.0")), None, "{address}");
        }
        for off in ["32", "-1", "x", ""] {
            assert_eq!(read(&format!("100.64.0.5:8770 {off} {SOMEBODY} 1.2.0")), None, "{off}");
        }
        // Everyone, signed-in people, administrators, the service's own account, and words that are no account.
        for person in ["S-1-1-0", "S-1-5-11", "S-1-5-32-544", "S-1-5-19", "WD", "S-1-5-21", "S-1-5-21-x", "S-1-5-21-1)(A;;GA;;;WD", ""] {
            assert_eq!(read(&format!("100.64.0.5:8770 0 {person} 1.2.0")), None, "{person}");
        }
        for rest in ["", " ", " x", " 1.2.0 more", " 1.2.0 ", " 1111111111.111111"] {
            assert_eq!(read(&format!("100.64.0.5:8770 0 {SOMEBODY}{rest}")), None, "{rest}");
        }
        for command in ["", "x.exe --before-sign-in", "\"x.exe\"", "\"x.exe\" --other 100.64.0.5:8770 0 S-1-5-21-1-2-3-4 1.2.0"] {
            assert_eq!(Added::from_command(command), None, "{command}");
        }
    }

    #[test]
    fn what_is_off_goes_along() {
        assert_eq!(Off::of(Modules::ALL, true), Off(0));
        let without = Modules::ALL.toggled(GPU).unwrap();
        let off = Off::of(without, false);
        assert_eq!((off, off.meters(), off.unit()), (Off(0b1_0100), without, crate::heat::Unit::Off));
        assert_eq!(Off(0).unit(), crate::heat::Unit::Celsius);
    }

    /// What Save in Settings has to ask about the service, by the address as it was and as it is now.
    #[test]
    fn a_new_address_leaves_the_service_behind() {
        let at = |text: &str| crate::share::parse(text);
        let there = added();
        let after = |before: &str, now: &str, me: &str| behind(at(before), at(now), &there, me, Off(3));
        let (old, new) = ("100.64.0.5:8770", "100.64.0.6:8771");
        let moved = Behind::Moves(Added { address: new.parse().unwrap(), off: Off(3), person: SOMEBODY.into(), version: VERSION.into() });
        assert_eq!(after(old, new, SOMEBODY), Some(moved));
        // Emptied, or shared with this computer alone.
        assert_eq!(after(old, "", SOMEBODY), Some(Behind::Stops));
        assert_eq!(after(old, "127.0.0.1:8770", SOMEBODY), Some(Behind::Stops));
        // Saved again with nothing new, once more after a "No", back at the service's own address, and by somebody else.
        for (before, now, me) in [(old, old, SOMEBODY), (new, new, SOMEBODY), ("", "", SOMEBODY), (new, old, SOMEBODY), ("", old, SOMEBODY), (old, new, "S-1-5-21-1-2-3-4"), (old, "", "S-1-5-21-1-2-3-4")] {
            assert_eq!(after(before, now, me), None, "{before} {now} {me}");
        }
    }

    /// What was kept back when the service was added stays kept back when it is moved or updated, though the
    /// person shows it again since then; what they have hidden since is kept back as well.
    #[test]
    fn a_move_and_an_update_share_nothing_that_was_kept_back() {
        let _own = crate::trial::Settings::new("kept-back");
        let (at, to) = ("100.64.0.5:8770", "100.64.0.6:8771");
        let me = crate::own::me().unwrap();
        let hidden = Off::of(Modules::ALL.toggled(GPU).unwrap(), false);
        stand_in::set(None, true);
        assert!(stand_in::approve(&format!("{ADD} {at} {} {me} 1.1.9", hidden.0)));
        assert_eq!((there().unwrap().off, Off::saved()), (hidden, Off(0)));
        assert_eq!(due().unwrap().1.off, hidden);
        let Some((_, Behind::Moves(moved))) = Behind::after(at, to) else { panic!() };
        assert_eq!(moved.off, hidden);
        let since = Modules::ALL.toggled(CPU).unwrap();
        assert!(crate::save_number(crate::MODULES_NAME, since.0 as u32));
        assert_eq!(due().unwrap().1.off, hidden.and(Off::of(since, true)));
    }

    #[test]
    fn the_menu_says_where_the_service_answers_and_that_it_is_older() {
        let there = Added { version: VERSION.into(), ..added() };
        let old = Added { version: "1.1.9".into(), ..added() };
        let (own, other) = (Some(there.address), "100.64.0.6:8771".parse().ok());
        let says = |text: &'static str| Some((Lang::En.fill(text, &[&"100.64.0.5:8770"]), true));
        let line_for = |added, left, sharing, wanted| super::line_for(added, left, sharing, wanted, false);
        assert_eq!(line_for(Some(&there), false, own, own), says(LINE));
        assert_eq!(line_for(Some(&there), false, None, own), says(LINE), "the meters have only just started");
        assert_eq!(line_for(Some(&old), false, own, own), says(OLDER));
        // Emptied or changed, and the service declined to be removed or moved: it answers all the time now.
        for (sharing, wanted) in [(None, None), (other, other), (None, other)] {
            assert_eq!(line_for(Some(&there), false, sharing, wanted), says(ELSEWHERE));
            assert_eq!(line_for(Some(&old), false, sharing, wanted), says(ELSEWHERE_OLDER));
            assert_eq!(super::line_for(Some(&there), false, sharing, wanted, true), says(ELSEWHERE));
        }
        assert_eq!(super::line_for(Some(&there), false, own, own, true), says(MORE));
        assert_eq!(super::line_for(Some(&old), false, own, own, true), says(OLDER_MORE));
        // The Store's copy names one of the download, wherever that answers, and has nothing to say without one.
        assert_eq!((line_in_store(Some(&there)), line_in_store(None)), (says(IN_STORE), None));
        assert_eq!(line_for(None, true, own, own), says(LEFT));
        assert_eq!(line_for(None, false, own, own).unwrap().1, false);
        assert_eq!(line_for(None, false, None, None), None);
        assert_eq!(line_for(None, false, "127.0.0.1:8770".parse().ok(), None), None);
        assert!(older("1.1.9") && older("0.9.9") && !older(VERSION) && !older("200.0.0"));
    }

    /// A meter or the temperatures that the person hides later are still given, and the menu says so, to the
    /// person who added the service. What is shown in addition later is not given, which exposes nothing.
    #[test]
    fn the_menu_says_that_more_is_shared_than_is_shown() {
        let _own = crate::trial::Settings::new("more");
        let at = "100.64.0.5:8770";
        assert!(crate::share::save(at));
        let set = |person| stand_in::set(Some((at, VERSION, person)), true);
        let says = |text: &'static str| Some((fill(text, &[&at]), true));
        set(None);
        assert_eq!(line(None), says(LINE));
        assert!(crate::save_number(crate::MODULES_NAME, Modules::ALL.toggled(GPU).unwrap().0 as u32));
        assert_eq!(line(None), says(MORE));
        set(Some(SOMEBODY));
        assert_eq!(line(None), says(LINE), "another person's choices are not known here");
        set(None);
        assert!(crate::save_number(crate::MODULES_NAME, Modules::ALL.0 as u32));
        assert_eq!(line(None), says(LINE), "shown again");
        assert!(crate::save_number(crate::HEAT_NAME, crate::heat::Unit::Off as u32));
        assert_eq!(line(None), says(MORE));
        // Removed and added again, it goes by what is shown then.
        let me = crate::own::me().unwrap();
        let again = Added { off: Off::saved(), ..there().unwrap() };
        assert!(!shares_more(&again, Some(&me), Off::saved()) && !shares_more(&again, Some(&me), Off(0)));
    }

    /// While Windows' firewall service does not run the service is not added, one that is there stays as it is,
    /// and a removal says what is left. The file stays then, so that the menu still knows of it.
    #[test]
    fn without_the_firewall_service_nothing_is_added_and_no_removal_is_whole() {
        assert_eq!(add_by(true, || unreachable!("it stays as it is"), || unreachable!("not without its rule")), Err(NO_FIREWALL));
        assert_eq!(add_by(false, || Ok(()), || true), Ok(()));
        assert_eq!(add_by(false, || Ok(()), || false), Err(NOT_ADDED));
        assert_eq!(add_by(false, || Err(NOT_REMOVED), || unreachable!("the old one is still there")), Err(NOT_REMOVED));
        let mut times = 0;
        let second = || {
            times += 1;
            if times == 1 { Ok(()) } else { Err(RULE_LEFT) }
        };
        assert_eq!(add_by(false, second, || false), Err(RULE_LEFT), "something of it is left");
        assert_eq!(remove_by(true, true, || unreachable!("no rule can be read"), || unreachable!("the menu goes by it")), Err(RULE_LEFT));
        assert_eq!(remove_by(false, true, || true, || unreachable!("the service still has it")), Err(NOT_REMOVED));
        assert_eq!(remove_by(false, false, || unreachable!("the service still has it"), || unreachable!("the menu goes by it")), Err(NOT_REMOVED));
        assert_eq!(remove_by(true, false, || false, || unreachable!("the menu goes by it")), Err(NOT_REMOVED));
        assert_eq!(remove_by(true, false, || true, || false), Err(NOT_REMOVED));
        assert_eq!(remove_by(true, false, || true, || true), Ok(()));
        // Windows is only asked here. It names the service in its own language.
        println!("the firewall service: stopped {}, called {}", firewall_stopped(), firewall_name());
        assert!(!firewall_name().is_empty() && !firewall_name().contains('\0'));
    }

    /// "Not mended" 1: an address that this computer has not got is asked about as such, before the old one is given up, and
    /// nothing says that the service answers there now. 192.0.2.0/24 is nobody's.
    #[test]
    fn an_address_that_is_not_here_is_not_said_to_answer() {
        let _own = crate::trial::Settings::new("away");
        assert!(is_here("127.0.0.1".parse().unwrap()) && is_here("::ffff:127.0.0.1".parse().unwrap()) && !is_here("192.0.2.77".parse().unwrap()));
        let (old, new) = ("100.64.0.5:8770", "192.0.2.77:8770");
        stand_in::set(Some((old, VERSION, None)), true);
        let (still, moves) = Behind::after(old, new).unwrap();
        assert_eq!(moves.question(still), safe_question(ASK_MOVE_AWAY, &[&old, &new, &"192.0.2.77"]));
        assert_eq!(moves.mend(), Some(fill(LATER, &[&new])));
        let here = |address: &str| Added { address: address.parse().unwrap(), ..added() };
        assert_eq!(Behind::Moves(here("127.0.0.1:1")).question(still), safe_question(ASK_MOVE, &[&old, &"127.0.0.1:1"]));
        assert_eq!(changed(&here("127.0.0.1:1").address), fill(CHANGED, &[&"127.0.0.1:1"]));
    }

    /// "Yes" to the question and "No" to Windows leaves the service sharing at an address that Settings does not
    /// show any more, so it is said.
    #[test]
    fn a_refused_approval_is_said_once_the_address_was_changed() {
        let _own = crate::trial::Settings::new("refused approval");
        let at = "100.64.0.5:8770";
        stand_in::set(Some((at, VERSION, None)), false);
        for now in ["", "192.0.2.77:8770"] {
            let (_, behind) = Behind::after(at, now).unwrap();
            assert_eq!(behind.mend(), Some(fill(REFUSED, &[&at])), "{now}");
            assert_eq!(there().unwrap().address.to_string(), at);
        }
    }

    /// Whose the service is, for the uninstaller.
    #[test]
    fn the_service_of_another_person_is_known_as_such() {
        let _own = crate::trial::Settings::new("whose");
        assert_eq!(whose(), None);
        stand_in::set(Some(("100.64.0.5:8770", VERSION, None)), true);
        assert_eq!(whose(), Some(Whose::Own));
        stand_in::set(Some(("100.64.0.5:8770", VERSION, Some(SOMEBODY))), true);
        assert_eq!(whose(), Some(Whose::Another("100.64.0.5:8770".parse().unwrap())));
        stand_in::set(None, true);
        stand_in::leave(true);
        assert_eq!((whose(), trace(), there()), (Some(Whose::Rest), true, None));
    }

    /// A counter of Windows that did not open is tried again, soon at first and then each minute.
    #[test]
    fn a_counter_that_was_not_ready_is_opened_later() {
        let (tries, mut rounds) = (std::cell::Cell::new(0), 0);
        // Ready at the 63rd try, which is the one at the end of the third minute.
        let mut read = Reader::reopened(|| { tries.set(tries.get() + 1); (tries.get() >= 63).then_some(7) }, |c| Some(*c));
        for (round, wanted) in [(1, 2), (60, 61), (61, 61), (119, 61), (120, 62), (179, 62), (180, 63)] {
            while rounds < round {
                assert_eq!(read(()), None);
                rounds += 1;
            }
            assert_eq!(tries.get(), wanted, "{round}");
        }
        assert_eq!(read(()), Some(7));
        // The real one gives its figures here.
        let mut disks = Reader::disks();
        assert!((0..20).any(|_| disks(()).is_some() || { std::thread::sleep(Duration::from_millis(200)); false }), "this computer counts what its disks do");
    }

    /// After an update: asked once by the installer, for this person's service alone, and nothing but the version changes.
    #[test]
    fn an_older_service_is_renewed_where_it_is() {
        let own = crate::trial::Settings::new("renew");
        assert!(!worth_renewing(), "there is none");
        for (version, person) in [(VERSION, None), ("200.0.0", None), ("1.1.9", Some(SOMEBODY))] {
            stand_in::set(Some(("100.64.0.5:8770", version, person)), true);
            assert!(!worth_renewing(), "{version} {person:?}");
            renew();
            assert_eq!((stand_in::asked(), own.asked()), (vec![], vec![]));
        }
        stand_in::set(Some(("100.64.0.5:8770", "1.1.9", None)), false);
        own.answer(IDNO);
        renew();
        assert_eq!((stand_in::asked().len(), own.asked().len()), (0, 1), "declined in the question");
        own.answer(IDYES);
        renew();
        assert_eq!((stand_in::asked().len(), own.asked().len()), (1, 1), "declined at Windows' question, which needs no words");
        assert!(worth_renewing());
        assert!(crate::save_number(crate::HEAT_NAME, crate::heat::Unit::Off as u32));
        stand_in::set(there().map(|_| ("100.64.0.5:8770", "1.1.9", None)), true);
        renew();
        let me = crate::own::me().unwrap();
        assert_eq!(stand_in::asked(), [format!("{ADD} 100.64.0.5:8770 16 {me} {VERSION}")]);
        assert_eq!(own.asked(), [safe_question(ASK_RENEW, &[&"1.1.9", &VERSION, &"100.64.0.5:8770"]), changed(&"100.64.0.5:8770".parse().unwrap())]);
        assert!(!worth_renewing() && there().unwrap().version == VERSION);
    }

    /// The way by hand in the guide names what is really made, and leaves the temperature service's file alone.
    #[test]
    fn the_readme_says_how_to_remove_it_by_hand() {
        let readme = include_str!("../README.md");
        let guide = include_str!("../docs/while-nobody-is-signed-in.md");
        let part = guide.split_once("\n### Remove the service by hand\n").unwrap().1.split("\n## ").next().unwrap();
        let service = unsafe { SERVICE.to_string() }.unwrap();
        for command in [format!("sc.exe stop {service}\n"), format!("sc.exe delete {service}\n"), format!("Remove-NetFirewallRule -DisplayName \"{RULE}\"\n"), format!("Remove-Item \"$env:ProgramFiles\\{}\\{FILE}\"\n", helper::FOLDER)] {
            assert_eq!(part.matches(&command).count(), 1, "{command}");
        }
        for text in [readme, guide, include_str!("../docs/processor-temperature.md"), include_str!("../docs/remove.md")] {
            assert!(!text.contains("Remove-Item -Recurse"), "it would take the other service's file too");
        }
        // The messages and the links of the program lead to these two headings, and from there to the guide.
        assert!(readme.contains("\n### While nobody is signed in\n") && readme.contains("(docs/while-nobody-is-signed-in.md#remove-the-service)"));
        assert!(guide.contains("\n## Remove the service\n") && readme.contains("\n## Processor temperature\n"));
        assert!(readme.contains("\"Start when I sign in\"") && !readme.contains("\"Start with Windows\""));
    }

    /// The guide names all that the service gives and says by whose limits "low" goes. A name that
    /// comes to the answer later has to be put here, on one side or the other.
    #[test]
    fn the_readme_names_all_that_the_service_gives() {
        let tools = include_str!("../docs/read-with-other-tools.md");
        let part = include_str!("../docs/while-nobody-is-signed-in.md").split_once("\n## What the service gives\n").unwrap().1.split("\n## ").next().unwrap();
        #[rustfmt::skip]
        let named = [
            ("version", "the program's version"), ("host", "the computer's name"), ("cpu", "the use of the processor"), ("ram", "the memory"), ("ramUsed", "the memory"),
            ("ramTotal", "the memory"), ("cpuHeat", "the temperatures"), ("gpu", "the graphics chip"), ("gpuUsed", "the graphics chip"), ("gpuTotal", "the graphics chip"),
            ("gpuHeat", "the temperatures"), ("gpuBuiltIn", "the graphics chip"), ("down", "the speed of the network"), ("up", "the speed of the network"),
            ("diskRead", "and the disks"), ("diskWrite", "and the disks"), ("processes", "how many processes run"), ("uptime", "how long the computer has been running"),
            ("restart", "whether a restart is waiting"), ("battery", "how full a battery is and whether it is plugged in"), ("drives", "the space on the drives"),
            ("blind", "It says too that it answers in place of the meters"), ("heatOff", "the temperatures"), ("at", ""),
        ];
        let missing = ["netTop", "disks", "arrays", "updates", "containers", "mac", "watts", "wattsFrom", "watched", "reach", "protection", "wear"];
        let mut all = Reader::open(Off(0));
        std::thread::sleep(SECOND);
        let now = all.second();
        crate::drives::look_for_room(&mut crate::drives::rooms());
        for (name, given) in crate::serve::promised::fields(&crate::share::told(&now)) {
            match named.iter().find(|n| n.0 == name) {
                Some((_, words)) => assert!(part.contains(words), "{name}: {words}"),
                None => assert!(missing.contains(&name.as_str()) && ["null", "[]"].contains(&given.as_str()), "{name} is given and not named: {given}"),
            }
        }
        for words in ["the power used, the waiting updates, the health of the disks, the wear of the battery, the top speed and what you have watched are missing", "If you hide one of them later, the service still gives it until it is moved or updated. The menu says so", "That stays so when the service is moved or updated"] {
            assert!(part.to_lowercase().contains(&words.to_lowercase()), "{words}");
        }
        let first = crate::drives::Limits::default();
        assert!(!first.both && part.contains(&format!("low below {}% or {} GB, and a battery at {}%", first.percent, first.gb, crate::warn::LOW.first)));
        // The page on the names at /now agrees with it.
        assert!(tools.contains(&format!("while nobody is signed in, below {}% or {} GB", first.percent, first.gb)));
        assert!(tools.contains("While nobody is signed in, a reading is also missing if it was turned off when [the service for that time](while-nobody-is-signed-in.md) was added, or when it was moved or updated later."));
    }

    /// The menu's lines are no wider than a small screen, in every language.
    #[test]
    fn the_menu_lines_fit_a_small_screen() {
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            let dc = CreateCompatibleDC(None);
            for lang in Lang::ALL {
                let font = CreateFontW(-12, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(lang.face()));
                let before = SelectObject(dc, font.into());
                for text in [LINE, OLDER, MORE, OLDER_MORE, ELSEWHERE, ELSEWHERE_OLDER, IN_STORE, LEFT] {
                    let words: Vec<u16> = lang.fill(text, &[&"[fd7a:115c:a1e0:ab12:1234:cd56:7890:1234]:65535"]).encode_utf16().collect();
                    let mut size = SIZE::default();
                    assert!(GetTextExtentPoint32W(dc, &words, &mut size).as_bool());
                    println!("{lang:?} {} {}", size.cx, String::from_utf16_lossy(&words));
                    // 1280 at 100%, or a full HD screen at 150%, less the room for the tick.
                    assert!(size.cx < 1200, "{lang:?} {}", size.cx);
                }
                SelectObject(dc, before);
                let _ = DeleteObject(font.into());
            }
            let _ = DeleteDC(dc);
        }
    }

    /// Every question and message of the service as Windows draws it, in six languages, on a desktop of its own that nobody
    /// sees: EARLY_PICTURES names the folder for them. No other program is started and each is closed with its No or its X.
    #[test]
    #[ignore = "writes pictures; set EARLY_PICTURES and run with --ignored --nocapture"]
    fn message_pictures() {
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::UI::WindowsAndMessaging::*;
        #[link(name = "user32")]
        extern "system" {
            fn PrintWindow(window: HWND, dc: HDC, flags: u32) -> i32;
            fn CreateDesktopW(name: PCWSTR, device: PCWSTR, mode: *const u8, flags: u32, access: u32, security: *const u8) -> isize;
            fn SetThreadDesktop(desktop: isize) -> i32;
        }
        let Ok(folder) = std::env::var("EARLY_PICTURES") else { return };
        unsafe {
            let desktop = CreateDesktopW(w!("HudPictures"), PCWSTR::null(), std::ptr::null(), 0, GENERIC_ALL.0, std::ptr::null());
            assert!(desktop != 0 && SetThreadDesktop(desktop) != 0);
            let (a, b) = ("100.100.100.100:65535", "[fd7a:115c:a1e0:ab12:1234:cd56:7890:1234]:65535");
            for lang in Lang::ALL {
                let ask = |text| lang.safe_question(text, &[&a, &b, &a]);
                let say = |text| lang.fill(text, &[&b]);
                let firewall = |text| lang.fill(text, &[&"Windows Defender Firewall"]);
                let all = [
                    ("add", ask(ASK_ADD), true), ("remove", ask(ASK_REMOVE), true), ("move", ask(ASK_MOVE), true), ("stop", ask(ASK_STOP), true),
                    ("renew", lang.safe_question(ASK_RENEW, &[&"1.2.0", &"1.3.0", &b]), true), ("stays", ask(STAYS), true), ("both", ask(BOTH_STAY), true),
                    ("added", say(ADDED), false), ("changed", say(CHANGED), false), ("removed", say(REMOVED), false),
                    ("not_added", say(NOT_ADDED), false), ("not_removed", say(NOT_REMOVED), false),
                    ("move_away", lang.safe_question(ASK_MOVE_AWAY, &[&a, &b, &"fd7a:115c:a1e0:ab12:1234:cd56:7890:1234"]), true), ("later", say(LATER), false), ("refused", say(REFUSED), false),
                    ("rest_stays", ask(REST_STAYS), true), ("anothers", say(ANOTHERS), false), ("no_firewall", firewall(NO_FIREWALL), false), ("rule_left", firewall(RULE_LEFT), false),
                ];
                for (name, text, question) in all {
                    let title = HSTRING::from(format!("Taskbar System HUD {name}"));
                    let shown = title.clone();
                    let box_open = std::thread::spawn(move || {
                        assert!(SetThreadDesktop(desktop) != 0);
                        MessageBoxW(None, &HSTRING::from(text), &shown, if question { MB_YESNO | MB_ICONQUESTION } else { MB_ICONINFORMATION })
                    });
                    let window = loop {
                        if let Ok(found) = FindWindowW(None, &title) {
                            break found;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    };
                    let mut r = RECT::default();
                    GetWindowRect(window, &mut r).unwrap();
                    let (w, h) = (r.right - r.left, r.bottom - r.top);
                    println!("{lang:?} {name}: {w} x {h}");
                    let row = (w * 3 + 3) & !3;
                    let take = || {
                        let screen = GetDC(None);
                        let dc = CreateCompatibleDC(Some(screen));
                        let into = CreateCompatibleBitmap(screen, w, h);
                        let before = SelectObject(dc, into.into());
                        PrintWindow(window, dc, 0);
                        SelectObject(dc, before);
                        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 24, ..Default::default() }, ..Default::default() };
                        let mut dots = vec![0u8; (row * h) as usize];
                        GetDIBits(dc, into, 0, h as u32, Some(dots.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
                        let _ = (DeleteObject(into.into()), DeleteDC(dc), ReleaseDC(None, screen));
                        dots
                    };
                    // Whole once it stays the same for half a second. The words are painted last.
                    let (mut dots, mut same) = (take(), 0);
                    for _ in 0..50 {
                        std::thread::sleep(Duration::from_millis(100));
                        let last = std::mem::replace(&mut dots, take());
                        same = if last == dots && dots.iter().filter(|d| **d == 0).count() < dots.len() / 8 { same + 1 } else { 0 };
                        if same == 5 {
                            break;
                        }
                    }
                    let size = 54 + dots.len() as u32;
                    let mut file = [&b"BM"[..], &size.to_le_bytes(), &[0; 4], &54u32.to_le_bytes(), &40u32.to_le_bytes(), &w.to_le_bytes(), &h.to_le_bytes(), &[1, 0, 24, 0], &[0; 24]].concat();
                    file.extend(dots);
                    std::fs::write(Path::new(&folder).join(format!("{name}_{lang:?}.bmp").to_lowercase()), file).unwrap();
                    // One with nothing but OK takes the X for it.
                    let (close, no) = if question { (WM_COMMAND, IDNO.0) } else { (WM_CLOSE, 0) };
                    let _ = PostMessageW(Some(window), close, WPARAM(no as usize), LPARAM(0));
                    let _ = box_open.join();
                }
            }
        }
    }

    /// The rule as Windows would get it. It is not given to Windows here.
    #[test]
    fn the_rule_opens_one_file_one_address_and_one_port() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = rule(Path::new("C:\\Program Files\\Taskbar System HUD\\x.exe"), added().address, networks(NET_FW_PROFILE2_PRIVATE.0, false)).unwrap();
            let text = |b: windows::core::Result<BSTR>| b.unwrap().to_string();
            assert_eq!((text(r.Name()), text(r.ApplicationName())), (RULE.into(), "C:\\Program Files\\Taskbar System HUD\\x.exe".into()));
            assert_eq!((r.Protocol().unwrap(), text(r.LocalPorts())), (6, "8770".into()));
            assert_eq!(text(r.LocalAddresses()).split('/').next(), Some("100.64.0.5"));
            assert_eq!((r.Direction().unwrap(), r.Action().unwrap(), r.Enabled().unwrap()), (NET_FW_RULE_DIR_IN, NET_FW_ACTION_ALLOW, VARIANT_TRUE));
            assert_eq!((r.Profiles().unwrap(), r.EdgeTraversal().unwrap()), (3, VARIANT_FALSE));
        }
        assert_eq!([networks(1, false), networks(2, false), networks(4, false), networks(6, false)], [3, 3, 7, 7]);
        assert_eq!([networks(1, true), networks(2, true), networks(4, true), networks(6, true)], [7; 4]);
    }

    /// Every account of a computer is in its group 513, whose number begins as a person's does.
    #[test]
    fn a_group_with_a_number_like_a_persons_is_known_as_one() {
        let me = crate::own::me().unwrap();
        let computer = me.rsplit_once('-').unwrap().0;
        assert!(!is_group(&me) && is_group(&format!("{computer}-513")));
        // Nobody's, and no number at all: Windows does not know them, and `person` has the last word.
        assert!(!is_group("S-1-5-21-1-2-3-1001") && !is_group("nobody"));
    }

    /// What the reader gives reads as another computer's, with every promised name; what is off is not there, and a
    /// temperature that is not known is not to be missed.
    #[test]
    fn what_is_read_before_sign_in_reads_as_another_computer() {
        let mut all = Reader::open(Off(0));
        std::thread::sleep(SECOND);
        let now = all.second();
        assert!(now.cpu.is_some() && now.ram_total.is_some() && now.processes.is_some(), "{now:?}");
        assert_eq!(now.heat_off, now.cpu_heat.is_none());
        let body = crate::share::told(&now);
        for name in crate::serve::promised::names() {
            assert!(body.contains(&format!("\"{name}\":")), "{name} in {body}");
        }
        let read = crate::other::read(body.as_bytes()).unwrap();
        assert_eq!(read.ram_total, now.ram_total);
        assert_eq!(read.more.heat_off, now.cpu_heat.is_none());
        assert!(read.more.uptime.is_some() && read.drives.disks.is_empty());
        assert_eq!(read.more.blind, [crate::more::NOT_SIGNED_IN]);
        let mut none = Reader::open(Off(Off::ALL));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(none.second(), Now { heat_off: true, ..Default::default() });
        // One without a temperature says that none is to be missed, although the person did not switch them off.
        assert!(crate::share::told(&Now { heat_off: true, ..now }).contains(r#""heatOff":true"#));
    }

    // The next two are run in programs of their own by the tests after them.

    fn told(name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    /// The service, with a lock and an address of the test's, under this account.
    #[test]
    #[ignore = "a part of other tests, which run it in a program of its own"]
    fn child_service() {
        let (Some(lock), Some(address)) = (told("HUD_TEST_LOCK"), told("HUD_TEST_ADDRESS")) else { return };
        let me = crate::own::me().unwrap();
        work(Added { address: address.parse().unwrap(), person: me.clone(), ..added() }, &lock, &me);
        std::thread::sleep(Duration::from_secs(told("HUD_TEST_SECONDS").unwrap().parse().unwrap()));
        assert_eq!(crate::trial::saves(), 0, "the service saved something");
    }

    /// The meters' sharing, which gives the port back after some seconds and lives on for as many.
    #[test]
    #[ignore = "a part of another test, which runs it in a program of its own"]
    fn child_meters() {
        let (Some(lock), Some(address)) = (told("HUD_TEST_LOCK"), told("HUD_TEST_ADDRESS")) else { return };
        let address: SocketAddr = address.parse().unwrap();
        let time = Duration::from_secs(told("HUD_TEST_SECONDS").unwrap().parse().unwrap());
        let mut turn = turn::Turn::new(&lock, &crate::own::me().unwrap());
        let began = Instant::now();
        let wanted = move |_: &mut _| crate::share::turn_at(&mut turn, Some(address).filter(|_| began.elapsed() < time), || Some(address));
        let handle = |s: &TcpStream| {
            let _ = crate::share::handle(s);
        };
        crate::serve::keep(crate::share::PACE, wanted, handle, |s| assert!(!matches!(s, crate::serve::Status::Cannot(..)), "{s:?}"));
        while began.elapsed() < time * 2 {
            std::thread::sleep(SECOND);
            crate::share::set(Now { cpu: Some(77.7), ..Default::default() });
        }
    }

    struct Other(Child);

    impl Other {
        fn start(test: &str, lock: &str, address: SocketAddr, seconds: u32) -> Other {
            let mut other = Command::new(std::env::current_exe().unwrap());
            other.args(["--exact", &format!("early::tests::{test}"), "--ignored"]);
            other.env("HUD_TEST_LOCK", lock).env("HUD_TEST_ADDRESS", address.to_string()).env("HUD_TEST_SECONDS", seconds.to_string());
            Other(other.spawn().unwrap())
        }
    }

    impl Drop for Other {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn place(of: &str) -> (String, SocketAddr) {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        (format!("Local\\hud-early-{of}-{}", std::process::id()), SocketAddr::new(IpAddr::from([127, 0, 0, 1]), port))
    }

    /// Who answers now: the meters or the service, or nobody.
    fn who(address: SocketAddr) -> Option<&'static str> {
        let patience = Some(Duration::from_secs(2));
        let mut s = TcpStream::connect_timeout(&address, Duration::from_millis(100)).ok()?;
        s.set_read_timeout(patience).ok()?;
        s.write_all(format!("GET /now HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes()).ok()?;
        let mut answer = String::new();
        s.read_to_string(&mut answer).ok()?;
        answer.starts_with("HTTP/1.1 200").then(|| if answer.contains(r#""cpu":77.7,"#) { "meters" } else { "service" })
    }

    /// Asks every 50 ms until this one answers, and gives the longest time without an answer on the way there.
    fn until(address: SocketAddr, whom: &str) -> Duration {
        let (began, mut last, mut longest) = (Instant::now(), Instant::now(), Duration::ZERO);
        loop {
            let answer = who(address);
            if answer.is_some() {
                longest = longest.max(last.elapsed());
                last = Instant::now();
            }
            if answer == Some(whom) {
                return longest;
            }
            assert!(began.elapsed() < Duration::from_secs(30), "no answer from the {whom}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The meters take the port from the service, give it back, take it again and are ended by force. It is two programs of
    /// one account here; between two accounts only a real computer can show it.
    #[test]
    fn the_port_is_handed_over_and_back() {
        let (lock, address) = place("over");
        let _service = Other::start("child_service", &lock, address, 120);
        until(address, "service");
        let mut meters = Other::start("child_meters", &lock, address, 6);
        let taken = until(address, "meters");
        let given = until(address, "service");
        meters.0.wait().unwrap();
        let mut meters = Other::start("child_meters", &lock, address, 60);
        let again = until(address, "meters");
        meters.0.kill().unwrap();
        let killed = until(address, "service");
        println!("without an answer: taken {taken:?}, given back {given:?}, taken again {again:?}, after the end {killed:?}");
        // A computer that watches keeps the last figures for five seconds, so neither shows there.
        assert!(taken.max(again) < Duration::from_secs(1), "{taken:?} {again:?}");
        assert!(given.max(killed) < Duration::from_secs(3), "{given:?} {killed:?}");
    }

    /// A program whose rights to write are cut down as Windows cuts down the service's (SERVICE_SID_TYPE_RESTRICTED): only what
    /// is open to everyone, or to a service number of its own, can be written. Under this account; the service's own account
    /// has fewer rights still, which only a real computer shows.
    struct Restricted(windows::Win32::System::Threading::PROCESS_INFORMATION);

    impl Restricted {
        fn start(test: &str, lock: &str, address: SocketAddr, seconds: u32) -> Restricted {
            use windows::Win32::Security::*;
            use windows::Win32::System::Threading::*;
            let exe = std::env::current_exe().unwrap();
            let mut command: Vec<u16> = format!("\"{}\" --exact early::tests::{test} --ignored\0", exe.display()).encode_utf16().collect();
            let own = [("HUD_TEST_LOCK".to_string(), lock.to_string()), ("HUD_TEST_ADDRESS".into(), address.to_string()), ("HUD_TEST_SECONDS".into(), seconds.to_string())];
            let around: Vec<u16> = std::env::vars().chain(own).flat_map(|(n, v)| format!("{n}={v}\0").encode_utf16().collect::<Vec<_>>()).chain([0]).collect();
            unsafe {
                let sid = |text: &str| {
                    let mut sid = PSID::default();
                    ConvertStringSidToSidW(&HSTRING::from(text), &mut sid).unwrap();
                    SID_AND_ATTRIBUTES { Sid: sid, Attributes: 0 }
                };
                let (mut mine, mut cut) = (HANDLE::default(), HANDLE::default());
                OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut mine).unwrap();
                let (mut groups, mut size) = (vec![0u64; 4096], 0);
                GetTokenInformation(mine, TokenGroups, Some(groups.as_mut_ptr() as *mut _), 32_768, &mut size).unwrap();
                let groups = groups.as_ptr() as *const TOKEN_GROUPS;
                let groups = std::slice::from_raw_parts(&raw const (*groups).Groups as *const SID_AND_ATTRIBUTES, (*groups).GroupCount as usize);
                const LOGON: u32 = 0xC000_0000;
                let session = groups.iter().find(|g| g.Attributes & LOGON == LOGON).unwrap().Sid;
                // The four that Windows' page on this setting names: everyone, this sign-in, "write restricted", and a number
                // as a service of its own has.
                let only = [sid("S-1-1-0"), SID_AND_ATTRIBUTES { Sid: session, Attributes: 0 }, sid("S-1-5-33"), sid("S-1-5-80-1-2-3-4-5")];
                CreateRestrictedToken(mine, WRITE_RESTRICTED | DISABLE_MAX_PRIVILEGE, None, None, Some(&only), &mut cut).unwrap();
                let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
                let mut child = PROCESS_INFORMATION::default();
                let flags = CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW;
                CreateProcessAsUserW(Some(cut), None, Some(PWSTR(command.as_mut_ptr())), None, None, false, flags, Some(around.as_ptr() as *const _), None, &start, &mut child).unwrap();
                let _ = (CloseHandle(mine), CloseHandle(cut));
                Restricted(child)
            }
        }
    }

    impl Restricted {
        fn ended(&self) -> Option<u32> {
            let mut code = 0;
            unsafe { windows::Win32::System::Threading::GetExitCodeProcess(self.0.hProcess, &mut code).unwrap() };
            (code != 259).then_some(code)
        }
    }

    impl Drop for Restricted {
        fn drop(&mut self) {
            use windows::Win32::System::Threading::{TerminateProcess, WaitForSingleObject};
            unsafe {
                let _ = TerminateProcess(self.0.hProcess, 1);
                WaitForSingleObject(self.0.hProcess, 5000);
                let _ = (CloseHandle(self.0.hThread), CloseHandle(self.0.hProcess));
            }
        }
    }

    /// With those few rights it makes the lock where services and people share one, reads, answers and gives way; also when it
    /// is started again while the meters hold the lock that an earlier one made.
    #[test]
    fn the_service_needs_no_right_to_write() {
        let (lock, address) = place("few");
        let lock = lock.replace("Local\\", "Global\\");
        let service = Restricted::start("child_service", &lock, address, 120);
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(service.ended(), None, "ended by itself");
        until(address, "service");
        let meters = Other::start("child_meters", &lock, address, 60);
        until(address, "meters");
        drop(service);
        let _service = Restricted::start("child_service", &lock, address, 120);
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(who(address), Some("meters"));
        drop(meters);
        until(address, "service");
        let _meters = Other::start("child_meters", &lock, address, 60);
        until(address, "meters");
    }

    /// What this account can read with those few rights: the drives, the disks' health, the counters and the graphics.
    #[test]
    #[ignore = "reads this computer; run with --ignored --nocapture"]
    fn live_few_rights() {
        let ask = |address: SocketAddr| {
            until(address, "service");
            std::thread::sleep(Duration::from_secs(15));
            let mut s = TcpStream::connect(address).unwrap();
            s.write_all(format!("GET /now HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes()).unwrap();
            let mut answer = String::new();
            s.read_to_string(&mut answer).unwrap();
            answer.split_once("\r\n\r\n").unwrap().1.to_string()
        };
        let (lock, address) = place("few");
        let few = Restricted::start("child_service", &lock, address, 60);
        println!("few rights: {}", ask(address));
        drop(few);
        let (lock, address) = place("all");
        let _all = Other::start("child_service", &lock, address, 60);
        println!("all rights: {}", ask(address));
    }

    /// The whole service, for more than ten rounds, in a program that does nothing else.
    #[test]
    fn the_service_saves_nothing() {
        let (lock, address) = place("saves");
        let mut service = Other::start("child_service", &lock, address, 13);
        until(address, "service");
        assert!(service.0.wait().unwrap().success());
    }

    #[test]
    #[ignore = "reads this computer; run with --ignored --nocapture"]
    fn live_early() {
        println!("there {:?}, trace {}, me {:?}, line {:?}", there(), trace(), crate::own::me(), line(None));
        let mut reader = Reader::open(Off(0));
        for _ in 0..3 {
            std::thread::sleep(SECOND);
            println!("{:?} {:?}", reader.second(), crate::more::latest());
        }
    }
}
