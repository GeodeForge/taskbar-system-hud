//! The diary in words, for the Diary window, the web page, the report and the connector: what changed on a day, and what
//! a month adds up to. Plain text, so that it can be copied into a mail as it is. Times are this computer's local ones.

use crate::clock;
use crate::dates::{day_of, from_days, to_days, DAY_SECONDS};
use crate::diary::{Kind, Line, What};
use crate::diary_sums::{busy, followed, looked, outages, renamed, rooms, standing, top_speeds, waiting, wear, Busy, Outages, Room, BACK};
use crate::drives::written;
use crate::lang::Lang;
use crate::log::Places;
use crate::patterns::{Ago, Heats, Hours, Quiet, SAME};
use crate::stopped::Stop;
use crate::warn::{time_alone_in, time_in};
use crate::watched::{ANTIVIRUS, FIREWALL, OUTSIDE, OUTSIDE_TOO};

/// The most outages that are listed one by one, for each thing: the longest.
const EACH: usize = 40;
/// The most lines of a report's list of changes: the newest.
pub const CHANGES: usize = 200;

/// The beginning of a local day, given by its number, in UTC.
pub fn begins(day: i64) -> i64 {
    let local = day * DAY_SECONDS;
    local - clock::offset(local - clock::offset(local))
}

/// The local day at a moment.
pub fn local_day(at: i64) -> i64 {
    day_of(at + clock::offset(at))
}

/// The local days of the month that a day is in: the first, and the first of the next.
pub fn month_of(day: i64) -> (i64, i64) {
    let (year, month, _) = from_days(day);
    let next = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    (to_days(year, month, 1), to_days(next.0, next.1, 1))
}

fn minute(at: i64) -> String {
    clock::plain(at)[..16].to_string()
}

fn hour(at: i64) -> String {
    clock::plain(at)[11..16].to_string()
}

/// How long something has waited, in whole days once it is a day.
fn waited(l: Lang, seconds: i64) -> String {
    let seconds = seconds.max(0) as u64;
    time_in(l, if seconds >= 86_400 { seconds / 86_400 * 86_400 } else { seconds })
}

/// In days up to two weeks, and then in weeks, since no more than that is known.
fn about(l: Lang, days: i64) -> String {
    match days {
        ..=1 => l.tr("a day").into(),
        2..14 => l.fill("{0} days", &[&days]),
        _ => l.fill("{0} weeks", &[&((days as f64 / 7.0).round() as i64)]),
    }
}

fn named(l: Lang, who: &str) -> String {
    if who.is_empty() { l.tr("This computer").into() } else { who.into() }
}

/// A drive before a colon: "C" for "C:".
fn letter(drive: &str) -> &str {
    drive.trim_end_matches(':')
}

/// What does not answer: a computer by its name, and the rest by what they are.
fn target(l: Lang, kind: Kind, who: &str, about: &str) -> String {
    match kind {
        Kind::Silent => who.into(),
        Kind::Router => l.tr("Router").into(),
        // An address outside that the person typed is called by what they typed.
        Kind::Internet if about.is_empty() => l.tr("Internet").into(),
        _ => about.into(),
    }
}

/// What a line is about, by itself.
fn thing(l: Lang, line: &Line) -> String {
    let about = &line.about;
    match line.kind {
        Kind::Silent | Kind::Router | Kind::Internet | Kind::Device => target(l, line.kind, &line.who, about),
        Kind::Drive => l.fill("drive {0}", &[about]),
        Kind::Disk => l.fill("the disk {0}", &[about]),
        Kind::Raid => l.fill("the RAID {0}", &[about]),
        Kind::Container => l.fill("the container {0}", &[about]),
        Kind::Hot => l.fill("the {0}'s high temperature", &[about]),
        Kind::Heat => l.fill("the {0}'s temperature", &[about]),
        Kind::Wear => l.fill("the disk {0}", &[about]),
        Kind::Unplugged | Kind::PowerOut => l.tr("the power").into(),
        Kind::Low | Kind::Worn => l.tr("the battery").into(),
        Kind::Antivirus => l.tr(ANTIVIRUS).into(),
        Kind::Firewall => l.tr(FIREWALL).into(),
        Kind::BitLocker => "BitLocker".into(),
        Kind::Restart => l.tr("the restart").into(),
        Kind::Updates => l.tr("the updates").into(),
        Kind::Service | Kind::Computer | Kind::Speed | Kind::Unknown => about.clone(),
    }
}

