//! Alerts on a phone. When something needs a look (alert.rs), a short line goes to the ntfy address in the settings,
//! and the ntfy app on the phone shows it. It is off until the person gives an address, and it sends nothing but those
//! lines. An http:// address, such as a server of one's own on the home network or Tailscale, is spoken to directly; an
//! https:// one goes through Windows' own web client, or on Linux through curl, which check the server's certificate.
//!
//! Both programs tell of their own computer, and of a listed one that stops answering, which cannot tell so itself; the
//! rest of what the others report is told only if the person asks for it, since they may send alerts of their own.

#[cfg(unix)]
use crate::linux::tool;
use crate::alert::{causes, say, Cause, Facts, Held, Watch};
use crate::lang::{fill, tr};
#[cfg(any(unix, test))]
use crate::other::Seen;
use crate::warn::Sort;
use crate::Name;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
#[cfg(any(unix, test))]
use crate::{drives::Drives, more::More};

pub const ADDRESS: Name = name!("AlertAddress");
pub const TOKEN: Name = name!("AlertToken");
/// Whether the phone also hears what the other computers in the list report.
#[cfg(windows)]
const OTHERS: Name = name!("AlertPhoneOthers");
#[cfg(unix)]
const OTHERS: Name = name!("AlertOthers");
/// Sends one line, to try the address: --test-alert.
#[cfg(unix)]
pub const TEST: &str = "--test-alert";
/// Asks for the access token and keeps it apart from the settings file: --alert-token.
#[cfg(unix)]
pub const GIVE_TOKEN: &str = "--alert-token";
/// Where that is, beside the settings. Only root and the program's own account can read it.
#[cfg(unix)]
const TOKEN_FILE: &str = "alert-token";
/// Whether the person was told that the token could not be opened.
#[cfg(windows)]
const TOLD_SHUT: Name = name!("AlertTokenShutTold");
const LONGEST: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(60);
/// A line that could not be sent for this long is no longer news. It is dropped, and its cause is told afresh, with
/// the figures of then, if it still stands.
const OLD: Duration = Duration::from_secs(6 * 3600);
pub const MOST_WAITING: usize = 30;
/// What was told, kept so that a start of the program does not tell it all again: beside the log on Linux.
#[cfg(unix)]
const KEPT: &str = "alerts.state";
#[cfg(windows)]
const KEPT: Name = name!("AlertsSent");
/// A temperature this high is red: 3 degrees below the usual limit of 95 (heat.rs on Windows).
#[cfg(any(unix, test))]
pub const RED: f64 = 92.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    secure: bool,
    /// As written in a Host line, with the port if one was given.
    authority: String,
    host: String,
    port: u16,
    path: String,
}

impl Address {
    /// Reads http://100.64.0.5:8090/hud-x7k2m9: a server, perhaps a port, and a channel. Only letters, digits and the
    /// marks such an address needs are taken, so nothing in it can reach beyond it.
    pub fn read(text: &str) -> Option<Address> {
        let text = text.trim();
        let (secure, rest) = match (text.strip_prefix("https://"), text.strip_prefix("http://")) {
            (Some(r), _) => (true, r),
            (_, Some(r)) => (false, r),
            _ => return None,
        };
        let (authority, path) = rest.split_once('/')?;
        let path = path.trim_end_matches('/');
        let channel = path.rsplit('/').next()?;
        let plain = |t: &str, more: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
        if !plain(channel, "-_") || channel.len() > 64 || !plain(path, "-_/.~") || path.contains("//") {
            return None;
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(inside) => {
                let (host, after) = inside.split_once(']')?;
                if !plain(host, ":.") {
                    return None;
                }
                (host, if after.is_empty() { None } else { Some(after.strip_prefix(':')?) })
            }
            None => {
                let (host, port) = authority.split_once(':').map_or((authority, None), |(h, p)| (h, Some(p)));
                if !plain(host, "-.") {
                    return None;
                }
                (host, port)
            }
        };
        let port = match port {
            Some(p) => p.parse::<u16>().ok().filter(|p| *p > 0)?,
            None if secure => 443,
            None => 80,
        };
        Some(Address { secure, authority: authority.to_string(), host: host.to_string(), port, path: format!("/{path}") })
    }

    /// The server without the channel, in one way however it was written.
    pub fn server(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.to_ascii_lowercase() };
        format!("{}://{host}:{}", if self.secure { "https" } else { "http" }, self.port)
    }
}

/// Only what a token is made of, so that it cannot end its line and begin another.
pub fn token(text: Option<String>) -> Option<String> {
    text.filter(|t| t.len() <= 200 && t.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !t.is_empty())
}

fn headers(token: Option<&str>) -> Vec<(&'static str, String)> {
    let mut all = vec![("Title", "Taskbar System HUD".to_string()), ("Tags", "warning".to_string())];
    if let Some(t) = token {
        all.push(("Authorization", format!("Bearer {t}")));
    }
    all
}

/// Sends one line. Says why if it could not.
pub fn send(to: &Address, token: Option<&str>, line: &str) -> Result<(), String> {
    let status = if to.secure { send_secure(to, token, line)? } else { send_plain(to, token, line)? };
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(fill("the server refused it ({0}); it may need an access token", &[&status])),
        _ => Err(fill("the server did not accept it (code {0})", &[&status])),
    }
}

fn send_plain(to: &Address, token: Option<&str>, line: &str) -> Result<u16, String> {
    let why = |e: std::io::Error| e.to_string();
    let mut last = tr("no server with that name was found").to_string();
    let mut stream = None;
    for at in (to.host.as_str(), to.port).to_socket_addrs().map_err(why)? {
        match TcpStream::connect_timeout(&at, LONGEST) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let mut stream = stream.ok_or(last)?;
    stream.set_read_timeout(Some(LONGEST)).map_err(why)?;
    stream.set_write_timeout(Some(LONGEST)).map_err(why)?;
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n",
        to.path,
        to.authority,
        line.len()
    );
    for (name, value) in headers(token) {
        head += &format!("{name}: {value}\r\n");
    }
    stream.write_all(format!("{head}\r\n{line}").as_bytes()).map_err(why)?;
    let mut start = Vec::new();
    stream.take(64).read_to_end(&mut start).map_err(why)?;
    let text = String::from_utf8_lossy(&start);
    let status = text.strip_prefix("HTTP/1.").and_then(|r| r.split(' ').nth(1)).and_then(|s| s.trim().parse().ok());
    status.ok_or_else(|| tr("what answered at that address is not a web server").to_string())
}

#[cfg(windows)]
fn send_secure(to: &Address, token: Option<&str>, line: &str) -> Result<u16, String> {
    crate::speed::post(&to.host, to.port, &to.path, &headers(token), line).ok_or_else(|| tr("the server did not answer, or Windows does not trust its certificate").to_string())
}

/// What curl is told, on its standard input and not on its command line, which others on the computer could read.
#[cfg(unix)]
fn curl_words(to: &Address, token: Option<&str>, line: &str) -> String {
    let quoted = |t: &str| format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"));
    let mut words = format!("url = {}\ndata-raw = {}\n", quoted(&format!("https://{}{}", to.authority, to.path)), quoted(line));
    for (name, value) in headers(token) {
        words += &format!("header = {}\n", quoted(&format!("{name}: {value}")));
    }
    words + "header = \"Content-Type: text/plain; charset=utf-8\"\n"
}

#[cfg(unix)]
fn send_secure(to: &Address, token: Option<&str>, line: &str) -> Result<u16, String> {
    if tool::find("curl").is_none() {
        return Err("an https address needs the program curl, which is not installed".into());
    }
    let args = ["-q", "-s", "--proto", "=https", "--max-time", "20", "-o", "/dev/null", "-w", "%{http_code}", "-K", "-"];
    let (code, out) = tool::ask("curl", &args, &curl_words(to, token, line), Duration::from_secs(30)).ok_or("curl did not finish")?;
    if code != 0 {
        return Err(format!("curl could not reach the server (error {code} of curl)"));
    }
    String::from_utf8_lossy(&out).trim().parse().map_err(|_| "curl gave no answer".to_string())
}

#[cfg(unix)]
fn setting(name: Name) -> Option<String> {
    crate::linux::setting(name)
}

#[cfg(windows)]
pub fn setting(name: Name) -> Option<String> {
    Some(crate::remote::read_text(name)).filter(|t| !t.is_empty())
}

pub fn others_too() -> bool {
    crate::read_number(crate::OWN_KEY, OTHERS) == Some(1)
}

/// The access token cannot be read here: it is locked to another account or computer, or is another's file.
#[derive(Debug, PartialEq)]
pub struct Shut;

/// What was found in a token's place, if it can be one. Anything else is no reason to send without a token.
fn fit(found: Option<String>) -> Result<Option<String>, Shut> {
    found.map(|t| token(Some(t)).ok_or(Shut)).transpose()
}

/// The access token for the address in the settings, if there is one.
#[cfg(windows)]
pub fn kept_token() -> Result<Option<String>, Shut> {
    use crate::locked::{open, Kept};
    match open(&crate::remote::read_long_text(TOKEN).unwrap_or_default()) {
        Kept::Nothing => Ok(None),
        Kept::Plain(text) => fit(Some(text)),
        // The address that it is for is locked with it, so that no other server gets it.
        Kept::Opened(text) => match text.split_once('\n') {
            Some((address, token)) if address == setting(ADDRESS).unwrap_or_default().trim() => fit(Some(token.into())),
            _ => Err(Shut),
        },
        Kept::Shut => Err(Shut),
    }
}

/// A token as it is kept: with the address that it is for, locked to the person's account.
#[cfg(windows)]
fn locked_for(address: &str, token: &str) -> Option<String> {
    crate::locked::lock(&format!("{}\n{token}", address.trim()))
}

/// Saves both. The token goes with its address, so between the two saves, or if the second fails, nothing is sent: neither
/// the new token to the old server nor a line without one. Where Windows does not lock or save, all is as it was.
#[cfg(windows)]
pub fn save(address: &str, token: &str) -> bool {
    use crate::remote::{read_long_text, save_text};
    let Some(kept) = (if token.is_empty() { Some(String::new()) } else { locked_for(address, token) }) else { return false };
    let mut both = [(TOKEN, kept.as_str()), (ADDRESS, address)];
    if token.is_empty() {
        both.reverse();
    }
    let before = read_long_text(both[0].0).unwrap_or_default();
    if !save_text(both[0].0, both[0].1) {
        return false;
    }
    let saved = save_text(both[1].0, both[1].1);
    if !saved {
        let _ = save_text(both[0].0, &before);
    }
    if saved && crate::read_number(crate::OWN_KEY, TOLD_SHUT) == Some(1) {
        let _ = crate::save_number(TOLD_SHUT, 0);
    }
    saved
}