/// How a thing stands from this line on, when it needs a look.
fn bad(l: Lang, line: &Line) -> String {
    let (about, level) = (&line.about, line.figure("level").unwrap_or(0));
    let figure = |name: &str| line.figure(name).unwrap_or(0);
    let free = || written(figure("free").max(0) as u64);
    match (line.kind, level) {
        (Kind::Drive, _) => l.fill("drive {0} is low on space ({1} free)", &[about, &free()]),
        (Kind::Disk, 0) => l.fill("the disk {0} reports a problem", &[about]),
        (Kind::Disk, _) => l.fill("the disk {0} is failing", &[about]),
        (Kind::Raid, 0) => l.fill("the RAID {0} is missing a disk", &[about]),
        (Kind::Raid, _) => l.fill("the RAID {0} is not running", &[about]),
        (Kind::Container, _) => l.fill("the container {0} has a problem", &[about]),
        (Kind::Hot, _) => l.fill("the {0} is too hot", &[about]),
        (Kind::Heat, _) => l.fill("the {0}'s temperature is no longer read", &[about]),
        (Kind::Wear, _) => l.fill("the disk {0} has used {1}% of its rated life", &[about, &figure("used")]),
        (Kind::Service, _) => l.fill("{0} is not running", &[about]),
        (Kind::Unplugged, _) => l.fill("runs on its battery ({0}%)", &[&figure("charge")]),
        (Kind::PowerOut, _) => l.fill("the power is out, and it runs on its UPS ({0}%)", &[&line.figure("charge").map_or("?".into(), |c| c.to_string())]),
        (Kind::Low, _) => l.fill("the battery is low ({0}%)", &[&figure("charge")]),
        (Kind::Worn, _) => l.fill("the battery holds only {0}% of the charge it held when new", &[&figure("holds")]),
        (Kind::Antivirus | Kind::Firewall | Kind::BitLocker, 1) => l.fill("{0} off", &[&thing(l, line)]),
        (Kind::BitLocker, _) => l.fill("{0} paused or not finished", &[&"BitLocker"]),
        (Kind::Antivirus | Kind::Firewall, _) => l.fill("{0} needs attention", &[&thing(l, line)]),
        (Kind::Restart, _) => l.tr("a restart is waiting to finish an update").into(),
        (Kind::Updates, _) if line.figure("count").is_none() => l.tr("updates are waiting").into(),
        (Kind::Updates, _) => l.fill("updates are waiting ({0})", &[&figure("count")]),
        (Kind::Silent | Kind::Router | Kind::Internet | Kind::Device | Kind::Computer | Kind::Speed | Kind::Unknown, _) => l.fill("{0} does not answer", &[&thing(l, line)]),
    }
}

/// That it is over.
fn good(l: Lang, line: &Line) -> String {
    let about = &line.about;
    let seconds = line.figure("out").unwrap_or(0).max(0) as u64;
    let after = time_in(l, seconds);
    match line.kind {
        Kind::Drive => l.fill("drive {0} has enough space again ({1} free)", &[about, &written(line.figure("free").unwrap_or(0).max(0) as u64)]),
        Kind::Disk => l.fill("the disk {0} no longer reports a problem", &[about]),
        Kind::Raid => l.fill("the RAID {0} is complete again", &[about]),
        Kind::Container => l.fill("the container {0} no longer has a problem", &[about]),
        Kind::Hot => l.fill("the {0} is no longer too hot, after {1}", &[about, &after]),
        Kind::Heat => l.fill("the {0}'s temperature is read again, after {1}", &[about, &after]),
        Kind::Wear => bad(l, line),
        Kind::Service => l.fill("{0} runs again, after {1}", &[about, &after]),
        Kind::Unplugged => l.fill("plugged in again, after {0}", &[&after]),
        Kind::PowerOut => l.fill("the power is back, after {0}", &[&after]),
        Kind::Low => l.tr("the battery is no longer low").into(),
        Kind::Worn => l.fill("the battery holds {0}% of the charge it held when new", &[&line.figure("holds").unwrap_or(0)]),
        Kind::Antivirus | Kind::Firewall | Kind::BitLocker => l.fill("{0} on", &[&thing(l, line)]),
        // The days count here, whether anybody looked or not.
        Kind::Restart => l.fill("a restart is no longer waiting, after {0}", &[&waited(l, line.at - line.figure("since").unwrap_or(line.at))]),
        Kind::Updates => l.fill("updates are no longer waiting, after {0}", &[&waited(l, line.at - line.figure("since").unwrap_or(line.at))]),
        Kind::Silent | Kind::Router | Kind::Internet | Kind::Device | Kind::Computer | Kind::Speed | Kind::Unknown => l.fill("{0} answers again, after {1}", &[&thing(l, line), &after]),
    }
}

/// A line without its time. None for one that is there for the sums alone.
pub fn say(l: Lang, line: &Line) -> Option<String> {
    if line.kind == Kind::Unknown {
        return None;
    }
    let words = match line.what {
        What::Began | What::Changed | What::Still => bad(l, line),
        What::Found => l.fill("{0} (this was already so at the first check)", &[&bad(l, line)]),
        What::Ended => good(l, line),
        // It is not among those that are in trouble any more.
        What::Gone if line.kind == Kind::Container => good(l, line),
        What::Gone => l.fill("{0}: no longer there, or no longer watched", &[&thing(l, line)]),
        What::More if line.kind == Kind::Computer => {
            return Some(l.fill("{0} more times without readings within the hour, {1} in all", &[&line.figure("count")?, &time_alone_in(l, line.figure("out")?.max(0) as u64)]));
        }
        What::More => l.fill("{0}: {1} more times within the hour, {2} in all", &[&thing(l, line), &line.figure("count")?, &time_alone_in(l, line.figure("out")?.max(0) as u64)]),
        What::Started => match line.figure("stop").map(Stop::read) {
            // Nothing is asked of another computer's own notes.
            None => l.tr("started").into(),
            Some(Some(Stop::InOrder)) => l.tr("started, after it was shut down normally").into(),
            Some(Some(Stop::WithoutWarning)) => l.tr("started, after it stopped without warning (a crash or a power cut)").into(),
            Some(None) => l.tr("started; it is not known how it had stopped").into(),
        },
        What::Paused => {
            let seconds = line.figure("seconds")?;
            return Some(l.fill("no readings until {0} ({1}): this computer was asleep or off, or the meters or their log were off", &[&minute(line.at + seconds), &time_alone_in(l, seconds.max(0) as u64)]));
        }
        What::Top => return Some(l.fill("top speed of the connection: {0}", &[&speed(line.figure("speed")?)])),
        What::Named => return Some(l.fill("{0} is now called {1}", &[&line.who, &line.about])),
        What::Space | What::Up | What::Watches => return None,
    };
    // A silent computer is the thing itself.
    Some(if line.kind == Kind::Silent { words } else { l.fill("{0}: {1}", &[&named(l, &line.who), &words]) })
}

/// In the unit that a provider writes.
fn speed(bytes_a_second: i64) -> String {
    let mbit = bytes_a_second as f64 * 8.0 / 1e6;
    if mbit < 10.0 { format!("{mbit:.1} Mbit/s") } else { format!("{mbit:.0} Mbit/s") }
}

/// Whose lines are wanted: everybody's, or one computer's by a name that it had, empty for this one.
fn wanted(lines: Vec<Line>, of: Option<&str>) -> Vec<Line> {
    // The pauses are this computer's, and count for all. Its starts are not another's.
    let counts = |l: &Line| l.kind == Kind::Computer && l.who.is_empty() && l.what != What::Started;
    let Some(of) = of.map(str::to_lowercase) else { return lines };
    let theirs = crate::diary_sums::of(&lines, &|who| who.to_lowercase() == of);
    lines.into_iter().zip(theirs).filter(|(l, theirs)| *theirs || counts(l)).map(|(l, _)| l).collect()
}

/// Whether a line is of a pause that had begun before a moment and went on after it.
pub fn reaches(line: &Line, at: i64) -> bool {
    line.what == What::Paused && line.at < at && line.at + line.figure("seconds").unwrap_or(0) > at
}

/// What changed from one time to another, a line each with its time. With the day beside the time, also the pause that
/// had begun before.
pub fn changes(l: Lang, lines: &[Line], from: i64, to: i64, with_day: bool) -> Vec<String> {
    let inside = lines.iter().filter(|line| line.what != What::Still && ((from..to).contains(&line.at) || (with_day && reaches(line, from))));
    inside.filter_map(|line| Some(format!("{}  {}", if with_day { minute(line.at) } else { hour(line.at) }, say(l, line)?))).collect()
}

fn part(all: &mut Vec<String>, head: String, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    if !all.is_empty() {
        all.push(String::new());
    }
    all.push(head);
    all.extend(lines);
}

fn left_out(l: Lang, all: &mut Vec<String>, whole: bool) {
    if !whole {
        part(all, l.tr(crate::report::LEFT_OUT).into(), vec![String::new()]);
        all.pop();
    }
}

/// One local day: what was so when it began, what changed, and the room on the drives.
pub fn day(l: Lang, places: &Places, day: i64) -> String {
    let (from, to) = (begins(day), begins(day + 1));
    let (lines, whole) = crate::diary::around(places, from, to);
    let mut all = Vec::new();
    // The day of a person is none in UTC, so what was so when it began is worked out from the lines before. A line of the
    // day itself that says that something goes on counts where these do not have it.
    let earlier: Vec<Line> = lines.iter().take_while(|line| line.at < from).cloned().collect();
    let names = renamed(&lines, from);
    let last = |who: &String| names.get(who).unwrap_or(who).clone();
    let mut said: Vec<(String, Kind, String, Option<i64>)> = Vec::new();
    let mut before = Vec::new();
    let of_the_day = lines.iter().zip(followed(&lines)).filter(|(line, _)| line.what == What::Still && (from..to).contains(&line.at));
    let pauses = lines.iter().filter(|line| reaches(line, from)).map(|line| (line.clone(), String::new()));
    let stood = standing(&followed(&earlier), from).into_iter().map(|line| (last(&line.who), line)).map(|(who, line)| (line, who));
    for (line, who) in pauses.chain(stood).chain(of_the_day.map(|(line, last)| (line.clone(), last.who))) {
        let (key, since) = ((who, line.kind, line.about.clone(), line.figure("since")), line.figure("since").unwrap_or(line.at));
        if since < from && !said.contains(&key) {
            said.push(key);
            before.extend(say(l, &line).map(|words| l.fill("{0}, since {1}", &[&words, &minute(since)])));
        }
    }
    // Only of a day in which it was written, or slept through.
    if !lines.iter().any(|line| (from..to).contains(&line.at) || reaches(line, from)) {
        before.clear();
    }
    let changed = changes(l, &lines, from, to, false);
    let mut room: Vec<String> = Vec::new();
    let mut had: Vec<(&str, &str)> = Vec::new();
    for line in lines.iter().filter(|line| line.what == What::Space && line.kind == Kind::Drive && (from..to).contains(&line.at)) {
        let figure = |name| written(line.figure(name).unwrap_or(0).max(0) as u64);
        if !had.contains(&(&line.who, &line.about)) {
            had.push((&line.who, &line.about));
            room.push(l.fill("{0}, {1}: {2} of {3} free", &[&named(l, &line.who), &letter(&line.about), &figure("free"), &figure("total")]));
        }
    }
    let nothing = changed.is_empty() && before.is_empty() && room.is_empty();
    part(&mut all, l.tr("Already so when the day began").into(), before);
    part(&mut all, l.tr("What changed").into(), if changed.is_empty() && !nothing && whole { vec![l.tr("Nothing.").into()] } else { changed });
    part(&mut all, l.tr("Free space on the drives").into(), room);
    // Where some of it could not be read, only that is known.
    if nothing && whole {
        all.push(l.tr("The diary has nothing for this day. It is written only while the log is kept.").into());
    }
    left_out(l, &mut all, whole);
    all.join("\n")
}