/// At a start of the meters: locks a token that a trial copy of 1.2.0 wrote as plain text, in its place. Gives what to tell the
/// person, once, if a locked one cannot be opened.
#[cfg(windows)]
fn look_at_token() -> Option<&'static str> {
    use crate::locked::{open, Kept};
    match open(&crate::remote::read_long_text(TOKEN)?) {
        Kept::Plain(text) => {
            if let Some(locked) = locked_for(&setting(ADDRESS).unwrap_or_default(), &text) {
                let _ = crate::remote::save_text(TOKEN, &locked);
            }
            None
        }
        Kept::Shut if setting(ADDRESS).is_some() && crate::read_number(crate::OWN_KEY, TOLD_SHUT) != Some(1) && crate::save_number(TOLD_SHUT, 1) => {
            Some(tr("No alerts are sent to your phone, because the saved access token cannot be read on this computer. Please type it again under Phone in Settings."))
        }
        _ => None,
    }
}

/// The access token for the server of this address, if there is one.
#[cfg(unix)]
fn kept_token(to: &Address) -> Result<Option<String>, Shut> {
    crate::linux::home().map_or(Ok(None), |home| token_for(&home, setting(TOKEN), to))
}

#[cfg(unix)]
fn token_for(home: &std::path::Path, in_settings: Option<String>, to: &Address) -> Result<Option<String>, Shut> {
    bind(home, to);
    let own_file = home.join(TOKEN_FILE).exists();
    let kept = token_in(home, in_settings)?;
    // One in its own file that could not be bound just now stays here, since the next server would get it too.
    kept.map(|(token, server)| if server.map_or(!own_file, |s| s == to.server()) { Ok(token) } else { Err(Shut) }).transpose()
}

/// The token in its own file and the server that it was given for, else the one in the settings file, where every account here
/// can read it. That one stands beside its address, and no server is known for it.
#[cfg(unix)]
fn token_in(home: &std::path::Path, in_settings: Option<String>) -> Result<Option<(String, Option<String>)>, Shut> {
    let (found, server) = match read_itself(&home.join(TOKEN_FILE)) {
        Ok(text) => {
            let text = text.trim();
            let (token, server) = text.split_once('\n').map_or((text, None), |(token, server)| (token, Some(server.to_string())));
            (Some(token.to_string()), server)
        }
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => (in_settings, None),
        Err(_) => return Err(Shut),
    };
    Ok(fit(found)?.map(|token| (token, server)))
}

/// The text of a file that is one itself. The service's account may write in its folder, and `sudo ... --test-alert` reads there as the
/// administrator: a link would give it any file of the computer to send, and a pipe would keep it waiting.
#[cfg(unix)]
fn read_itself(file: &std::path::Path) -> std::io::Result<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let mut text = String::new();
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(file)?.read_to_string(&mut text)?;
    Ok(text)
}

/// What the token's file holds: the token, and below it the server that it is for, once there is one.
#[cfg(unix)]
fn with_server(token: &str, to: Option<&Address>) -> String {
    to.map_or(token.to_string(), |to| format!("{token}\n{}", to.server()))
}

/// A token that was given before there was an address belongs to the first server that it goes to.
#[cfg(unix)]
fn bind(home: &std::path::Path, to: &Address) {
    if let (true, Ok(Some((token, None)))) = (home.join(TOKEN_FILE).exists(), token_in(home, None)) {
        let _ = keep_token(home, Some(&with_server(&token, Some(to))));
    }
}

/// This program with a choice, as it works for the folder that it looks in: the service's is the administrator's to write, and
/// any other is that of a copy that a person runs without the service.
#[cfg(unix)]
fn command(home: &std::path::Path, choice: &str) -> String {
    if home == std::path::Path::new(crate::linux::SYSTEM_HOME) {
        format!("sudo {} {choice}", crate::linux::PROGRAM)
    } else {
        format!("{} {choice}", crate::linux::myself())
    }
}

/// Why the token cannot be used, and what to do.
#[cfg(unix)]
fn why_shut(home: &std::path::Path, to: &Address) -> String {
    let file = home.join(TOKEN_FILE);
    if let Ok(Some((_, Some(server)))) = token_in(home, None) {
        return format!("The access token was given for {server}, so it is not sent to {}. Do this:\n1. Use {}\n2. Type the token of the new server. If it needs none, press only Enter.", to.server(), command(home, GIVE_TOKEN));
    }
    if let Ok(Some((_, None))) = token_in(home, None) {
        return format!("The program could not save in {} which server the access token is for ({}), so it does not send the token. The disk may be full. If so, please free some space. Alerts are sent as soon as the program can write there.", file.display(), to.server());
    }
    match std::fs::read_to_string(&file) {
        Ok(_) => format!("The access token in {} cannot be used. Please give it again with: {}", file.display(), command(home, GIVE_TOKEN)),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => {
            format!("What stands after {TOKEN} in the settings is not an access token. An access token can contain only letters, digits, dots, hyphens and underscores. Please check it.")
        }
        Err(why) => format!("This account cannot read the access token in {} ({why}). To test the alerts, use: {}", file.display(), command(home, TEST)),
    }
}

/// Said before anything is asked or sent, where this folder is not one that the program runs with, or not this account's to
/// write in. `sudo` is whether the person put that in front.
#[cfg(unix)]
fn not_here(home: &std::path::Path, choice: &str, sudo: bool, writes: bool) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let here = home.display();
    if !home.join(crate::linux::SETTINGS).exists() {
        let what_to_do = if sudo {
            format!("With sudo, the program looks there and not in your own folder. If you run the program yourself, without the service, leave sudo out: {} {choice}", crate::linux::myself())
        } else {
            "Do this:\n1. Start the program once. It makes them when it starts.\n2. Try again.".into()
        };
        return Some(format!("There are no settings of this program in {here}. {what_to_do}"));
    }
    let name = std::ffi::CString::new(home.as_os_str().as_bytes()).ok()?;
    let may = unsafe { libc::access(name.as_ptr(), libc::W_OK) } == 0;
    (writes && !may).then(|| format!("This account is not allowed to write in {here}, where the program keeps the token. Use: sudo {} {choice}", crate::linux::myself()))
}

/// The folder that a choice from the command line is for, or what to say in its place.
#[cfg(unix)]
fn folder_for(choice: &str, writes: bool) -> Result<std::path::PathBuf, String> {
    let home = crate::linux::home().ok_or("The program does not know which folder to look in, because HOME is not set. Do this:\n1. Set HOME.\n2. Try again.")?;
    let sudo = unsafe { libc::geteuid() } == 0 && std::env::var_os("SUDO_USER").is_some();
    not_here(&home, choice, sudo, writes).map_or(Ok(home), Err)
}

/// Writes the token to its file, for the owner of the folder alone, who is the program's own account, and root. None takes the
/// file away.
#[cfg(unix)]
fn keep_token(home: &std::path::Path, token: Option<&str>) -> std::io::Result<()> {
    use std::os::unix::fs::{fchown, MetadataExt, OpenOptionsExt};
    let file = home.join(TOKEN_FILE);
    let Some(token) = token else {
        return std::fs::remove_file(file).or_else(|why| if why.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(why) });
    };
    let part = home.join(format!("{TOKEN_FILE}.part"));
    let _ = std::fs::remove_file(&part);
    // Closed to all others before a letter of it is written.
    let mut new = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&part)?;
    let of = std::fs::metadata(home)?;
    if unsafe { libc::geteuid() } == 0 {
        fchown(&new, Some(of.uid()), Some(of.gid()))?;
    }
    new.write_all(token.as_bytes())?;
    new.sync_all()?;
    std::fs::rename(&part, file)
}

/// The line that was typed, or none where the input ended before one: Ctrl+D.
#[cfg(unix)]
fn line_in(mut input: impl std::io::BufRead) -> std::io::Result<Option<String>> {
    let mut line = String::new();
    let read = input.read_line(&mut line)?;
    Ok((read > 0).then(|| line.trim().to_string()))
}

/// Reads a line from the terminal without showing it there.
#[cfg(unix)]
fn hidden_line() -> std::io::Result<Option<String>> {
    unsafe {
        let mut before: libc::termios = std::mem::zeroed();
        let terminal = libc::tcgetattr(0, &mut before) == 0;
        if terminal {
            let hidden = libc::termios { c_lflag: before.c_lflag & !libc::ECHO, ..before };
            libc::tcsetattr(0, libc::TCSAFLUSH, &hidden);
        }
        let line = line_in(std::io::stdin().lock());
        if terminal {
            libc::tcsetattr(0, libc::TCSAFLUSH, &before);
            println!();
        }
        line
    }
}

/// What to keep by what was typed: a token, or none in its place. Or what to say, and nothing is changed.
#[cfg(unix)]
fn given(line: std::io::Result<Option<String>>) -> Result<Option<String>, String> {
    match line {
        Ok(None) => Err("Nothing was typed, so nothing was changed.".into()),
        Ok(Some(line)) if line.is_empty() => Ok(None),
        Ok(line) => fit(line).map_err(|_| "An access token can contain only letters, digits, dots, hyphens and underscores. Nothing was changed. Please try again.".into()),
        Err(why) => Err(format!("What you typed could not be read: {why}. Nothing was changed.")),
    }
}

/// Asks for the token and keeps it.
#[cfg(unix)]
pub fn give_token() -> i32 {
    let home = match folder_for(GIVE_TOKEN, true) {
        Ok(home) => home,
        Err(why) => {
            eprintln!("{why}");
            return 1;
        }
    };
    println!("1. Type the access token of your ntfy server. It is not shown while you type.\n2. Press Enter.\nTo remove the token that is saved, press only Enter. To change nothing, press Ctrl+D.");
    let given = match given(hidden_line()) {
        Ok(given) => given,
        Err(why) => {
            eprintln!("{why}");
            return 1;
        }
    };
    let to = setting(ADDRESS).and_then(|a| Address::read(&a));
    if let Err(why) = keep_token(&home, given.as_deref().map(|t| with_server(t, to.as_ref())).as_deref()) {
        eprintln!("The access token could not be saved in {}: {why}.", home.display());
        return 1;
    }
    match given {
        Some(_) => {
            println!("The access token is saved in {}. Only root and the program's own account can read it.", home.join(TOKEN_FILE).display());
            match to {
                Some(to) => println!("It is sent only to {}. If you change to another server, give the token again.", to.server()),
                None => println!("The settings have no {ADDRESS} yet that the program can use. The token will belong to the first server that you put there."),
            }
        }
        None => println!("There is no access token in {} now.", home.join(TOKEN_FILE).display()),
    }
    if setting(TOKEN).is_some() {
        println!("An access token stands in the settings file, where others can read it. Please empty the line {TOKEN} there.");
    }
    0
}