fn outage_lines(l: Lang, o: &Outages) -> Vec<String> {
    // Seen from this computer unless it says otherwise.
    let name = target(l, o.kind, &o.who, &o.about);
    let name = if o.kind == Kind::Silent || o.who.is_empty() { name } else { l.fill("{0}, seen from {1}", &[&name, &o.who]) };
    let long = |seconds: i64| time_alone_in(l, seconds.max(0) as u64);
    if o.count == 0 {
        return vec![match (o.days, o.unknown) {
            (0, 1..) => l.fill("{0}: could not be checked for {1}", &[&name, &long(o.unknown)]),
            (_, 1..) => l.fill("{0}: answered whenever it could be checked; could not be checked for {1}", &[&name, &long(o.unknown)]),
            (0 | 1, _) => l.fill("{0}: always answered", &[&name]),
            (days, _) => l.fill("{0}: always answered (checked on {1} days)", &[&name, &days]),
        }];
    }
    let mut lines = vec![if o.count == 1 {
        l.fill("{0}: once, for {1}", &[&name, &time_in(l, o.out.max(0) as u64)])
    } else {
        l.fill("{0}: {1} times, {2} in all, the longest {3}", &[&name, &o.count, &long(o.out), &long(o.longest)])
    }];
    let mut each = o.each.clone();
    each.sort_by_key(|e| std::cmp::Reverse(e.out));
    each.truncate(EACH);
    each.sort_by_key(|e| e.from);
    lines.extend(each.iter().map(|e| match e.to {
        Some(to) => l.fill("    {0} to {1} ({2})", &[&minute(e.from), &minute(to), &long(e.out)]),
        None => l.fill("    since {0} ({1})", &[&minute(e.from), &long(e.out)]),
    }));
    let more = o.count - each.len() as i64;
    if more > 0 {
        lines.push(l.fill("    and {0} more", &[&more]));
    }
    if o.unknown > 0 {
        lines.push(l.fill("    could not be checked for {0}", &[&long(o.unknown)]));
    }
    lines
}

fn room_line(l: Lang, r: &Room) -> String {
    let line = l.fill("{0}, {1}: {2} of {3} free", &[&named(l, &r.who), &letter(&r.drive), &written(r.free.max(0) as u64), &written(r.total.max(0) as u64)]);
    match r.full_in {
        Some(days) => l.fill("{0}. If it keeps filling at this rate, it is full in about {1}.", &[&line, &about(l, days)]),
        None => line,
    }
}

/// How busy one computer was, in a line; none if nothing of it is known.
pub fn busy_line(l: Lang, who: &str, b: &Busy) -> Option<String> {
    let long = |rows: i64| if rows == 0 { l.tr("never").to_string() } else { time_alone_in(l, Busy::seconds(rows) as u64) };
    let mut parts = Vec::new();
    if let Some(idle) = b.idle_part() {
        parts.push(l.fill("processor at 90% or more: {0}", &[&long(b.full)]));
        if b.memory_rows > 0 {
            parts.push(l.fill("memory at 90% or more: {0}", &[&long(b.memory_full)]));
        }
        parts.push(match b.idle_energy() {
            Some(energy) if crate::power::partly(b.idle_watt_rows as f64, b.idle as f64) => {
                l.fill("nearly idle: {0}% of the time, using about {1} in the {2} with a power reading", &[&idle, &crate::power::energy(energy), &long(b.idle_watt_rows)])
            }
            Some(energy) => l.fill("nearly idle: {0}% of the time, using about {1}", &[&idle, &crate::power::energy(energy)]),
            None => l.fill("nearly idle: {0}% of the time", &[&idle]),
        });
    } else if b.memory_rows > 0 {
        parts.push(l.fill("memory at 90% or more: {0}", &[&long(b.memory_full)]));
    } else {
        return None;
    }
    Some(l.fill("{0}, {1} in the log: {2}", &[&named(l, who), &long(b.rows.max(b.memory_rows)), &parts.join(" \u{b7} ")]))
}

/// The answers for a stretch of time: what waits, the room on the drives, what did not answer and the top speed. What
/// waits and the drives are as they are now, and are left out of a stretch that is over.
pub fn answers(l: Lang, places: &Places, from: i64, to: i64, now: i64, of: Option<&str>, speeds: bool) -> (Vec<String>, bool) {
    let mut all = Vec::new();
    let (lines, whole) = crate::diary::around(places, from, to.min(now));
    let lines = followed(&wanted(lines, of));
    // A minute may pass between the asking and the reading.
    if to + 60 >= now {
        let (long, _) = crate::diary::read(places, day_of(now) - BACK, day_of(now));
        let long = followed(&wanted(long, of));
        let waits = waiting(&long, now).into_iter().map(|w| {
            let (name, time) = (named(l, &w.who), waited(l, now - w.since));
            match w.count {
                None if w.kind == Kind::Updates => l.fill("{0}: updates have been waiting for {1}.", &[&name, &time]),
                Some(count) => l.fill("{0}: updates have been waiting for {1}. Now waiting: {2}.", &[&name, &time, &count]),
                None => l.fill("{0}: a restart has been waiting for {1}.", &[&name, &time]),
            }
        });
        part(&mut all, l.tr("Waiting now").into(), waits.collect());
        part(&mut all, l.tr("Free space on the drives").into(), rooms(&long, now).iter().map(|r| room_line(l, r)).collect());
        let mut worn: Vec<String> = wear(&long, now).iter().map(|(who, disk, used)| l.fill("{0}, {1}: {2}%", &[&named(l, who), disk, used])).collect();
        if !worn.is_empty() {
            worn.insert(0, l.tr("The rated life is how much use the maker promises that a disk will stand. Many disks work long after 100%, so 100% is not a failure.").into());
        }
        part(&mut all, l.tr("How much of a disk's rated life is used").into(), worn);
    }
    // The diary can speak for no more time than the log has rows.
    let now = crate::log::last_row(&places.own).map_or(now, |last| now.min(last + 60));
    let out = outages(&lines, from, to, now);
    if !out.is_empty() {
        let mut said = vec![l.fill("This computer was checking for {0} of this time. Hours in which it was asleep or off do not count as an outage. If something did not answer for less than a minute, that is not counted.", &[&time_alone_in(l, looked(&lines, from, to, now).max(0) as u64)])];
        if out.iter().any(|o| o.kind == Kind::Internet && o.about.is_empty()) {
            said.push(l.fill("The internet counts as not answering only when two addresses do not answer: {0} and {1}.", &[&OUTSIDE, &OUTSIDE_TOO]));
        }
        if out.iter().filter(|o| o.kind == Kind::Silent && o.count > 0).count() > 1 {
            said.push(l.tr("When several computers stopped answering at the same time, this computer's own network may be the reason.").into());
        }
        if out.iter().any(|o| o.kind != Kind::Silent && o.unknown > 0) {
            said.push(l.tr("When the router or this computer's own network does not answer, nothing beyond it can be checked. That time is listed as \"could not be checked\".").into());
        }
        if out.iter().any(|o| o.kind != Kind::Silent && !o.who.is_empty() && o.unknown > 0) {
            said.push(l.tr("Only the other computer can check what it watches. Time without a result from it is listed as \"could not be checked\".").into());
        }
        if out.iter().any(|o| o.kind == Kind::Silent && o.unknown > 0) {
            said.push(l.tr("If a computer has not answered since the meters were started, that time is listed as \"could not be checked\".").into());
        }
        said.extend(out.iter().flat_map(|o| outage_lines(l, o)));
        part(&mut all, l.tr("What did not answer").into(), said);
    }
    if let Some((least, most)) = top_speeds(&lines, from, to).filter(|_| speeds) {
        let words = if speed(least) == speed(most) { speed(most) } else { l.fill("between {0} and {1}", &[&speed(least), &speed(most)]) };
        part(&mut all, l.tr("Top speed of the connection, as measured").into(), vec![words]);
    }
    (all, whole)
}

pub fn busy_part(l: Lang, all: &[(String, Busy)]) -> Vec<String> {
    let lines: Vec<String> = all.iter().filter_map(|(who, b)| busy_line(l, who, b)).collect();
    let mut said = Vec::new();
    if !lines.is_empty() {
        let mut notes = vec![l.tr("Nearly idle means that the processor and the graphics were at 5% or less.").to_string()];
        if all.iter().any(|(_, b)| b.idle_energy().is_some()) {
            notes.push(l.tr("The energy used while idle is an estimate. It counts only the time for which the log has a power reading.").into());
        }
        part(&mut said, l.tr("How busy each computer was").into(), [notes, lines].concat());
    }
    said
}

const WEEKDAYS: [&str; 7] = [texts!("Sunday"), texts!("Monday"), texts!("Tuesday"), texts!("Wednesday"), texts!("Thursday"), texts!("Friday"), texts!("Saturday")];

/// The quietest hours of the last four weeks, and the temperatures beside those of some months ago.
fn weeks_part(l: Lang, (hours, heats): (Hours, Heats)) -> Vec<String> {
    let mut all = Vec::new();
    let one = |q: &Quiet| l.fill("{0} {1}:00 to {2}:00 ({3}%)", &[&l.tr(WEEKDAYS[q.weekday]), &format!("{:02}", q.hour), &format!("{:02}", q.hour + q.hours), &format!("{:.0}", q.busy)]);
    let mut said: Vec<String> = hours
        .iter()
        .map(|(who, quiet)| match quiet[..] {
            [] => l.fill("{0}: much the same at every hour", &[&named(l, who)]),
            _ => l.fill("{0}: {1}", &[&named(l, who), &quiet.iter().map(one).collect::<Vec<_>>().join(", ")]),
        })
        .collect();
    if !said.is_empty() {
        said.insert(0, l.tr("This goes by how busy the processor or the graphics were on average. A quiet hour may still be in use, for example by a backup.").into());
    }
    part(&mut all, l.tr("Quietest hours of the last four weeks").into(), said);
    let mut said: Vec<String> = Vec::new();
    for (who, h) in heats.iter().flat_map(|(who, each)| each.iter().map(move |h| (who, h))) {
        let then = l.tr(match h.ago {
            Ago::Year => texts!("a year ago"),
            Ago::Months => texts!("three months ago"),
        });
        let (name, by) = (named(l, who), format!("{:.0}", h.by.abs()));
        said.push(if h.by >= SAME {
            l.fill("{0}: the {1} is about {2} °C hotter than {3}", &[&name, &h.part, &by, &then])
        } else if h.by <= -SAME {
            l.fill("{0}: the {1} is about {2} °C cooler than {3}", &[&name, &h.part, &by, &then])
        } else {
            l.fill("{0}: the {1} is about as warm as {2}", &[&name, &h.part, &then])
        });
    }
    if !said.is_empty() {
        said.insert(0, l.tr("This compares the last four weeks with four weeks at that earlier time. It uses only hours with the same load. Dust or a worn fan makes a chip hotter, but so does a warmer room.").into());
    }
    part(&mut all, l.tr("Temperature at the same load").into(), said);
    all
}