#[cfg(windows)]
pub fn save_others_too(on: bool) -> bool {
    crate::save_number(OTHERS, on as u32)
}

/// The address as it is in the settings now, with its token, if it can be used. While there is a token that cannot be read
/// nothing is, so that no line goes out without it.
fn usable() -> Option<(Address, Option<String>)> {
    let written = setting(ADDRESS)?;
    let address = Address::read(&written)?;
    #[cfg(windows)]
    let token = kept_token().ok()?;
    #[cfg(unix)]
    let token = kept_token(&address).ok()?;
    let found = (address, token);
    // Both were saved anew between the two readings, so that the token may be another address's.
    (setting(ADDRESS)? == written).then_some(found)
}

/// The same, and says once why one cannot be used. Settings on Windows does not save such a one.
#[cfg(unix)]
fn wanted(told: &mut Option<String>) -> Option<(Address, Option<String>)> {
    let written = setting(ADDRESS)?;
    let address = Address::read(&written);
    if address.is_none() && told.as_deref() != Some(&written) {
        eprintln!("{ADDRESS} = {written} is not an address with a channel, such as http://100.64.0.5:8090/hud-x7k2m9, so no alerts are sent.");
        *told = Some(written);
    }
    let address = address?;
    match kept_token(&address) {
        Ok(token) => {
            *told = None;
            Some((address, token))
        }
        Err(Shut) => {
            let this = format!("{TOKEN_FILE} {}", address.server());
            if told.as_deref() != Some(&this) {
                eprintln!("No alerts are sent. {}", why_shut(&crate::linux::home()?, &address));
                *told = Some(this);
            }
            None
        }
    }
}

/// This computer's name, as the phone shows it.
#[cfg(unix)]
pub fn host() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| crate::detail::tidy(&h)).unwrap_or_default()
}

#[cfg(windows)]
pub fn host() -> String {
    std::env::var("COMPUTERNAME").map(|n| crate::detail::tidy(&n).to_ascii_lowercase()).unwrap_or_else(|_| tr("This computer").into())
}

struct Line {
    text: String,
    /// The cause it tells of (alert.rs).
    key: u64,
    owner: u64,
    sort: Sort,
    since: Instant,
    /// On Linux, of a computer that is silent: its name, and for how many seconds.
    silent: Option<(String, u64)>,
    /// Something more was told of it since it was last handed to the server.
    news: bool,
    /// It waits for another computer that fell silent within a minute of it and is not due yet, so that one line does for both.
    held: bool,
}

/// How far apart two computers may fall silent and still be told in one line, in seconds.
const TOGETHER: u64 = 60;

/// The name of a silent computer, and for how long it has been that. On Windows each has a line of its own.
fn silence(h: &Held, facts: &[Facts]) -> Option<(String, u64)> {
    match &h.cause {
        Cause::Silent(at, name) if cfg!(unix) => Some((name.clone(), facts.get(*at)?.silent?.seconds)),
        _ => None,
    }
}

/// The names of the computers in the list, if all of them fell silent within a minute of each other and none answers: then
/// it is this computer's own network that is likely to be gone. One that may be off, or has not answered since the start,
/// says nothing by its silence.
#[cfg(any(unix, test))]
fn outage(listed: &[Seen]) -> Option<Vec<String>> {
    let silent: Vec<(&Seen, u64)> = listed.iter().filter(|s| !s.may_be_off).filter_map(|s| Some((s, s.quiet?.seconds))).collect();
    let (first, last) = (silent.iter().map(|s| s.1).max()?, silent.iter().map(|s| s.1).min()?);
    let all = silent.len() > 1 && first - last <= TOGETHER && listed.iter().all(|s| s.reading.is_none());
    all.then(|| silent.iter().map(|s| s.0.name.clone()).collect())
}

/// "desk, attic and den". What Linux sends is in English.
fn joined(names: &[&str]) -> String {
    match names {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// The lines that wait to be sent, and what has become of the others.
#[derive(Default)]
struct Queue {
    lines: VecDeque<Line>,
    /// The computers that are silent, while that is all of them (see outage).
    outage: Option<Vec<String>>,
    /// The causes whose lines were dropped.
    lost: Vec<u64>,
    /// A line was sent since the last look.
    sent: bool,
}

type Waiting = Arc<(Mutex<Queue>, Condvar)>;

/// Watches what holds and hands what needs a look to a thread of its own, so that a server that does not answer never
/// holds up the readings. What it told is its own, apart from the notices of Windows.
pub struct Phone {
    host: String,
    watch: Watch,
    started: Instant,
    waiting: Waiting,
    #[cfg(unix)]
    told: Option<String>,
    /// A test goes by the first values, or by those it sets, whatever is set on the computer it runs on.
    #[cfg(test)]
    rules: crate::warn::Rules,
}

impl Phone {
    pub fn start() -> Phone {
        let waiting: Waiting = Default::default();
        let for_sender = waiting.clone();
        std::thread::spawn(move || sender(&for_sender));
        #[cfg(unix)]
        let kept = crate::linux::home().and_then(|h| std::fs::read_to_string(h.join(KEPT)).ok()).unwrap_or_default();
        #[cfg(windows)]
        let kept = crate::remote::read_long_text(KEPT).unwrap_or_default();
        #[cfg(windows)]
        crate::alert::tell(look_at_token().map(String::from).into_iter().collect());
        #[cfg(unix)]
        if let Some(home) = crate::linux::home().filter(|h| setting(TOKEN).is_some_and(|open| token_in(h, Some(open.clone())).is_ok_and(|kept| kept.is_some_and(|kept| kept.0 == open)))) {
            eprintln!("The access token stands in the settings file under {TOKEN}, where others with an account on this computer can read it. To keep it from them:\n1. Use {}\n2. Empty that line.", command(&home, GIVE_TOKEN));
        }
        Phone { watch: Watch::from_kept(&kept, 0, crate::dates::now()), waiting, ..Phone::silent(host()) }
    }

    /// One that sends nothing and remembers nothing yet.
    fn silent(host: String) -> Phone {
        Phone {
            host,
            watch: Watch::default(),
            started: Instant::now(),
            waiting: Default::default(),
            #[cfg(unix)]
            told: None,
            #[cfg(test)]
            rules: Default::default(),
        }
    }

    /// Called every few seconds with the temperatures now and the computers in the list. Without an address that can be
    /// used nothing is told, so that all that stands is told once there is one.
    #[cfg(unix)]
    pub fn look(&mut self, cpu_heat: Option<f64>, gpu_heat: Option<f64>, listed: &[Seen]) {
        if wanted(&mut self.told).is_none() {
            return;
        }
        let clock = self.started.elapsed().as_secs();
        self.hand_over_all(clock, cpu_heat, gpu_heat, &crate::drives::latest(), &crate::more::latest(), listed, others_too());
        self.keep(clock);
    }

    /// Called every few seconds with the computers as the notices look at them, this one first, and what nothing is
    /// known of now (`alert::not_known`). `board` knows what was dismissed in the panel, of which nothing is sent.
    #[cfg(windows)]
    pub fn look(&mut self, facts: Vec<Facts>, away: &[u64], board: &crate::dismiss::Board) {
        if usable().is_none() {
            return;
        }
        let clock = self.started.elapsed().as_secs();
        self.look_at(clock, facts, away, others_too(), board);
        self.keep(clock);
    }

    #[cfg(windows)]
    fn look_at(&mut self, clock: u64, mut facts: Vec<Facts>, away: &[u64], others: bool, board: &crate::dismiss::Board) {
        // On the phone "This computer" would not say which.
        if let Some(own) = facts.first_mut() {
            own.name = self.host.clone();
        }
        let mut holding = causes(&facts);
        board.mark(&mut holding);
        holding.retain(|h| for_the_phone(h, others));
        self.take(clock, &holding, away, &facts, others);
    }

    fn keep(&mut self, clock: u64) {
        let pending: Vec<u64> = self.waiting.0.lock().unwrap().lines.iter().map(|l| l.key).collect();
        let Some(text) = self.watch.to_keep(clock, crate::dates::now(), &pending) else { return };
        #[cfg(unix)]
        if let Some(home) = crate::linux::home() {
            let part = home.join(format!("{KEPT}.part"));
            let _ = std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, home.join(KEPT)));
        }
        #[cfg(windows)]
        let _ = crate::remote::save_text(KEPT, &text);
    }

    /// Puts the new lines with those that wait. One whose line was dropped, or for which there is no room, is taken as
    /// not told.
    fn take(&mut self, clock: u64, holding: &[Held], away: &[u64], facts: &[Facts], others: bool) {
        let waiting = self.waiting.clone();
        let mut queue = waiting.0.lock().unwrap();
        for key in std::mem::take(&mut queue.lost) {
            self.watch.untold(key);
        }
        if std::mem::take(&mut queue.sent) {
            self.watch.touch();
        }
        // A line that is no longer true, or was dismissed, is not sent any more. What is not known now is not over.
        let hushed = |l: &Line| holding.iter().any(|h| h.key == l.key && h.hushed);
        let there = |l: &Line| holding.iter().any(|h| h.key == l.key && h.still_true());
        // That one is away is known as long as it is, so a line that says so goes once it is not wanted any more. So does
        // every line of a kind, or of other computers, that the person has switched off since.
        let about = |l: &Line| facts.iter().find(|f| crate::alert::owner(&f.id) == l.owner);
        let wanted = |l: &Line| {
            let of_all = facts.first().is_none_or(|f| f.rules.wants(l.sort) && (others || l.sort == Sort::Silent || l.owner == crate::alert::owner(&f.id)));
            of_all && about(l).is_none_or(|f| f.rules.tells(l.sort))
        };
        let true_still = |l: &Line| !hushed(l) && wanted(l) && ((l.sort != Sort::Silent && crate::alert::unknown(away, l.owner, l.key)) || there(l));
        for gone in queue.lines.iter().filter(|l| !true_still(l)) {
            // That one was unplugged is news at that moment only, so if it is wanted again later it does not come late.
            if gone.sort != Sort::Unplugged || wanted(gone) {
                self.watch.untold(gone.key);
            }
        }
        queue.lines.retain(true_still);
        let told = self.watch.check(clock, holding, away);
        // One that waits for the server says how things are now, such as how long a computer has been silent. That is known
        // once the check has taken off the time asleep.
        for line in &mut queue.lines {
            if let Some(h) = holding.iter().find(|h| h.key == line.key && !h.nearly) {
                line.text = say(&Held { lasted: self.watch.unbroken(clock, h.key), ..h.clone() }, facts.get(h.cause.place()));
                line.silent = silence(h, facts);
            }
        }
        for h in told {
            if let Some(waits) = queue.lines.iter_mut().find(|l| l.key == h.key) {
                waits.text = say(&h, facts.get(h.cause.place()));
                waits.news = true;
                continue;
            }
            if queue.lines.len() >= MOST_WAITING {
                self.watch.untold(h.key);
            } else {
                let text = say(&h, facts.get(h.cause.place()));
                queue.lines.push_back(Line { text, key: h.key, owner: h.owner, sort: h.sort, since: Instant::now(), silent: silence(&h, facts), news: false, held: false });
            }
        }
        // Those that are silent and not due yet. Each is due within its own time, so no line is held longer than a minute.
        let coming: Vec<u64> = holding.iter().filter(|h| self.watch.lasted(clock, h.key) < h.wait).filter_map(|h| silence(h, facts)).map(|s| s.1).collect();
        for line in &mut queue.lines {
            line.held = line.silent.as_ref().is_some_and(|(_, seconds)| coming.iter().any(|c| c.abs_diff(*seconds) <= TOGETHER));
        }
        self.waiting.1.notify_one();
    }

    #[cfg(any(unix, test))]
    fn rules(&self) -> crate::warn::Rules {
        #[cfg(test)]
        return self.rules;
        #[cfg(not(test))]
        crate::warn::Rules::read()
    }

    /// This computer alone, from its own readings.
    #[cfg(test)]
    fn hand_over(&mut self, clock: u64, cpu: Option<f64>, gpu: Option<f64>, drives: &Drives, more: &More) {
        self.hand_over_all(clock, cpu, gpu, drives, more, &[], false);
    }

    /// This computer, and those in its list. All of them go by this computer's own limits, ticks and figures.
    #[cfg(any(unix, test))]
    #[allow(clippy::too_many_arguments)]
    fn hand_over_all(&mut self, clock: u64, cpu: Option<f64>, gpu: Option<f64>, drives: &Drives, more: &More, listed: &[Seen], others: bool) {
        let warmth = |c: Option<f64>| c.map(|c| (format!("{c:.0}\u{b0}C"), if c >= RED { 1.0 } else { 0.0 }));
        let rules = self.rules();
        // This computer first, then the others in their places. Each other has its own say on whether it is told unplugged.
        let mut all = vec![(String::new(), self.host.clone(), None, drives.clone(), more.clone(), [cpu, gpu], rules)];
        for s in listed {
            let r = s.reading.clone().unwrap_or_default();
            all.push((s.address.clone(), s.name.clone(), s.quiet, Drives { limits: drives.limits, ..r.drives }, r.more, [r.cpu_heat, r.gpu_heat], crate::warn::Rules { told_unplugged: !s.unplugged_off, ..rules }));
        }
        let heat: Vec<_> = all.iter().map(|a| a.5.map(warmth)).collect();
        let facts: Vec<Facts> = all
            .iter()
            .zip(&heat)
            .map(|((id, name, silent, drives, more, celsius, rules), [cpu, gpu])| Facts {
                id: id.clone(),
                name: name.clone(),
                silent: *silent,
                drives,
                more,
                cpu_heat: cpu.as_ref(),
                gpu_heat: gpu.as_ref(),
                celsius: *celsius,
                rules: *rules,
            })
            .collect();
        let mut holding = causes(&facts);
        let expected = |h: &Held| matches!(h.cause, Cause::Silent(..)) && h.cause.place().checked_sub(1).and_then(|k| listed.get(k)).is_some_and(|s| s.may_be_off);
        holding.retain(|h| for_the_phone(h, others) && !expected(h));
        // What a computer that gives no readings had is neither there nor over, nor what one cannot tell before sign-in.
        let away = listed.iter().filter(|s| s.reading.is_none()).map(|s| crate::alert::owner(&s.address)).collect();
        let away = crate::alert::not_known(away, &facts);
        self.outage_is(clock, outage(listed), &holding);
        self.take(clock, &holding, &away, &facts, others);
    }

    /// Once one answers again, the network is back, and one that is still silent has a reason of its own: it is told by
    /// itself after its own time.
    #[cfg(any(unix, test))]
    fn outage_is(&mut self, clock: u64, now: Option<Vec<String>>, holding: &[Held]) {
        let mut queue = self.waiting.0.lock().unwrap();
        let over = queue.outage.is_some() && now.is_none();
        queue.outage = now;
        for h in holding.iter().filter(|h| over && matches!(h.cause, Cause::Silent(..))) {
            queue.lines.retain(|l| l.key != h.key);
            self.watch.wait_again(clock, h.key);
        }
    }
}