/// The diary's part of the report: the answers, how busy the computers were, and the newest changes. `of` is one
/// computer alone, empty for this one. The speeds of the network are left out, as in all of the report. Nothing where the diary has nothing; and whether every day of it could be read.
pub fn report(l: Lang, places: &Places, from: i64, to: i64, of: Option<&str>, all_busy: &[(String, Busy)]) -> (Vec<String>, bool) {
    let (mut all, whole) = answers(l, places, from, to, crate::dates::now(), of, false);
    let busy = busy_part(l, all_busy);
    // These are read from weeks of the log, so a report of an hour or a day does without them.
    let now = crate::dates::now();
    let weeks = if to + 60 >= now && to - from > 2 * DAY_SECONDS { weeks_part(l, crate::patterns::look(places, now, of)) } else { Vec::new() };
    for more in [busy, weeks] {
        if !all.is_empty() && !more.is_empty() {
            all.push(String::new());
        }
        all.extend(more);
    }
    let lines = wanted(crate::diary::around(places, from, to).0, of);
    let lines: Vec<Line> = lines.into_iter().filter(|line| line.what != What::Top).collect();
    let mut changed = changes(l, &lines, from, to, true);
    let count = changed.len();
    changed.drain(..count.saturating_sub(CHANGES));
    let head = if count > CHANGES { l.fill("What changed (the newest {0} of {1})", &[&CHANGES, &count]) } else { l.tr("What changed").into() };
    part(&mut all, head, changed);
    (all, whole)
}

/// The month that a local day is in. The part from the log itself takes longest, and is given by itself.
pub fn month(l: Lang, places: &Places, day: i64, now: i64) -> String {
    let (first, next) = month_of(day);
    let (mut all, whole) = answers(l, places, begins(first), begins(next), now, None, true);
    if all.is_empty() && whole {
        all.push(l.tr("The diary has nothing for this month. It is written only while the log is kept.").into());
    }
    left_out(l, &mut all, whole);
    all.join("\n")
}

pub fn month_busy(l: Lang, places: &Places, day: i64, now: i64) -> String {
    let (first, next) = month_of(day);
    let mut all = busy_part(l, &busy(places, begins(first), begins(next)));
    if begins(next) > now {
        let weeks = weeks_part(l, crate::patterns::look(places, now, None));
        if !all.is_empty() && !weeks.is_empty() {
            all.push(String::new());
        }
        all.extend(weeks);
    }
    all.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3600;

    fn diary(name: &str, lines: &[Line]) -> Places {
        let folder = crate::diary::tests::place(name);
        for line in lines {
            crate::diary::add(&folder, day_of(line.at), std::slice::from_ref(line)).unwrap();
        }
        Places::only(folder)
    }

    /// Every kind says something of its own at both ends, in every language, with nothing left to fill in.
    #[test]
    fn every_line_has_its_words() {
        let kinds = [
            Kind::Silent, Kind::Router, Kind::Internet, Kind::Device, Kind::Service, Kind::Drive, Kind::Disk, Kind::Raid, Kind::Container, Kind::Hot, Kind::Heat, Kind::Unplugged,
            Kind::PowerOut, Kind::Low, Kind::Worn, Kind::Antivirus, Kind::Firewall, Kind::BitLocker, Kind::Restart, Kind::Updates,
        ];
        for lang in Lang::ALL {
            for what in [What::Began, What::Ended] {
                let mut said = std::collections::HashSet::new();
                for kind in kinds {
                    let name = if kind == Kind::Device { "Printer" } else { "X" };
                    let line = Line::new(0, what, kind, "nas", name).with("out", 3 * HOUR).with("since", -40 * DAY_SECONDS).with("charge", 40).with("count", 3).with("holds", 60);
                    let text = say(lang, &line).unwrap();
                    assert!(!text.contains('{') && said.insert(text.clone()), "{lang:?} {what:?} {kind:?}: {text}");
                }
            }
        }
        let l = |what, kind, who: &str, about: &str| Line::new(0, what, kind, who, about);
        let en = |line: Line| say(Lang::En, &line).unwrap();
        assert_eq!(en(l(What::Began, Kind::Silent, "nas", "")), "nas does not answer");
        assert_eq!(en(l(What::Ended, Kind::Internet, "", "").with("out", 5520)), "This computer: Internet answers again, after 1 hour 32 minutes");
        assert_eq!(en(l(What::Found, Kind::Restart, "nas", "")), "nas: a restart is waiting to finish an update (this was already so at the first check)");
        assert_eq!(en(l(What::Gone, Kind::Service, "", "backup")), "This computer: backup: no longer there, or no longer watched");
        assert_eq!(en(l(What::Changed, Kind::Disk, "nas", "WD Red").with("level", 1)), "nas: the disk WD Red is failing");
        assert_eq!(en(l(What::Ended, Kind::Restart, "", "").with("since", -12 * DAY_SECONDS - HOUR)), "This computer: a restart is no longer waiting, after 12 days");
        assert!(say(Lang::En, &l(What::Up, Kind::Computer, "", "")).is_none());
        assert_eq!(en(l(What::Changed, Kind::Wear, "nas", "nvme0 SSD").with("used", 8)), "nas: the disk nvme0 SSD has used 8% of its rated life");
        assert!(say(Lang::En, &l(What::Space, Kind::Wear, "nas", "nvme0 SSD").with("used", 8)).is_none());
        let started = |stop: Option<i64>| en(stop.map_or(l(What::Started, Kind::Computer, "", ""), |s| l(What::Started, Kind::Computer, "", "").with("stop", s)));
        assert_eq!(
            [None, Some(1), Some(2), Some(0)].map(started),
            [
                "This computer: started",
                "This computer: started, after it was shut down normally",
                "This computer: started, after it stopped without warning (a crash or a power cut)",
                "This computer: started; it is not known how it had stopped",
            ]
        );
    }

    /// The report has the newest changes, counts the rest, and can be of one computer alone.
    #[test]
    fn a_report_has_the_newest_changes() {
        let from = 20_811 * DAY_SECONDS;
        let mut lines: Vec<Line> = (0..CHANGES as i64 + 5).map(|i| Line::new(from + i * 60, What::Began, Kind::Service, "", &format!("s{i}."))).collect();
        lines.push(Line::new(from + 90, What::Began, Kind::Silent, "nas", ""));
        lines.push(Line::new(from + 95, What::Paused, Kind::Computer, "", "").with("seconds", 200));
        lines.push(Line::new(from + 96, What::Top, Kind::Speed, "", "").with("speed", 12_000_000));
        lines.push(Line::new(from + 13_000, What::Started, Kind::Computer, "", ""));
        let places = diary("report", &lines);
        let of = |who| report(Lang::En, &places, from, from + DAY_SECONDS, who, &[]).0.join("\n");
        let all = of(None);
        assert!(all.contains("What changed (the newest 200 of 208)\n") && all.contains(" s204. is not running") && !all.contains(" s0. "), "{all}");
        let nas = of(Some("NAS"));
        assert!(nas.contains("  nas does not answer") && !nas.contains(" is not running") && nas.contains("asleep or off") && !nas.contains("started"), "{nas}");
        assert!(!of(Some("")).contains("nas") && !all.contains("Mbit"));
        assert_eq!(report(Lang::En, &places, from - 9 * DAY_SECONDS, from - 8 * DAY_SECONDS, None, &[]), (Vec::new(), true));
    }

    /// The weeks behind are told in words that say what they do not know.
    #[test]
    fn the_weeks_behind_are_told_in_words() {
        use crate::patterns::Hotter;
        let quiet = |weekday, hour, hours, busy| Quiet { weekday, hour, hours, busy };
        let hours = vec![(String::new(), vec![quiet(0, 2, 3, 1.4), quiet(3, 23, 1, 4.0)]), ("nas".to_string(), vec![])];
        let hot = |part, by, ago| Hotter { part, by, ago };
        let heats = vec![(String::new(), vec![hot("CPU", 6.2, Ago::Months), hot("GPU", -2.9, Ago::Year)]), ("nas".to_string(), vec![hot("CPU", -5.0, Ago::Year)])];
        let text = weeks_part(Lang::En, (hours.clone(), heats.clone())).join("\n");
        for said in [
            "Quietest hours of the last four weeks\nThis goes by how busy", "\nThis computer: Sunday 02:00 to 05:00 (1%), Wednesday 23:00 to 24:00 (4%)\nnas: much the same at every hour\n\nTemperature",
            "but so does a warmer room.\nThis computer: the CPU is about 6 °C hotter than three months ago\nThis computer: the GPU is about as warm as a year ago\nnas: the CPU is about 5 °C cooler than a year ago",
        ] {
            assert!(text.contains(said), "{said} is not in\n{text}");
        }
        assert!(Lang::ALL.iter().all(|l| !weeks_part(*l, (hours.clone(), heats.clone())).join("").contains('{')));
        assert!(weeks_part(Lang::En, Default::default()).is_empty());
    }

    /// Where the diary could not be read, it does not say that there is nothing.
    #[cfg(windows)]
    #[test]
    fn a_diary_that_cannot_be_read_is_not_an_empty_one() {
        use std::os::windows::fs::OpenOptionsExt;
        let day_number = 20_811;
        let from = begins(day_number);
        let places = diary("held", &[Line::new(from + 14 * HOUR, What::Began, Kind::Silent, "nas", "")]);
        let held: Vec<_> = crate::log::diaries(&places).into_iter().map(|f| std::fs::OpenOptions::new().read(true).share_mode(0).open(f.1).unwrap()).collect();
        let told = |l| [day(l, &places, day_number), month(l, &places, day_number, from + 5 * DAY_SECONDS)];
        for l in Lang::ALL {
            assert_eq!(told(l), [l.tr(crate::report::LEFT_OUT); 2], "{l:?}");
        }
        drop(held);
        assert!(told(Lang::En).iter().all(|t| !t.contains(crate::report::LEFT_OUT)));
        std::fs::remove_dir_all(&places.own).unwrap();
        // A day of which some is known does not say that nothing changed on it either.
        let room = Line::new(from + 14 * HOUR, What::Space, Kind::Drive, "nas", "/").with("free", 60 << 30).with("total", 500 << 30);
        let places = diary("held", &[room, Line::new(from + 72 * HOUR, What::Began, Kind::Silent, "nas", "")]);
        let last = crate::log::diaries(&places).into_iter().max().unwrap().1;
        let nothing = |t: String| t.contains("What changed\nNothing.");
        assert!(nothing(day(Lang::En, &places, day_number)));
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(last).unwrap();
        let text = day(Lang::En, &places, day_number);
        assert!(text.contains("Free space on the drives") && text.ends_with(crate::report::LEFT_OUT) && !nothing(text.clone()), "{text}");
        drop(held);
        std::fs::remove_dir_all(&places.own).unwrap();
    }

    #[test]
    fn a_day_is_told_from_its_beginning() {
        let day_number = 20_811;
        let from = begins(day_number);
        let still = |at| Line::new(at, What::Still, Kind::Restart, "", "").with("since", from - 12 * DAY_SECONDS);
        // Two days in UTC lie in most local days, and each begins with what is still so.
        let places = diary("day", &[
            still(from + 10),
            still(from + 20 * HOUR),
            Line::new(from + 10, What::Space, Kind::Drive, "nas", "/").with("free", 60 << 30).with("total", 500 << 30),
            Line::new(from + 20 * HOUR, What::Space, Kind::Drive, "nas", "/").with("free", 50 << 30).with("total", 500 << 30),
            Line::new(from + 14 * HOUR + 600, What::Began, Kind::Silent, "nas", ""),
            Line::new(from - 60, What::Began, Kind::Silent, "desk", ""),
        ]);
        let since = minute(from - 12 * DAY_SECONDS);
        let text = day(Lang::En, &places, day_number);
        assert_eq!(text, format!("Already so when the day began\ndesk does not answer, since {}\nThis computer: a restart is waiting to finish an update, since {since}\n\nWhat changed\n14:10  nas does not answer\n\nFree space on the drives\nnas, /: 60.0 GB of 500.0 GB free", minute(from - 60)));
        assert_eq!([letter("C:"), letter("/")], ["C", "/"]);
        assert!(day(Lang::En, &places, day_number + 5).starts_with("The diary has nothing for this day."));
        std::fs::remove_dir_all(&places.own).unwrap();
    }

    #[test]
    fn a_month_can_be_sent_to_a_provider() {
        let first = begins(to_days(2026, 11, 1));
        let net = |what, at, since: i64, out: i64| Line::new(at, what, Kind::Internet, "", "").with("since", since).with("out", out);
        let mut lines = vec![Line::new(first + 60, What::Up, Kind::Computer, "", ""), Line::new(first + 60, What::Watches, Kind::Router, "", "")];
        for (day, hours) in [(3, 1), (9, 2)] {
            // By the local clock, which some set back on the first of November.
            let at = begins(to_days(2026, 11, 1 + day)) + 14 * HOUR;
            lines.extend([Line::new(at, What::Began, Kind::Internet, "", ""), net(What::Ended, at + hours * HOUR, at, hours * HOUR)]);
        }
        lines.push(Line::new(first + 12 * DAY_SECONDS, What::Top, Kind::Speed, "", "").with("speed", 5_000_000));
        lines.push(Line::new(first + 13 * DAY_SECONDS, What::Top, Kind::Speed, "", "").with("speed", 12_000_000));
        let places = diary("month", &lines);
        let (from, to) = month_of(to_days(2026, 11, 17));
        assert_eq!((from, to), (to_days(2026, 11, 1), to_days(2026, 12, 1)));
        let text = month(Lang::En, &places, to_days(2026, 11, 17), begins(to) + DAY_SECONDS);
        let has = |line: &str| assert!(text.lines().any(|l| l == line), "{line} is not in\n{text}");
        has("What did not answer");
        has("The internet counts as not answering only when two addresses do not answer: 1.1.1.1 and 9.9.9.9.");
        has("Router: always answered");
        has("Internet: 2 times, 3 hours in all, the longest 2 hours");
        has("    2026-11-04 14:00 to 2026-11-04 15:00 (1 hour)");
        has("between 40 Mbit/s and 96 Mbit/s");
        assert!(!text.contains("Waiting now") && !text.contains("Free space on"), "that month is over");
        std::fs::remove_dir_all(&places.own).unwrap();
    }

    #[test]
    fn what_waits_and_what_fills_is_said_of_the_month_there_is() {
        let now = begins(to_days(2026, 11, 20)) + 12 * HOUR;
        let mut lines = vec![Line::new(now - 60, What::Still, Kind::Restart, "nas", "").with("since", now - 12 * DAY_SECONDS - HOUR)];
        lines.push(Line::new(now - 60, What::Still, Kind::Updates, "", "").with("since", now - 40 * DAY_SECONDS).with("count", 7));
        for d in 0..=100 {
            lines.push(Line::new(now - d * DAY_SECONDS, What::Space, Kind::Drive, "", "D:").with("free", (150 + d * 6) << 30).with("total", 1000 << 30));
        }
        let places = diary("now", &lines);
        let text = month(Lang::En, &places, to_days(2026, 11, 20), now);
        for line in [
            "nas: a restart has been waiting for 12 days.",
            "This computer: updates have been waiting for 40 days. Now waiting: 7.",
            "This computer, D: 150.0 GB of 1000.0 GB free. If it keeps filling at this rate, it is full in about 4 weeks.",
        ] {
            assert!(text.lines().any(|l| l == line), "{line} is not in\n{text}");
        }
        assert_eq!([1, 6, 13, 14, 37].map(|d| about(Lang::En, d)), ["a day", "6 days", "13 days", "2 weeks", "5 weeks"]);
        std::fs::remove_dir_all(&places.own).unwrap();
    }

    #[test]
    fn how_busy_a_computer_was_is_figures_and_no_advice() {
        let b = Busy { rows: 3600, full: 720, idle: 1800, memory_rows: 3600, memory_full: 0, ..Default::default() };
        assert_eq!(busy_line(Lang::En, "nas", &b).unwrap(), "nas, 10 hours in the log: processor at 90% or more: 2 hours \u{b7} memory at 90% or more: never \u{b7} nearly idle: 50% of the time");
        assert_eq!(busy_line(Lang::En, "", &Busy::default()), None);
        // All five idle hours with 40 watts in the log.
        let watts = Busy { idle_watts: 1800.0 * 40.0, idle_watt_rows: 1800, ..b };
        assert!(busy_line(Lang::En, "nas", &watts).unwrap().ends_with("nearly idle: 50% of the time, using about 200 Wh"));
        // Where only a part of the idle time has watts, it says of how much of it the energy is.
        let part = Busy { idle_watts: 180.0 * 40.0, idle_watt_rows: 180, ..b };
        let said = busy_line(Lang::En, "nas", &part).unwrap();
        assert!(said.ends_with("nearly idle: 50% of the time, using about 20 Wh in the 30 minutes with a power reading"), "{said}");
        assert_eq!([b, watts].map(|b| busy_part(Lang::En, &[("nas".into(), b)]).join("\n").contains("is an estimate")), [false, true]);
        let memory = Busy { memory_rows: 360, memory_full: 360, ..Default::default() };
        assert_eq!(busy_line(Lang::En, "", &memory).unwrap(), "This computer, 1 hour in the log: memory at 90% or more: 1 hour");
    }
}