/// Whether the phone hears of a cause: all that concerns this computer, and of a listed one that it is silent; the rest
/// only if the person asked for it.
fn for_the_phone(h: &Held, others: bool) -> bool {
    others || h.cause.place() == 0 || matches!(h.cause, Cause::Silent(..))
}

/// What became of a line: it is sent, or it is too old, or it stays. Worse news that came while it was on its way is sent next.
fn settle(queue: &mut Queue, key: u64, sent: bool, now: Instant) {
    let Some(at) = queue.lines.iter().position(|l| l.key == key) else { return };
    let old = now.duration_since(queue.lines[at].since) >= OLD;
    if !sent && !old || sent && queue.lines[at].news {
        return;
    }
    if let Some(line) = queue.lines.remove(at) {
        if sent {
            queue.sent = true;
        } else {
            queue.lost.push(line.key);
        }
    }
}

/// These lines are handed to the server as they are now.
fn on_its_way(queue: &mut Queue, keys: &[u64]) {
    queue.lines.iter_mut().filter(|l| keys.contains(&l.key)).for_each(|l| l.news = false);
}

/// What is to be sent now, and the causes it tells of: the oldest line that is not held, and with that of a silent computer
/// those of the others that fell silent within a minute of it.
fn next(queue: &Queue) -> Option<(Vec<u64>, String)> {
    let first = queue.lines.iter().find(|l| !l.held)?;
    let Some((_, seconds)) = &first.silent else { return Some((vec![first.key], first.text.clone())) };
    let near: Vec<(u64, &str, u64)> = queue
        .lines
        .iter()
        .filter_map(|l| l.silent.as_ref().map(|(name, s)| (l.key, name.as_str(), *s)))
        .filter(|l| l.2.abs_diff(*seconds) <= TOGETHER)
        .collect();
    let keys = near.iter().map(|l| l.0).collect();
    // The shortest of the times is true of all.
    let time = crate::warn::time(near.iter().map(|l| l.2).min().unwrap_or(*seconds));
    if let Some(all) = &queue.outage {
        let names = joined(&all.iter().map(String::as_str).collect::<Vec<_>>());
        return Some((keys, format!("None of the computers in the list has answered for {time}: {names}. This computer's own network may be the reason.")));
    }
    if near.len() == 1 {
        return Some((keys, first.text.clone()));
    }
    let names = joined(&near.iter().map(|l| l.1).collect::<Vec<_>>());
    Some((keys, format!("{names} have not answered for {time}.")))
}

fn sender(waiting: &Waiting) {
    let mut failed: Option<String> = None;
    loop {
        let (keys, line) = {
            let mut queue = waiting.0.lock().unwrap();
            loop {
                match next(&queue) {
                    Some(found) => {
                        on_its_way(&mut queue, &found.0);
                        break found;
                    }
                    None => queue = waiting.1.wait(queue).unwrap(),
                }
            }
        };
        let sent = match usable() {
            Some((address, token)) => send(&address, token.as_deref(), &line),
            None => Err("the settings have no address that can be used, or the access token cannot be used".to_string()),
        };
        for key in keys {
            settle(&mut waiting.0.lock().unwrap(), key, sent.is_ok(), Instant::now());
        }
        match sent {
            Ok(()) => failed = None,
            Err(why) => {
                if failed.as_ref() != Some(&why) {
                    #[cfg(unix)]
                    eprintln!("An alert could not be sent: {why}. The program tries again every minute.");
                    failed = Some(why);
                }
                std::thread::sleep(RETRY);
            }
        }
    }
}

/// What the test sends.
pub fn test_line() -> String {
    fill("{0}: this is a test. Alerts from this computer will look like this.", &[&host()])
}

/// Sends one line now, so that the person can see that the phone gets it.
#[cfg(unix)]
pub fn test() -> i32 {
    if let Err(why) = folder_for(TEST, false) {
        eprintln!("{why}");
        return 1;
    }
    let mut told = None;
    let Some((address, token)) = wanted(&mut told) else {
        if told.is_none() {
            eprintln!("Nothing was sent, because there is no {ADDRESS} in the settings yet. Do this:\n1. Add it.\n2. Try again.");
        }
        return 1;
    };
    match send(&address, token.as_deref(), &test_line()) {
        Ok(()) => {
            println!("Sent. It should be on your phone now.");
            0
        }
        Err(why) => {
            eprintln!("Not sent: {why}.");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drives::{Disk, Drive, Health};

    #[test]
    fn an_address_needs_a_server_and_a_channel() {
        let a = Address::read(" http://100.64.0.5:8090/hud-x7k2m9/ ").unwrap();
        assert_eq!((a.secure, a.host.as_str(), a.port, a.path.as_str(), a.authority.as_str()), (false, "100.64.0.5", 8090, "/hud-x7k2m9", "100.64.0.5:8090"));
        let a = Address::read("https://ntfy.example.org/hud_1").unwrap();
        assert_eq!((a.secure, a.port), (true, 443));
        assert_eq!(Address::read("http://[fd7a:115c::1]:80/x").unwrap().host, "fd7a:115c::1");
        for wrong in [
            "", "100.64.0.5:8090/hud", "http://100.64.0.5:8090", "http://100.64.0.5:8090/", "http://h/a b", "http://h/a?x=1", "http://h:0/a",
            "http://u:p@h/a", "http://h/a\r\nX: y", "ftp://h/a", "http:///a", "http://h/a#b", "http://h/\"a",
        ] {
            assert_eq!(Address::read(wrong), None, "{wrong}");
        }
        assert_eq!(token(Some("tk_abc.1".into())).as_deref(), Some("tk_abc.1"));
        assert_eq!((token(Some("a\r\nb".into())), token(Some("a b".into())), token(None)), (None, None, None));
    }

    /// A token that a trial copy wrote as plain text is read, and lies there locked after a start; one that cannot be opened
    /// is told once, and nothing is sent without it.
    #[cfg(windows)]
    #[test]
    fn a_plain_token_is_locked_and_a_shut_one_is_told_once() {
        use crate::remote::{read_long_text, save_text};
        let _own = crate::trial::Settings::new("plain token");
        assert!(save_text(ADDRESS, "http://nas:8090/hud-a1") && save_text(TOKEN, "tk_1"));
        assert_eq!(usable().unwrap().1.as_deref(), Some("tk_1"));
        assert_eq!(look_at_token(), None);
        assert!(!read_long_text(TOKEN).unwrap().contains("tk_1"));
        assert_eq!(usable().unwrap().1.as_deref(), Some("tk_1"));
        assert!(save_text(TOKEN, "locked:00112233"));
        assert!(usable().is_none(), "never without it");
        // In the language that is chosen: here English, on a Windows in German.
        crate::lang::kept::WINDOWS.set(Some(crate::lang::Lang::De));
        assert!(crate::save_number(crate::lang::ENGLISH, 1));
        crate::lang::reload();
        assert!(look_at_token().is_some_and(|t| t.contains("access token")));
        assert_eq!(look_at_token(), None, "once");
        // Typed again, and shut again another day: told again.
        assert!(save("http://nas:8090/hud-a1", "tk_2") && usable().is_some_and(|u| u.1.as_deref() == Some("tk_2")));
        assert!(save_text(TOKEN, "locked:00112233") && look_at_token().is_some());
        // An empty one takes it away.
        assert!(save("http://nas:8090/hud-a1", "") && usable().is_some_and(|u| u.1.is_none()) && read_long_text(TOKEN).as_deref() == Some(""));
    }

    /// A token goes to the server that it was saved for alone, also when only one of the two could be saved.
    #[cfg(windows)]
    #[test]
    fn a_token_never_goes_to_another_address() {
        use crate::remote::{read_long_text, save_text};
        let own = crate::trial::Settings::new("token and address");
        let (old, new) = ("http://old:8090/hud-a1", "http://new:8090/hud-a1");
        assert!(save(old, "tk_1"));
        let kept = read_long_text(TOKEN).unwrap();
        assert!(save(new, "tk_2") && usable().is_some_and(|u| u.0.host == "new" && u.1.as_deref() == Some("tk_2")));
        // As between the two saves: the new token is there and the old address too, or the other way round.
        assert!(save_text(ADDRESS, old));
        assert!(usable().is_none() && kept_token() == Err(Shut));
        assert!(save_text(ADDRESS, new) && save_text(TOKEN, &kept));
        assert!(usable().is_none());
        // Where Windows refuses, all is as it was.
        assert!(save(old, "tk_1"));
        own.refuse(true);
        assert!(!save(new, "tk_2"));
        own.refuse(false);
        assert!(usable().is_some_and(|u| u.0.host == "old" && u.1.as_deref() == Some("tk_1")));
    }

    /// The end of the input is no empty line, and changes nothing.
    #[cfg(unix)]
    #[test]
    fn the_end_of_the_input_changes_nothing() {
        let typed = |text: &'static str| given(line_in(text.as_bytes()));
        assert!(typed("").unwrap_err().contains("nothing was changed"));
        assert_eq!((typed("\n"), typed("tk_1\n"), typed("tk_1")), (Ok(None), Ok(Some("tk_1".into())), Ok(Some("tk_1".into()))));
        assert!(typed("tk 3\n").is_err());
    }

    /// A file for the token that has none in it is a reason to send nothing, and is told.
    #[cfg(unix)]
    #[test]
    fn a_token_file_without_a_token_is_shut() {
        let home = crate::diary::tests::place("no token");
        std::fs::create_dir_all(&home).unwrap();
        let settings = || Some("tk_9".to_string());
        let (alone, to) = (|token: &str| Ok(Some((token.to_string(), None))), Address::read("http://nas:8090/hud-a1").unwrap());
        assert_eq!((token_in(&home, None), token_in(&home, settings())), (Ok(None), alone("tk_9")));
        assert_eq!(token_in(&home, Some("tk 3".into())), Err(Shut));
        assert!(why_shut(&home, &to).contains("after AlertToken in the settings"));
        for text in ["", "\n", "tk 3"] {
            std::fs::write(home.join(TOKEN_FILE), text).unwrap();
            assert_eq!((token_in(&home, None), token_in(&home, settings())), (Err(Shut), Err(Shut)), "{text:?}");
            let why = why_shut(&home, &to);
            assert!(why.contains("alert-token cannot be used") && why.ends_with(&format!(": {} --alert-token", crate::linux::myself())), "{why}");
        }
        std::fs::write(home.join(TOKEN_FILE), "tk_1\n").unwrap();
        assert_eq!(token_in(&home, settings()), alone("tk_1"));
        // A link in its place is not followed, whether it leads to a file or to none.
        std::fs::write(home.join("another"), "tk_2\n").unwrap();
        for to_file in ["another", "none"] {
            std::fs::remove_file(home.join(TOKEN_FILE)).unwrap();
            std::os::unix::fs::symlink(home.join(to_file), home.join(TOKEN_FILE)).unwrap();
            assert_eq!((token_in(&home, None), token_in(&home, settings())), (Err(Shut), Err(Shut)), "{to_file}");
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    /// The token goes to the server that it was given for alone, whatever the channel is. One that is kept without a server
    /// belongs to the first that it goes to, and one in the settings file is kept nowhere else.
    #[cfg(unix)]
    #[test]
    fn a_token_never_goes_to_another_server() {
        use std::os::unix::fs::PermissionsExt;
        let home = crate::diary::tests::place("token and server");
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join(TOKEN_FILE);
        let at = |address: &str| Address::read(address).unwrap();
        let old = at("http://old:8090/hud-a1");
        keep_token(&home, Some(&with_server("tk_1", Some(&old)))).unwrap();
        for same in ["http://old:8090/hud-a1", "http://old:8090/hud-b2", "http://OLD:8090/sub/hud-b2"] {
            assert_eq!(token_for(&home, None, &at(same)), Ok(Some("tk_1".into())), "{same}");
        }
        for other in ["http://new:8090/hud-a1", "http://old:8091/hud-a1", "https://old:8090/hud-a1", "http://old/hud-a1", "http://old.example:8090/hud-a1"] {
            assert_eq!(token_for(&home, Some("tk_9".into()), &at(other)), Err(Shut), "{other}");
            bind(&home, &at(other));
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "tk_1\nhttp://old:8090");
        let why = why_shut(&home, &at("https://new/hud-a1"));
        assert!(why.contains("given for http://old:8090, so it is not sent to https://new:443.") && why.contains("--alert-token") && !why.contains("tk_1"), "{why}");
        // One that was given before there was an address.
        keep_token(&home, Some(&with_server("tk_2", None))).unwrap();
        assert_eq!(token_for(&home, None, &old), Ok(Some("tk_2".into())));
        bind(&home, &old);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "tk_2\nhttp://old:8090");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(token_for(&home, None, &at("http://new:8090/hud-a1")), Err(Shut));
        // While its server cannot be written down, as on a full disk, it is sent nowhere, and what is said tells why.
        keep_token(&home, Some(&with_server("tk_3", None))).unwrap();
        let in_the_way = home.join(format!("{TOKEN_FILE}.part"));
        std::fs::create_dir(&in_the_way).unwrap();
        for server in [&old, &at("http://new:8090/hud-a1")] {
            assert_eq!(token_for(&home, Some("tk_9".into()), server), Err(Shut));
            let why = why_shut(&home, server);
            assert!(why.contains(&format!("alert-token which server the access token is for ({}), so", server.server())) && !why.contains("tk_3"), "{why}");
        }
        std::fs::remove_dir(&in_the_way).unwrap();
        assert_eq!(token_for(&home, None, &old), Ok(Some("tk_3".into())));
        assert_eq!(token_for(&home, None, &at("http://new:8090/hud-a1")), Err(Shut));
        keep_token(&home, None).unwrap();
        bind(&home, &old);
        assert_eq!((token_for(&home, Some("tk_9".into()), &old), file.exists()), (Ok(Some("tk_9".into())), false));
        std::fs::remove_dir_all(home).unwrap();
    }

    /// What is said gives the command that works, and names the folder where sudo looks in another one.
    #[cfg(unix)]
    #[test]
    fn the_command_that_is_given_works() {
        use std::path::Path;
        assert_eq!(command(Path::new(crate::linux::SYSTEM_HOME), TEST), "sudo /usr/local/bin/taskbar-system-hud --test-alert");
        assert_eq!(command(Path::new("/home/a/.local/share/taskbar-system-hud"), TEST), format!("{} --test-alert", crate::linux::myself()));
        assert!(crate::linux::myself().trim_start_matches('\'').starts_with('/'));
        let home = crate::diary::tests::place("sudo folder");
        std::fs::create_dir_all(&home).unwrap();
        let said = not_here(&home, GIVE_TOKEN, true, true).unwrap();
        assert!(said.contains(&home.display().to_string()) && said.ends_with(&format!("leave sudo out: {} --alert-token", crate::linux::myself())), "{said}");
        assert!(not_here(&home, TEST, false, false).unwrap().contains("Start the program once"));
        std::fs::write(home.join("settings.conf"), "").unwrap();
        assert_eq!((not_here(&home, GIVE_TOKEN, true, true), not_here(&home, TEST, false, false)), (None, None));
        std::fs::remove_dir_all(home).unwrap();
    }

    /// The same on Linux: the token has a file that others cannot read.
    #[cfg(unix)]
    #[test]
    fn the_token_has_a_file_of_its_own() {
        use std::os::unix::fs::PermissionsExt;
        let home = crate::diary::tests::place("token");
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join(TOKEN_FILE);
        for text in ["tk_1", "tk_22"] {
            keep_token(&home, Some(text)).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 1, "nothing is left beside it");
        keep_token(&home, None).unwrap();
        keep_token(&home, None).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    /// What reaches the server: one POST to the channel with the line as its body, and the token only if there is one.
    #[test]
    fn a_line_reaches_the_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in ["HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}", "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n", "SSH-2.0-x\r\n"] {
                let (mut s, _) = listener.accept().unwrap();
                let mut got = Vec::new();
                let mut part = [0u8; 4096];
                while !String::from_utf8_lossy(&got).ends_with("caf\u{e9}") {
                    let n = s.read(&mut part).unwrap();
                    got.extend_from_slice(&part[..n]);
                }
                s.write_all(answer.as_bytes()).unwrap();
                seen.push(String::from_utf8_lossy(&got).into_owned());
            }
            seen
        });
        let to = Address::read(&format!("http://127.0.0.1:{port}/hud-test")).unwrap();
        assert_eq!(send(&to, Some("tk_1"), "nas: caf\u{e9}"), Ok(()));
        assert!(send(&to, None, "nas: caf\u{e9}").unwrap_err().contains("403"));
        assert!(send(&to, None, "nas: caf\u{e9}").is_err());
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with(&format!("POST /hud-test HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n")), "{}", seen[0]);
        assert!(seen[0].contains("Content-Length: 10\r\n") && seen[0].contains("Authorization: Bearer tk_1\r\n") && seen[0].ends_with("\r\n\r\nnas: caf\u{e9}"));
        assert!(!seen[1].contains("Authorization"));
    }

    #[cfg(unix)]
    #[test]
    fn curl_is_told_by_its_input_and_nothing_breaks_out() {
        let to = Address::read("https://ntfy.example.org/hud").unwrap();
        let words = curl_words(&to, Some("tk"), "a \"b\" \\ c\nurl = \"https://evil\"");
        assert!(words.contains("data-raw = \"a \\\"b\\\" \\\\ c\\nurl = \\\"https://evil\\\"\"\n"), "{words}");
        assert_eq!(words.lines().filter(|l| l.starts_with("url")).count(), 1);
    }

    /// This computer's own troubles become lines that name it, each once.
    #[test]
    fn what_needs_a_look_becomes_a_line() {
        let mut phone = Phone::silent("a51-nas".into());
        let gb = 1u64 << 30;
        let drives = Drives {
            drives: vec![Drive { name: "/srv".into(), total: 4000 * gb, free: 500 * gb }],
            disks: vec![Disk { name: "sda WDC".into(), health: Health::Bad, tag: 0 }],
            arrays: vec![],
            ..Default::default()
        };
        let mut lines = |at, heat| -> Vec<String> {
            phone.hand_over(at, Some(heat), None, &drives, &More::default());
            phone.waiting.0.lock().unwrap().lines.drain(..).map(|l| l.text).collect()
        };
        assert_eq!(lines(0, 95.0), ["a51-nas: the disk sda WDC is failing. Make sure that you have a copy of its files."]);
        assert_eq!(lines(60, 95.0), ["a51-nas: less than 15% of drive /srv is free (500.0 GB left)."]);
        assert_eq!(lines(90, 95.0), ["a51-nas: the CPU has been too hot for 1 minute. It is at 95\u{b0}C now."]);
        assert!(lines(95, 60.0).is_empty());
    }

    /// Worse news that comes while the line is on its way to the server is sent after it. New figures alone are not.
    #[test]
    fn worse_news_that_comes_during_a_send_is_sent_too() {
        let mut phone = Phone::silent("nas".into());
        let waiting = phone.waiting.clone();
        let mut look = |at: u64, health| {
            let drives = Drives { disks: vec![Disk { name: "sda WDC".into(), health, tag: 0 }], ..Default::default() };
            phone.hand_over(at, None, None, &drives, &More::default());
        };
        let begin = || {
            let mut queue = waiting.0.lock().unwrap();
            let (keys, text) = next(&queue)?;
            on_its_way(&mut queue, &keys);
            Some((keys, text))
        };
        let arrived = |keys: Vec<u64>| keys.iter().for_each(|key| settle(&mut waiting.0.lock().unwrap(), *key, true, Instant::now()));
        look(0, Health::Warning);
        let (keys, text) = begin().unwrap();
        assert!(text.ends_with("reports a problem or no longer answers."), "{text}");
        look(5, Health::Warning);
        look(10, Health::Bad);
        arrived(keys);
        let (keys, text) = begin().expect("the worse news waits");
        assert!(text.contains("is failing"), "{text}");
        look(15, Health::Bad);
        arrived(keys);
        assert!(begin().is_none(), "sent once");
    }

    /// A line that could not be sent for hours is told again while its cause stands, and is not kept as
    /// told until it is sent.
    #[test]
    fn an_alert_that_was_not_delivered_is_told_again() {
        let mut phone = Phone::silent("nas".into());
        let gb = 1u64 << 30;
        let drives = Drives { drives: vec![Drive { name: "/".into(), total: 4000 * gb, free: 500 * gb }], ..Default::default() };
        let waiting = phone.waiting.clone();
        let mut look = |at: u64| {
            phone.hand_over(at, None, None, &drives, &More::default());
            let pending: Vec<u64> = waiting.0.lock().unwrap().lines.iter().map(|l| l.key).collect();
            (pending.len(), phone.watch.to_keep(at, 1_800_000_000, &pending))
        };
        assert_eq!(look(0), (0, None));
        assert_eq!(look(60), (1, Some(String::new())), "told, and not yet delivered");
        let key = waiting.0.lock().unwrap().lines[0].key;
        settle(&mut waiting.0.lock().unwrap(), key, false, Instant::now());
        assert_eq!(look(120).0, 1, "still waiting");
        settle(&mut waiting.0.lock().unwrap(), key, false, Instant::now() + OLD);
        assert_eq!(waiting.0.lock().unwrap().lines.len(), 0);
        assert_eq!(look(6 * 3600).0, 1, "told afresh");
        settle(&mut waiting.0.lock().unwrap(), key, true, Instant::now());
        let (left, kept) = look(6 * 3600 + 5);
        assert!(left == 0 && kept.is_some_and(|k| k.lines().count() == 1));
        assert_eq!(look(60 * 24 * 3600), (0, None));
    }

    /// A line that waits is not sent once it is no longer true, and one trouble has one line.
    #[test]
    fn a_line_that_is_no_longer_true_is_withdrawn() {
        let mut phone = Phone::silent("nas".into());
        let gb = 1u64 << 30;
        let with = |free| Drives { drives: vec![Drive { name: "/".into(), total: 4000 * gb, free: free * gb }], ..Default::default() };
        for at in [0, 30, 60, 90, 120] {
            phone.hand_over(at, Some(96.0), None, &with(500), &More::default());
        }
        for at in (180..=120 + 3700).step_by(60) {
            phone.hand_over(at, Some(96.0), None, &with(500), &More::default());
        }
        assert_eq!(phone.waiting.0.lock().unwrap().lines.len(), 2, "hot was told twice, and has one line");
        for at in [3840, 3900] {
            phone.hand_over(at, Some(96.0), None, &with(500), &More::default());
        }
        let hot = phone.waiting.0.lock().unwrap().lines[1].text.clone();
        assert_eq!(hot, "nas: the CPU has been too hot for 1 hour 5 minutes. It is at 96\u{b0}C now.", "as it is when it is sent");
        phone.hand_over(4000, Some(50.0), None, &with(2000), &More::default());
        assert!(phone.waiting.0.lock().unwrap().lines.is_empty());
    }

    /// So does one about the router, which tells how long that has been out by the time it can be sent.
    #[test]
    fn a_line_that_waits_says_how_long_the_router_is_out() {
        use crate::watched::{Answer, Reach, Target};
        let mut phone = Phone::silent("nas".into());
        let out = More { reach: vec![Reach { target: Target::Router, name: String::new(), answer: Answer::Out, ms: None, lost: None }], ..More::default() };
        let mut said = Vec::new();
        for at in (0..=5 * 3600).step_by(60) {
            phone.hand_over(at, None, None, &Drives::default(), &out);
            said.extend(phone.waiting.0.lock().unwrap().lines.iter().map(|l| l.text.clone()));
        }
        assert_eq!((said.first().unwrap().as_str(), said.last().unwrap().as_str()), ("nas: the router has not answered for 3 minutes.", "nas: the router has not answered for 5 hours 1 minute."));
        assert_eq!(phone.waiting.0.lock().unwrap().lines.len(), 1);
    }

    /// A line that waits over a sleep does not count the time asleep, also at the first look after it.
    #[test]
    fn a_line_that_waits_over_a_sleep_says_the_time_awake() {
        use crate::watched::{Answer, Reach, Target};
        let mut phone = Phone::silent("nas".into());
        let out = More { reach: vec![Reach { target: Target::Router, name: String::new(), answer: Answer::Out, ms: None, lost: None }], ..More::default() };
        for at in (0..=600).step_by(60).chain([600 + 8 * 3600]) {
            phone.hand_over(at, None, None, &Drives::default(), &out);
        }
        assert_eq!(phone.waiting.0.lock().unwrap().lines[0].text, "nas: the router has not answered for 11 minutes.");
    }

    /// The Windows meters send one line for a listed computer that has gone silent, to a server that answers as
    /// ntfy does, and none for what a listed computer reports itself unless that was asked for.
    #[cfg(windows)]
    #[test]
    fn a_silent_computer_sends_one_line_and_the_rest_only_if_asked() {
        use crate::more::Battery;
        let (drives, plain) = (Drives::default(), More::default());
        let low = More { battery: Some(Battery { charge: 9, plugged: false, health: None, ups: false, draining: true }), ..More::default() };
        let facts = |silent| -> Vec<Facts> {
            let one = |id: &str, name: &str, silent, more| Facts { id: id.into(), name: name.into(), silent: if silent { Some(crate::warn::Quiet { seconds: 300, charge: None }) } else { None }, drives: &drives, more, cpu_heat: None, gpu_heat: None, celsius: [None; 2], rules: Default::default() };
            vec![one("", "This computer", false, &low), one("nas:8770", "a51-nas", silent, &plain), one("laptop:8770", "laptop", false, &low)]
        };
        let run = |others| {
            let mut phone = Phone::silent("desk".into());
            for at in 0..2 * crate::alert::SILENT_FOR {
                phone.look_at(at, facts(true), &[], others, &Default::default());
            }
            let texts: Vec<String> = phone.waiting.0.lock().unwrap().lines.iter().map(|l| l.text.clone()).collect();
            texts
        };
        let said = run(false);
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].contains("desk") && said[0].contains('9') && said[1].contains("a51-nas"), "{said:?}");
        assert!(run(true).iter().any(|l| l.contains("laptop")));
    }

    /// The Linux program tells of the computers in its list: that one is silent, once for each silence, since a server is
    /// awake while the others sleep, and nothing of one that may be off. What they report themselves is told if asked for,
    /// by this computer's own limits.
    #[cfg(unix)]
    #[test]
    fn a_listed_computer_that_goes_silent_is_told_once() {
        use crate::more::Battery;
        use crate::other::Reading;
        use crate::warn::Quiet;
        let gb = 1u64 << 30;
        let answers = || {
            let battery = Some(Battery { charge: 9, plugged: false, health: None, ups: false, draining: true });
            let drives = Drives { drives: vec![Drive { name: "C:".into(), total: 4000 * gb, free: 200 * gb }], ..Default::default() };
            Some(Reading { host: "x".into(), cpu_heat: Some(99.0), drives, more: More { battery, ..Default::default() }, ..Default::default() })
        };
        let one = |name: &str, silent: Option<u64>, may_be_off| Seen {
            address: format!("{name}.example:8770"),
            name: name.into(),
            host: None,
            reading: if silent.is_none() { answers() } else { None },
            quiet: silent.map(|seconds| Quiet { seconds, charge: None }),
            may_be_off,
            unplugged_off: false,
        };
        let own = Drives { limits: crate::drives::Limits { percent: 3, gb: 0, both: false }, ..Default::default() };
        let mut phone = Phone::silent("nas".into());
        let mut look = |at: u64, desk: Option<u64>, others: bool| -> Vec<String> {
            let listed = [one("desk", desk, false), one("laptop", Some(at), true)];
            phone.hand_over_all(at, None, None, &own, &More::default(), &listed, others);
            phone.waiting.0.lock().unwrap().lines.drain(..).map(|l| l.text).collect()
        };
        assert!((0..300).step_by(5).all(|at| look(at, None, false).is_empty()), "what they report was not asked for");
        assert!((300..600).step_by(5).all(|at| look(at, Some(at - 299), false).is_empty()));
        assert_eq!(look(600, Some(301), false), ["desk has not answered for 5 minutes."]);
        assert!((605..600 + 12 * 3600).step_by(30).all(|at| look(at, Some(at - 299), false).is_empty()), "a night long");
        // It answers, and goes silent again: a new silence.
        let day = 13 * 3600;
        assert!(look(day, None, false).is_empty());
        let again: Vec<String> = (day + 5..day + 900).step_by(5).flat_map(|at| look(at, Some(at - day), false)).collect();
        assert_eq!(again, ["desk has not answered for 5 minutes."]);
        // The rest, once it is asked for: the drive is above this computer's own limit of 3 %, so that is not told.
        let rest: Vec<String> = (day + 900..day + 1200).step_by(5).flat_map(|at| look(at, None, true)).collect();
        assert_eq!(rest, ["desk: the battery is at 9% and not charging.", "desk: the CPU has been too hot for 1 minute. It is at 99\u{b0}C now."]);
    }

    /// A line that waits for the server is withdrawn when the person says meanwhile that its computer may be
    /// off, or switches off its kind or all that others report, also while its computer is away.
    #[test]
    fn a_line_that_is_not_wanted_any_more_is_withdrawn() {
        use crate::other::Reading;
        use crate::warn::{Quiet, Rules};
        let gb = 1u64 << 30;
        let full = Drives { drives: vec![Drive { name: "C:".into(), total: 4000 * gb, free: 200 * gb }], ..Default::default() };
        // Laptop has a full drive until 100, and is silent from then on.
        let laptop = |at: u64, may_be_off| Seen {
            address: "laptop.example:8770".into(),
            name: "laptop".into(),
            host: None,
            reading: (at <= 100).then(|| Reading { host: "laptop".into(), drives: full.clone(), ..Default::default() }),
            quiet: (at > 100).then(|| Quiet { seconds: at - 100, charge: None }),
            may_be_off,
            unplugged_off: false,
        };
        let waits = |phone: &mut Phone, at: u64, may_be_off: bool, others: bool| -> Vec<Sort> {
            phone.hand_over_all(at, None, None, &Drives::default(), &More::default(), &[laptop(at, may_be_off)], others);
            phone.waiting.0.lock().unwrap().lines.iter().map(|l| l.sort).collect()
        };
        let both = || {
            let mut phone = Phone::silent("nas".into());
            for at in (0..=500).step_by(5) {
                waits(&mut phone, at, false, true);
            }
            assert_eq!(waits(&mut phone, 505, false, true), [Sort::Drive, Sort::Silent], "both wait for the server");
            phone
        };
        assert_eq!(waits(&mut both(), 510, true, true), [Sort::Drive], "its computer may be off");
        assert_eq!(waits(&mut both(), 510, false, false), [Sort::Silent], "nothing that others report");
        for (off, left) in [(Sort::Silent, Sort::Drive), (Sort::Drive, Sort::Silent)] {
            let mut phone = both();
            phone.rules = Rules::default().without(off);
            assert_eq!(waits(&mut phone, 510, false, true), [left], "{off:?} is switched off");
            // Wanted again, the silence that goes on is told afresh.
            phone.rules = Rules::default();
            let again: Vec<Vec<Sort>> = (515..1200).step_by(5).map(|at| waits(&mut phone, at, false, true)).collect();
            assert_eq!(again.last().unwrap().contains(&Sort::Silent), true, "{off:?}");
        }
    }

    /// On Linux and on Windows, a listed computer whose service answers while nobody is signed in there
    /// sends no line twice for that, and a line that waits for the server stays. A drive it does tell of can be over, and a
    /// battery that is low beside a weak charger is not, since its service cannot tell.
    #[test]
    fn what_a_service_cannot_tell_sends_no_line_again() {
        use crate::more::Battery;
        use crate::other::Reading;
        use crate::watched::Watched;
        let gb = 1u64 << 30;
        let room = |free: u64| vec![Drive { name: "D:".into(), total: 1000 * gb, free: free * gb }];
        let battery = |draining, health| Some(Battery { charge: 12, plugged: true, health, ups: false, draining });
        let ill = Reading {
            host: "pc".into(),
            more: More { battery: battery(true, Some(60)), watched: vec![Watched { name: "backup".into(), running: Some(false) }], ..Default::default() },
            drives: Drives { drives: room(80), disks: vec![Disk { name: "WD Red".into(), health: Health::Bad, tag: 7 }], ..Default::default() },
            ..Default::default()
        };
        let early = |free| Reading {
            host: "pc".into(),
            more: More { battery: battery(false, None), blind: vec![crate::more::NOT_SIGNED_IN.into()], ..Default::default() },
            drives: Drives { drives: room(free), ..Default::default() },
            ..Default::default()
        };
        // Gives the lines that wait for the server after a stretch, and takes them as sent if it is there.
        let run = |phone: &mut Phone, span: std::ops::Range<u64>, reading: &Reading, sent: bool| -> Vec<String> {
            let one = Seen { address: "pc.example:8770".into(), name: "pc".into(), host: None, reading: Some(reading.clone()), quiet: None, may_be_off: false, unplugged_off: false };
            for at in span.step_by(5) {
                phone.hand_over_all(at, None, None, &Drives::default(), &More::default(), std::slice::from_ref(&one), true);
            }
            let mut queue = phone.waiting.0.lock().unwrap();
            let lines = queue.lines.iter().map(|l| l.text.clone()).collect();
            if sent {
                queue.lines.clear();
            }
            lines
        };
        let mut phone = Phone::silent("nas".into());
        let first = run(&mut phone, 0..1000, &ill, true);
        assert_eq!(first.len(), 5, "{first:?}");
        assert!(run(&mut phone, 1000..15_000, &early(80), true).is_empty());
        let again = run(&mut phone, 15_000..17_000, &ill, true);
        assert!(again.is_empty(), "{again:?}");
        // The drive had room for an hour while nobody was signed in, so it is told as a new one; the others are not.
        run(&mut phone, 17_000..21_000, &early(500), true);
        let again = run(&mut phone, 21_000..23_000, &ill, true);
        assert_eq!((again.len(), again[0].contains("D:")), (1, true), "{again:?}");
        // The server is away: what waits for it waits on, but for what is over.
        let mut phone = Phone::silent("nas".into());
        assert_eq!(run(&mut phone, 0..1000, &ill, false).len(), 5);
        assert_eq!(run(&mut phone, 1000..3000, &early(80), false), first);
        let left = run(&mut phone, 3000..3100, &early(500), false);
        assert_eq!(left.len(), 4, "{left:?}");
    }

    /// With what the others report switched on, one of them can be left out when it is unplugged, and
    /// only then. Its line that waits for the server is withdrawn, also while it is away, and nothing is sent late.
    #[test]
    fn a_listed_computer_that_is_switched_off_sends_no_unplugged_line() {
        use crate::more::Battery;
        use crate::other::Reading;
        // Both run on their batteries from 100 on, at 60% until 3000 and at 9% then.
        let one = |name: &str, at: u64, unplugged_off: bool, away: bool| Seen {
            address: format!("{name}.example:8770"),
            name: name.into(),
            host: None,
            reading: (!away).then(|| {
                let battery = Some(Battery { charge: if at < 3000 { 60 } else { 9 }, plugged: at < 100, health: None, ups: false, draining: at >= 100 });
                Reading { host: name.into(), more: More { battery, ..Default::default() }, ..Default::default() }
            }),
            quiet: away.then_some(crate::warn::Quiet { seconds: 5, charge: None }),
            may_be_off: false,
            unplugged_off,
        };
        let look = |phone: &mut Phone, at: u64, off: bool, away: bool| -> Vec<String> {
            phone.hand_over_all(at, None, None, &Drives::default(), &More::default(), &[one("tablet", at, off, away), one("laptop", at, false, false)], true);
            phone.waiting.0.lock().unwrap().lines.iter().map(|l| l.text.clone()).collect()
        };
        let line = |name: &str| format!("{name} is unplugged. Its battery is at 60%.");
        let run = |phone: &mut Phone, span: std::ops::Range<u64>, off: bool, away: bool| span.step_by(5).map(|at| look(phone, at, off, away)).last().unwrap();
        // Off from the start, and on again while it is unplugged.
        let mut phone = Phone::silent("nas".into());
        assert_eq!(run(&mut phone, 0..300, true, false), [line("laptop")]);
        assert_eq!(run(&mut phone, 300..2900, false, false), [line("laptop")], "not late");
        // Switched off just before it is unplugged, and on again a little later.
        let mut early = Phone::silent("nas".into());
        run(&mut early, 0..90, false, false);
        run(&mut early, 90..200, true, false);
        assert_eq!(run(&mut early, 200..400, false, false), [line("laptop")], "off just before");
        let low = |name: &str| format!("{name}: the battery is at 9% and not charging.");
        run(&mut phone, 2900..3000, true, false);
        let last = run(&mut phone, 3000..3200, true, false);
        assert!(last.contains(&low("tablet")) && last.contains(&low("laptop")), "{last:?}");
        // Both lines wait for the server, and one is not wanted any more, whether its computer answers or not.
        for away in [false, true] {
            let mut phone = Phone::silent("nas".into());
            assert_eq!(run(&mut phone, 0..300, false, false), [line("tablet"), line("laptop")]);
            run(&mut phone, 300..310, false, away);
            assert_eq!(look(&mut phone, 310, true, away), [line("laptop")], "away: {away}");
            assert_eq!(look(&mut phone, 315, false, away), [line("laptop")], "away: {away}");
            assert_eq!(run(&mut phone, 320..400, false, false), [line("laptop")], "away: {away}");
        }
    }

    /// The phone on Windows goes by the choice that the notices go by.
    #[cfg(windows)]
    #[test]
    fn the_phone_leaves_out_a_laptop_that_is_switched_off() {
        use crate::more::Battery;
        use crate::paint::Computer;
        let _own = crate::trial::Settings::new("unplugged phone");
        assert!(crate::warn::save_unplugged(&[(String::new(), false), ("tablet:1".into(), true)]));
        let mut all = vec![Computer::default(), Computer { address: "tablet:1".into(), host: Some("tablet".into()), ..Default::default() }];
        let mut phone = Phone::silent("desk".into());
        for at in (0..200).step_by(5) {
            for c in &mut all {
                c.more.battery = Some(Battery { charge: 60, plugged: at < 100, health: None, ups: false, draining: at >= 100 });
            }
            phone.look_at(at, crate::alert::facts(&all, &[]), &[], true, &Default::default());
        }
        let said: Vec<String> = phone.waiting.0.lock().unwrap().lines.iter().map(|l| l.text.clone()).collect();
        assert_eq!(said, [crate::lang::fill("{0} is unplugged. Its battery is at {1}%.", &[&"tablet", &60])]);
    }

    /// When this computer's own network goes, all the computers in the list fall silent together. That is one line, which says
    /// so, and one that is still silent once another answers is told by itself after its own time. Others that fall silent
    /// within a minute of each other share a line too, and one that falls silent alone does not wait for that.
    #[cfg(unix)]
    #[test]
    fn computers_that_fall_silent_together_are_told_in_one_line() {
        use crate::other::Reading;
        // Each computer, and the spans in which it is silent. One whose name ends in ? may be off.
        let run = |falls: &[(&str, &[(u64, u64)])]| -> Vec<(u64, String)> {
            let mut phone = Phone::silent("nas".into());
            let mut sent = Vec::new();
            for at in (0..2000).step_by(5) {
                let listed: Vec<Seen> = falls
                    .iter()
                    .map(|&(name, spans)| {
                        let quiet = spans.iter().find(|s| at > s.0 && at < s.1).map(|s| crate::warn::Quiet { seconds: at - s.0, charge: None });
                        let reading = quiet.is_none().then(Reading::default);
                        let plain = name.trim_end_matches('?');
                        Seen { address: format!("{plain}.example:8770"), name: plain.into(), host: None, reading, quiet, may_be_off: plain != name, unplugged_off: false }
                    })
                    .collect();
                phone.hand_over_all(at, None, None, &Drives::default(), &More::default(), &listed, false);
                let mut queue = phone.waiting.0.lock().unwrap();
                while let Some((keys, line)) = next(&queue) {
                    sent.push((at, line));
                    keys.iter().for_each(|key| settle(&mut queue, *key, true, Instant::now()));
                }
            }
            sent
        };
        let line = |at, text: &str| (at, text.to_string());
        let (never, always) = (9999, &[][..]);
        let all = "None of the computers in the list has answered for 5 minutes: desk, attic and den. This computer's own network may be the reason.";
        assert_eq!(run(&[("desk", &[(0, never)]), ("attic", &[(0, never)]), ("den", &[(20, never)])]), [line(325, all)]);
        assert_eq!(run(&[("desk", &[(0, 250)]), ("attic", &[(0, 250)])]), [], "a short one");
        // den does not come back with the others.
        let back = [line(305, all), line(1200, "den has not answered for 20 minutes.")];
        assert_eq!(run(&[("desk", &[(0, 900)]), ("attic", &[(0, 910)]), ("den", &[(0, never)])]), back);
        // The network goes twice within the hour, and the computers are not all back in the same second.
        let twice = [("desk", &[(0, 600), (700, 1500)][..]), ("attic", &[(0, 610), (700, 1510)]), ("den", &[(0, 620), (700, 1520)])];
        assert_eq!(run(&twice), [line(305, all)]);
        // One that is off for long already, and may be, is no sign that the network is well; one that answers is.
        let two = "None of the computers in the list has answered for 5 minutes: desk and attic. This computer's own network may be the reason.";
        let both = "desk and attic have not answered for 5 minutes.";
        assert_eq!(run(&[("desk", &[(300, never)]), ("attic", &[(300, never)]), ("laptop?", &[(0, never)])]), [line(605, two)]);
        assert_eq!(run(&[("desk", &[(300, never)]), ("attic", &[(300, never)]), ("laptop?", always)]), [line(605, both)]);
        // Not all of them, or not within a minute.
        let late = [line(345, both), line(505, "den has not answered for 5 minutes.")];
        assert_eq!(run(&[("desk", &[(0, never)]), ("attic", &[(40, never)]), ("den", &[(200, never)])]), late);
        let alone = [line(320, "desk has not answered for 5 minutes.")];
        assert_eq!(run(&[("desk", &[(0, never)]), ("attic", &[(40, 320)]), ("den", always)]), alone, "attic answers again");
        let apart = [line(305, "desk has not answered for 5 minutes."), line(405, "attic has not answered for 5 minutes.")];
        assert_eq!(run(&[("desk", &[(0, never)]), ("attic", &[(100, never)])]), apart);
    }

    /// What was dismissed in the panel is not sent, and a line that still waits for the server is withdrawn, also
    /// that of a silent computer. What gets worse is sent again.
    #[cfg(windows)]
    #[test]
    fn a_dismissed_warning_sends_no_line() {
        use crate::warn::{Quiet, Rules};
        let more = More::default();
        let gb = 1u64 << 30;
        let room = |free| Drives { drives: vec![Drive { name: "/".into(), total: 4000 * gb, free: free * gb }], ..Default::default() };
        let (much, little) = (room(500), room(200));
        fn both<'a>(drives: &'a Drives, more: &'a More) -> Vec<Facts<'a>> {
            let one = |id: &str, silent| Facts { id: id.into(), name: id.into(), silent, drives, more, cpu_heat: None, gpu_heat: None, celsius: [None; 2], rules: Rules::default() };
            vec![one("", None), one("nas:1", Some(Quiet { seconds: 600, charge: None }))]
        }
        let away = [crate::alert::owner("nas:1")];
        let mut phone = Phone::silent("desk".into());
        let mut board = crate::dismiss::Board::default();
        let mut look = |at: u64, drives: &Drives, dismissed: bool| -> Vec<String> {
            let mut now = causes(&both(drives, &more));
            let asked: Vec<_> = now.iter().filter(|_| dismissed).map(|h| h.about()).collect();
            board.look(at, &Rules::default(), &asked, &mut now, &away);
            phone.look_at(at, both(drives, &more), &away, true, &board);
            phone.waiting.0.lock().unwrap().lines.iter().map(|l| l.text.clone()).collect()
        };
        assert!(look(0, &much, false).is_empty());
        for at in (60..300).step_by(60) {
            look(at, &much, false);
        }
        assert_eq!(look(300, &much, false).len(), 2);
        assert!(look(305, &much, true).is_empty(), "both are withdrawn");
        assert!((310..90_000).step_by(60).all(|at| look(at, &much, false).is_empty()));
        assert_eq!(look(90_000, &little, false), ["desk: less than 15% of drive / is free (200.0 GB left)."]);
    }

    /// A listed computer goes silent, and its one line reaches a real ntfy server: NTFY names the address, NTFY_TOKEN the
    /// token. What the server then holds is read back by hand.
    #[cfg(windows)]
    #[test]
    #[ignore = "sends one line to the ntfy address in NTFY"]
    fn live_silent() {
        let to = Address::read(&std::env::var("NTFY").unwrap()).unwrap();
        let token = token(std::env::var("NTFY_TOKEN").ok());
        let (drives, plain) = (Drives::default(), More::default());
        let mut phone = Phone::silent("desk".into());
        for at in 0..2 * crate::alert::SILENT_FOR {
            let one = |id: &str, name: &str, silent| Facts { id: id.into(), name: name.into(), silent: if silent { Some(crate::warn::Quiet { seconds: 300, charge: None }) } else { None }, drives: &drives, more: &plain, cpu_heat: None, gpu_heat: None, celsius: [None; 2], rules: Default::default() };
            phone.look_at(at, vec![one("", "This computer", false), one("nas:8770", "homenas", true)], &[], false, &Default::default());
        }
        let lines: Vec<String> = phone.waiting.0.lock().unwrap().lines.iter().map(|l| l.text.clone()).collect();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(send(&to, token.as_deref(), &lines[0]), Ok(()));
        assert!(send(&to, None, &lines[0]).is_err(), "this server asks for a token");
    }

    /// The same, through the sender's own way out, to a real ntfy server: NTFY names the address.
    #[test]
    #[ignore = "sends one line to the ntfy address in NTFY"]
    fn live_send() {
        let to = Address::read(&std::env::var("NTFY").unwrap()).unwrap();
        println!("{:?}", send(&to, token(std::env::var("NTFY_TOKEN").ok()).as_deref(), &test_line()));
    }
}
