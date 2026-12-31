//! The diary over days and weeks, through the program's own `Keeper`, real diary files in a temp folder, and the texts
//! that the Diary window, the page and the report show. Most of these showed a fault once, and
//! now ask for what is right there.

use crate::book::{one, silent, Facts, Keeper, One, Seen};
use crate::dates::{to_days, DAY_SECONDS};
use crate::diary::{Kind, Line, What};
use crate::diary_text::{begins, changes, day, month};
use crate::drives::{Drive, Drives};
use crate::lang::Lang;
use crate::log::Places;
use crate::more::{Container, More, Standing, Wear};
use crate::warn::Rules;
use crate::watched::{Answer, Reach, Target};

const HOUR: i64 = 3600;
const MINUTE: i64 = 60;
const GB: u64 = 1 << 30;

/// A local time: the day, and the hours and minutes in it.
fn at(year: i64, month: i64, day: i64, h: i64, m: i64) -> i64 {
    begins(to_days(year, month, day)) + h * HOUR + m * MINUTE
}

fn fresh(name: &str) -> Places {
    Places::only(crate::diary::tests::place(&format!("weeks-{name}")))
}

fn read_by(id: u64, name: Option<&str>, more: &More) -> One {
    let drives = Drives { drives: vec![Drive { name: "/".into(), total: 900 * GB, free: 500 * GB }], ..Default::default() };
    let f = Facts { drives: &drives, more, hot: [None; 2], celsius: [None; 2], wanted: [None; 2] };
    one(id, name.map(String::from), &f, &Rules::default())
}

fn reach(target: Target, answer: Answer) -> Reach {
    Reach { target, name: String::new(), answer, ms: None, lost: None }
}

/// Looks from one time to another, every fifty seconds, which is within the ninety that count as no pause.
fn run(k: &mut Keeper, places: &Places, from: i64, to: i64, seen: &dyn Fn(i64) -> Vec<One>) {
    let mut t = from;
    while t < to {
        k.look(places, &Seen { all: seen(t), top: None }, t, true);
        t += 50;
    }
    row_at(places, t - 50);
}

/// The log's row of the last look, by which the diary knows after a start of the program how long it was closed.
fn row_at(places: &Places, t: i64) {
    use std::io::Write;
    let day = crate::dates::day_of(t);
    let file = places.own.join(crate::dates::write(day)).with_extension("hudnow");
    let new = !file.exists();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
    if new {
        f.write_all(&crate::pack::Day::begin(day)).unwrap();
    }
    let mut row = crate::pack::EMPTY;
    row[crate::pack::CPU] = crate::pack::from_percent(5.0);
    f.write_all(&crate::pack::Day::row_entry((t.rem_euclid(DAY_SECONDS) / crate::pack::STEP) as u16, &row)).unwrap();
    assert!(crate::log::last_row(&places.own).is_some_and(|r| (r - t).abs() <= 10), "the program finds the row");
}

fn own() -> One {
    read_by(0, None, &More::default())
}

fn lines_of(places: &Places) -> Vec<Line> {
    crate::diary::read(places, 0, 99_999).0
}


/// 1. A listed computer is renamed. A Windows computer has to restart for that, which takes it longer than a minute, so
/// its silence begins under the old name and ends under the new one. The sums go by the computer.
#[test]
fn a_renamed_computer_goes_on_under_its_new_name() {
    let places = fresh("renamed");
    let start = at(2026, 11, 2, 9, 0);
    let (gone, back) = (start + 2 * HOUR, start + 2 * HOUR + 3 * MINUTE);
    let updated = back + DAY_SECONDS;
    let desk = move |t: i64| {
        let more = More { uptime: Some((t - if t < gone { start - 90_000 } else { back - 60 }) as u64), updates: Some(if t < updated { 3 } else { 0 }), ..Default::default() };
        if t < gone {
            read_by(7, Some("DESKTOP-4F2K1"), &more)
        } else if t < back {
            silent(7, Some("DESKTOP-4F2K1".into()), Some((t - gone) as u64))
        } else {
            read_by(7, Some("office"), &more)
        }
    };
    let mut k = Keeper::default();
    let now = start + 10 * DAY_SECONDS;
    run(&mut k, &places, start, now, &|t| vec![own(), desk(t)]);
    let text = month(Lang::En, &places, to_days(2026, 11, 2), now);
    assert!(!text.contains("have been waiting") && !text.contains("DESKTOP-4F2K1"), "the updates were installed after a day\n{text}");
    assert!(text.contains("\noffice: once, for 2 minutes") || text.contains("\noffice: once, for 3 minutes"), "{text}");
    let said = changes(Lang::En, &lines_of(&places), start, now, false).join("\n");
    assert!(said.contains("  DESKTOP-4F2K1 does not answer") && said.contains("  DESKTOP-4F2K1 is now called office") && said.contains("  office answers again"), "{said}");
    // Asked for by either name, a report has all of it.
    let of = |name| crate::diary_text::report(Lang::En, &places, start, now, Some(name), &[]).0.join("\n");
    assert_eq!(of("office"), of("desktop-4f2k1"));
    assert!(of("office").contains("DESKTOP-4F2K1 does not answer") && of("office").contains("office: updates are no longer waiting, after 1 day"), "{}", of("office"));
    // A new start of the program between, on the day itself.
    let day_after = back + 600;
    let places = fresh("renamed-again");
    run(&mut Keeper::default(), &places, start, day_after, &|t| vec![own(), desk(t)]);
    run(&mut Keeper::default(), &places, day_after, updated + HOUR, &|t| vec![own(), desk(t)]);
    let said = changes(Lang::En, &lines_of(&places), start, now, false);
    assert_eq!(said.iter().filter(|s| s.contains("answers again") || s.contains("is now called") || s.contains("updates are no longer")).count(), 3, "{said:#?}");
}

/// 2a. This computer is started each morning, and another in the list stays off for the week. It gave no answer at all, so nothing is known of it.
#[test]
fn n2a_a_computer_that_was_off_all_week_is_not_known() {
    let places = fresh("off-all-week");
    // On Friday both are on, and go off together in the evening.
    let friday = at(2026, 11, 6, 9, 0);
    let nas = More { uptime: Some(500_000), ..Default::default() };
    run(&mut Keeper::default(), &places, friday, friday + 8 * HOUR, &|_| vec![own(), read_by(7, Some("nas"), &nas)]);
    // From Monday to Friday only this one is on, eight hours a day, and the meters start with it.
    for d in 3..8 {
        let morning = friday + d * DAY_SECONDS;
        run(&mut Keeper::default(), &places, morning, morning + 8 * HOUR, &|_| vec![own(), silent(7, None, None)]);
    }
    let text = month(Lang::En, &places, to_days(2026, 11, 13), friday + 7 * DAY_SECONDS + 8 * HOUR);
    assert!(text.contains("nas: answered whenever it could be checked; could not be checked for 1 day 16 hours") || text.contains("nas: answered whenever it could be checked; could not be checked for 1 day 15 hours"), "{text}");
    assert!(text.contains("since the meters were started, that time is listed as \"could not be checked\"") && !text.contains("always answered"), "{text}");
}

/// 2b. The internet alone is watched, and the router is off for three hours. What lies behind it is not known then
/// (watched.rs, `take`), and the month says so. The router, which nobody asked for, answers again after it.
#[test]
fn n2b_the_internet_behind_a_dead_router_is_not_known() {
    let places = fresh("router");
    let start = at(2026, 11, 3, 9, 0);
    let (out, back) = (start + 2 * HOUR, start + 5 * HOUR);
    let seen = |t: i64| {
        let reach = if (out..back).contains(&t) {
            vec![reach(Target::Router, Answer::Out), reach(Target::Internet, Answer::Unknown)]
        } else {
            vec![reach(Target::Internet, Answer::Yes)]
        };
        vec![read_by(0, None, &More { reach, ..Default::default() })]
    };
    let now = start + 9 * HOUR;
    run(&mut Keeper::default(), &places, start, now, &seen);
    let text = month(Lang::En, &places, to_days(2026, 11, 3), now);
    let said = changes(Lang::En, &lines_of(&places), start, now, false).join("\n");
    // The router had been silent for a minute before that was said.
    assert!(text.contains("\nInternet: answered whenever it could be checked; could not be checked for 2 hours 59 minutes") && text.contains("\nRouter: once, for 3 hours"), "{text}");
    assert!(text.contains("nothing beyond it can be checked"), "{text}");
    assert!(!said.contains("no longer") && said.contains("Router answers again, after 3 hours"), "{said}");
}

/// A listed computer watches the internet and a printer, and for eight hours only its service answers, at once
/// or after ten minutes of a restart. Nobody looked then, and the month says so. What it no longer watches after that is not
/// listed as unknown for ever.
#[test]
fn what_nobody_looked_at_while_only_the_service_answered_is_not_known() {
    let start = at(2026, 11, 3, 9, 0);
    let (out, back, now) = (start + 2 * HOUR, start + 10 * HOUR, start + 14 * HOUR);
    for silence in [0, 600] {
        let places = fresh(&format!("only-the-service-{silence}"));
        let seen = |t: i64| {
            let more = |reach, blind| More { reach, blind, uptime: Some(90_000), ..Default::default() };
            let nas = match t {
                _ if t < out => read_by(7, Some("nas"), &more(vec![reach(Target::Internet, Answer::Yes), reach(Target::Device, Answer::Yes)], vec![])),
                _ if t < out + silence => silent(7, None, Some((t - out) as u64 + 5)),
                _ if t < back => read_by(7, Some("nas"), &more(vec![], vec![crate::more::NOT_SIGNED_IN.into()])),
                _ => read_by(7, Some("nas"), &more(vec![reach(Target::Internet, Answer::Yes)], vec![])),
            };
            vec![read_by(0, None, &More { uptime: Some(500_000 + (t - start) as u64), ..Default::default() }), nas]
        };
        run(&mut Keeper::default(), &places, start, now, &seen);
        let text = month(Lang::En, &places, to_days(2026, 11, 3), now);
        assert!(!text.contains("seen from nas: always answered"), "{text}");
        let hours = |line: &str| line.contains("could not be checked for 7 hours 59 minutes") || line.contains("could not be checked for 8 hours");
        let of: Vec<&str> = text.lines().filter(|l| l.contains("seen from nas")).collect();
        assert!(of.len() == 2 && of.iter().all(|l| hours(l)), "{text}");
        assert!(text.contains("Only the other computer can check what it watches. Time without a result from it is listed as \"could not be checked\"."), "{text}");
    }
}

/// 2c. The same while this computer itself has no network, as with its Wi-Fi off: nothing is known.
#[test]
fn n2c_the_internet_is_not_known_while_this_computer_has_no_network() {
    let places = fresh("no-network");
    let start = at(2026, 11, 3, 9, 0);
    let seen = |t: i64| {
        let answer = if t < start + HOUR { Answer::Yes } else { Answer::Unknown };
        vec![read_by(0, None, &More { reach: vec![reach(Target::Internet, answer)], ..Default::default() })]
    };
    let now = start + 9 * HOUR;
    run(&mut Keeper::default(), &places, start, now, &seen);
    let text = month(Lang::En, &places, to_days(2026, 11, 3), now);
    assert!(text.contains("Internet: answered whenever it could be checked; could not be checked for 7 hours 59 minutes") || text.contains("Internet: answered whenever it could be checked; could not be checked for 8 hours"), "{text}");
    // On a day on which it was never known, that alone is said.
    let places = fresh("no-network-at-all");
    run(&mut Keeper::default(), &places, start, now, &|_| vec![read_by(0, None, &More { reach: vec![reach(Target::Internet, Answer::Unknown)], ..Default::default() })]);
    let text = month(Lang::En, &places, to_days(2026, 11, 3), now);
    assert!(text.contains("\nInternet: could not be checked for 8 hours 59 minutes") || text.contains("\nInternet: could not be checked for 9 hours"), "{text}");
}

/// 3. On the last working day of a month the other computer is switched off, and two minutes later this one goes to
/// sleep for the weekend. The line of that sleep stands in the file of the day on which it woke, in the next month.
/// The same with forty minutes between, all of which are of the month that ends: of two, a part is a minute as well.
#[test]
fn a_sleep_over_the_end_of_a_month_is_no_outage() {
    for (minutes, right) in [(2, ["2 minutes", "1 minute"]), (40, ["40 minutes", "39 minutes"])] {
        let places = fresh(&format!("month-end-{minutes}"));
        let friday = at(2026, 10, 30, 9, 0);
        let (off, asleep, woke) = (friday + 9 * HOUR, friday + 9 * HOUR + minutes * MINUTE, at(2026, 11, 2, 9, 0));
        let seen = move |t: i64| {
            let desk = if (off..asleep).contains(&t) { silent(7, Some("desk".into()), Some((t - off) as u64)) } else { read_by(7, Some("desk"), &More::default()) };
            vec![own(), desk]
        };
        let mut k = Keeper::default();
        run(&mut k, &places, friday, asleep, &seen);
        run(&mut k, &places, woke, woke + 3 * HOUR, &seen);
        let text = month(Lang::En, &places, to_days(2026, 10, 15), woke + 3 * HOUR);
        let said = text.lines().find_map(|l| l.strip_prefix("desk: once, for ")).unwrap_or("-");
        assert!(right.contains(&said), "{minutes}: {text}");
        let next = month(Lang::En, &places, to_days(2026, 11, 15), woke + 3 * HOUR);
        assert!(next.contains("\ndesk: always answered"), "{minutes}: {next}");
    }
}

/// 4. This computer sleeps from six in the evening to nine in the morning. The line of it is in the file of the day it
/// woke in, by UTC, and stands in every day that it touches. Run this in several time zones on Linux (TZ=...).
#[test]
fn a_night_asleep_stands_in_each_day_it_touches() {
    let places = fresh("night");
    let monday = at(2026, 11, 2, 9, 0);
    let mut k = Keeper::default();
    run(&mut k, &places, monday, monday + 9 * HOUR, &|_| vec![own()]);
    run(&mut k, &places, monday + DAY_SECONDS, monday + DAY_SECONDS + 9 * HOUR, &|_| vec![own()]);
    // And over a weekend.
    let friday = at(2026, 11, 6, 9, 0);
    run(&mut k, &places, friday, friday + 9 * HOUR, &|_| vec![own()]);
    run(&mut k, &places, friday + 3 * DAY_SECONDS, friday + 3 * DAY_SECONDS + HOUR, &|_| vec![own()]);
    let text = |d: i64| day(Lang::En, &places, to_days(2026, 11, d));
    let count = |days: std::ops::RangeInclusive<i64>| days.map(text).filter(|t| t.contains("no readings until")).count();
    assert_eq!((count(2..=3), count(6..=9)), (2, 4), "{}", (2..=9).map(text).collect::<Vec<_>>().join("\n----\n"));
    assert!(text(7).starts_with("Already so when the day began\nThis computer") || text(7).starts_with("Already so when the day began\nno readings until 2026-11-09 09:00"), "{}", text(7));
    assert!(text(1).starts_with("The diary has nothing for this day.") && text(10).starts_with("The diary has nothing for this day."), "{}", text(10));
    // The report of the Saturday has it too.
    let saturday = begins(to_days(2026, 11, 7));
    let report = crate::diary_text::report(Lang::En, &places, saturday, saturday + DAY_SECONDS, None, &[]).0.join("\n");
    assert!(report.contains("2026-11-06 17:59  no readings until 2026-11-09 09:00") || report.contains("2026-11-06 18:00  no readings until 2026-11-09 09:00"), "{report}");
}

/// 4b. The same weekend while a restart waits. The Sunday has no file of its own, nor has the day in UTC in which it
/// begins, wherever this computer is. So what was so when it began stands in the last file before it.
#[test]
fn n4b_what_waits_stands_in_a_day_that_was_slept_through() {
    let places = fresh("slept-through");
    let friday = at(2026, 11, 6, 9, 0);
    let me = |_: i64| vec![read_by(0, None, &More { restart: true, ..Default::default() })];
    let mut k = Keeper::default();
    run(&mut k, &places, friday, friday + 9 * HOUR, &me);
    run(&mut k, &places, friday + 3 * DAY_SECONDS, friday + 3 * DAY_SECONDS + HOUR, &me);
    let text = day(Lang::En, &places, to_days(2026, 11, 8));
    assert!(text.starts_with("Already so when the day began\n") && text.contains("no readings until 2026-11-09 09:00"), "{text}");
    assert!(text.contains("\nThis computer: a restart is waiting to finish an update, since 2026-11-06 09:00"), "{text}");
}

/// 5a. Another computer was restarted at night. In the morning the first look comes before its first answer, as while
/// the Wi-Fi is not there yet. It is told once, however often the meters are started after it.
#[test]
fn n5a_one_start_is_told_once() {
    let places = fresh("starts");
    let monday = at(2026, 11, 2, 9, 0);
    let (first, second) = (monday - 9 * DAY_SECONDS, monday + 18 * HOUR);
    let nas = move |t: i64| read_by(7, Some("nas"), &More { uptime: Some((t - if t < second { first } else { second + t % 2 }) as u64), ..Default::default() });
    run(&mut Keeper::default(), &places, monday, monday + 8 * HOUR, &|t| vec![own(), nas(t)]);
    for d in 1..6 {
        let morning = monday + d * DAY_SECONDS + d;
        run(&mut Keeper::default(), &places, morning, morning + 2 * HOUR, &|t| vec![own(), if t < morning + 50 { silent(7, None, None) } else { nas(t) }]);
    }
    let all = lines_of(&places);
    let said = changes(Lang::En, &all, monday, monday + 7 * DAY_SECONDS, true);
    let started: Vec<&String> = said.iter().filter(|s| s.contains("nas: started")).collect();
    assert_eq!(started.len(), 1, "{started:#?}");
}

/// 5b. The same for this computer, when its own uptime is not read yet at the first look (more.rs reads it on a thread of
/// its own, after it has opened the disks' counters).
#[test]
fn n5b_this_computers_start_is_told_once_too() {
    let places = fresh("own-starts");
    let monday = at(2026, 11, 2, 9, 0);
    let (first, second) = (monday - 9 * DAY_SECONDS, monday + DAY_SECONDS - 60);
    let me = |t: i64, boot: i64| read_by(0, None, &More { uptime: Some((t - boot) as u64), ..Default::default() });
    run(&mut Keeper::default(), &places, monday, monday + 8 * HOUR, &|t| vec![me(t, first)]);
    // Restarted on Tuesday; then the meters alone are started again, twice.
    for from in [second + 60, second + 2 * HOUR + 1, second + 4 * HOUR] {
        run(&mut Keeper::default(), &places, from, from + HOUR, &|t| vec![if t < from + 50 { own() } else { me(t, second - t % 2) }]);
    }
    let said = changes(Lang::En, &lines_of(&places), monday, monday + 3 * DAY_SECONDS, true);
    assert_eq!(said.iter().filter(|s| s.contains("This computer: started")).count(), 1, "{said:#?}");
}

/// 5c. A second start within ten minutes of the first, as when a driver is installed.
#[test]
fn n5c_a_second_start_within_ten_minutes_is_told() {
    let places = fresh("two-starts");
    let monday = at(2026, 11, 2, 9, 0);
    let me = |t: i64, boot: i64| read_by(0, None, &More { uptime: Some((t - boot) as u64), ..Default::default() });
    run(&mut Keeper::default(), &places, monday, monday + HOUR, &|t| vec![me(t, monday - DAY_SECONDS)]);
    let (one, two) = (monday + HOUR + MINUTE, monday + HOUR + 9 * MINUTE);
    run(&mut Keeper::default(), &places, one + 60, two - 60, &|t| vec![me(t, one)]);
    run(&mut Keeper::default(), &places, two + 60, two + HOUR, &|t| vec![me(t, two)]);
    let said = changes(Lang::En, &lines_of(&places), monday, monday + DAY_SECONDS, true);
    assert_eq!(said.iter().filter(|s| s.contains("started")).count(), 2, "{said:#?}");
}

/// 5d. The same while a computer crashes over and over, each time six minutes after its start.
#[test]
fn n5d_every_crash_of_a_row_is_told() {
    let places = fresh("crashes");
    let monday = at(2026, 11, 2, 9, 0);
    let me = |t: i64, boot: i64| read_by(0, None, &More { uptime: Some((t - boot) as u64), ..Default::default() });
    run(&mut Keeper::default(), &places, monday, monday + HOUR, &|t| vec![me(t, monday - DAY_SECONDS)]);
    for i in 0..10 {
        let boot = monday + HOUR + MINUTE + i * 6 * MINUTE;
        run(&mut Keeper::default(), &places, boot + 60, boot + 5 * MINUTE, &|t| vec![me(t, boot)]);
    }
    let said = changes(Lang::En, &lines_of(&places), monday, monday + DAY_SECONDS, true);
    let told = said.iter().filter(|s| s.contains("started")).count();
    assert_eq!(told, 10, "{said:#?}");
}

/// 5e. This computer sleeps from ten in the evening to nine. Another was started at six in the evening, and at three in
/// the night it restarted to finish an update. In the morning it has been running for longer than when last seen.
#[test]
fn n5e_a_restart_in_the_night_is_told() {
    let places = fresh("night-restart");
    let evening = at(2026, 11, 2, 20, 0);
    let (first, second) = (evening - 2 * HOUR, evening + 7 * HOUR);
    let pc = move |t: i64| read_by(7, Some("pc"), &More { uptime: Some((t - if t < second { first } else { second }) as u64), ..Default::default() });
    let mut k = Keeper::default();
    run(&mut k, &places, evening, evening + 2 * HOUR, &|t| vec![own(), pc(t)]);
    run(&mut k, &places, evening + 13 * HOUR, evening + 20 * HOUR, &|t| vec![own(), pc(t)]);
    let said = changes(Lang::En, &lines_of(&places), evening, evening + DAY_SECONDS, true);
    assert_eq!(said.iter().filter(|s| s.starts_with("2026-11-03 03:00  pc: started")).count(), 1, "{said:#?}");
}

/// 5f. Another computer starts two minutes before a day in UTC begins, and answers a single look after that, as while its
/// network is not ready yet. The file of the day has the older start in a later line than the new one, and the silence
/// began before both. When the meters are started again, the new start is not told a second time. Two readings of one
/// start are a second apart, as they may be.
#[test]
fn n5f_a_start_that_a_single_look_saw_is_told_once() {
    let places = fresh("one-look");
    let midnight = to_days(2026, 11, 3) * DAY_SECONDS;
    let (first, gone, second) = (midnight - 9 * DAY_SECONDS, midnight - 10 * MINUTE, midnight - 2 * MINUTE);
    let (once, again) = (midnight + 50, midnight + 10 * MINUTE + 1);
    let nas = move |t: i64| {
        let boot = if t < gone { first } else { second + t % 2 };
        if t < gone || t == once || t >= again {
            read_by(7, Some("nas"), &More { uptime: Some((t - boot) as u64), ..Default::default() })
        } else {
            silent(7, Some("nas".into()), Some((t - if t < once { gone } else { once }) as u64))
        }
    };
    run(&mut Keeper::default(), &places, midnight - HOUR, midnight + 10 * MINUTE, &|t| vec![own(), nas(t)]);
    run(&mut Keeper::default(), &places, again, again + HOUR, &|t| vec![own(), nas(t)]);
    let said = changes(Lang::En, &lines_of(&places), midnight - HOUR, midnight + DAY_SECONDS, true);
    assert_eq!(said.iter().filter(|s| s.contains("nas: started")).count(), 1, "{said:#?}");
}

/// 2d. The router, not asked for, falls silent twice with five minutes between.
#[test]
fn n2d_two_silences_of_an_unasked_router_are_two() {
    let places = fresh("router-twice");
    let start = at(2026, 11, 3, 9, 0);
    let out = |t: i64| (HOUR..HOUR + 600).contains(&(t - start)) || (HOUR + 900..HOUR + 1500).contains(&(t - start));
    let seen = |asked: bool| {
        move |t: i64| {
            let mut all = if out(t) { vec![reach(Target::Router, Answer::Out), reach(Target::Internet, Answer::Unknown)] } else { vec![reach(Target::Internet, Answer::Yes)] };
            if asked && !out(t) {
                all.push(reach(Target::Router, Answer::Yes));
            }
            vec![read_by(0, None, &More { reach: all, ..Default::default() })]
        }
    };
    run(&mut Keeper::default(), &places, start, start + 4 * HOUR, &seen(false));
    let unasked = month(Lang::En, &places, to_days(2026, 11, 3), start + 4 * HOUR);
    let places = fresh("router-twice-asked");
    run(&mut Keeper::default(), &places, start, start + 4 * HOUR, &seen(true));
    let asked = month(Lang::En, &places, to_days(2026, 11, 3), start + 4 * HOUR);
    let router = |t: &str| t.lines().find(|l| l.starts_with("Router")).unwrap_or("-").to_string();
    assert!(router(&unasked).contains("2 times"), "{unasked}");
    assert_eq!(router(&unasked), router(&asked));
}

/// 7. What is not known goes on and does not end: a count of updates that could not be read this time, and the
/// containers while Docker, or the helper, does not answer.
#[test]
fn what_is_not_known_is_not_over() {
    let places = fresh("not-known");
    let start = at(2026, 11, 2, 9, 0);
    let (lost, found) = (start + 6 * DAY_SECONDS, start + 6 * DAY_SECONDS + HOUR);
    let nas = move |t: i64| {
        let known = !(lost..found).contains(&t);
        let containers = if known { vec![Container { name: "web".into(), standing: Standing::Failed }] } else { vec![] };
        let blind = if known { vec![] } else { vec!["containers".to_string()] };
        read_by(7, Some("nas"), &More { updates: known.then_some(5), containers, blind, ..Default::default() })
    };
    let mut k = Keeper::default();
    let now = start + 9 * DAY_SECONDS;
    run(&mut k, &places, start, now, &|t| vec![own(), nas(t)]);
    let said = changes(Lang::En, &lines_of(&places), start, now, true);
    let text = month(Lang::En, &places, to_days(2026, 11, 2), now);
    assert!(said.iter().all(|s| !s.contains("no longer")) && said.len() == 2, "{said:#?}");
    assert!(text.contains("nas: updates have been waiting for 8 days. Now waiting: 5.") || text.contains("nas: updates have been waiting for 9 days. Now waiting: 5."), "{text}");
    // In the hour itself nobody knows how many.
    let places = fresh("not-known-now");
    run(&mut Keeper::default(), &places, start, found - 60, &|t| vec![own(), nas(t)]);
    let text = month(Lang::En, &places, to_days(2026, 11, 2), found - 60);
    assert!(text.contains("nas: updates have been waiting for 6 days.\n"), "{text}");
}

/// The same for a listed computer, whose helper has stopped or whose Docker does not answer: it says so in its own answer, and
/// nothing is told as over until it can look again and finds nothing.
#[test]
fn a_listed_computer_that_cannot_look_reports_nothing_over() {
    let start = at(2026, 11, 2, 9, 0);
    let (lost, found, now) = (start + 6 * HOUR, start + 12 * HOUR, start + 18 * HOUR);
    for (word, asks) in [("helper", true), ("containers", true), ("disks", false)] {
        let places = fresh("listed-blind");
        let answer = |t: i64| {
            let ill = r#""containers":[{"name":"web","state":"failed"}],"disks":[{"name":"WD Red","health":"bad","tag":7}],"blind":[]"#;
            let rest = if t < lost { ill.to_string() } else if t < found { format!(r#""containers":[],"disks":[],"blind":["{word}"]"#) } else { r#""containers":[],"disks":[],"blind":[]"#.into() };
            let read = crate::other::read(format!(r#"{{"host":"nas","uptime":{},{rest}}}"#, t - start + 90_000).as_bytes()).unwrap();
            let f = Facts { drives: &read.drives, more: &read.more, hot: [None; 2], celsius: [None; 2], wanted: [None; 2] };
            one(7, Some(read.host.clone()), &f, &Rules::default())
        };
        run(&mut Keeper::default(), &places, start, now, &|t| vec![own(), answer(t)]);
        let over = |from: i64, to: i64| changes(Lang::En, &lines_of(&places), from, to, true).into_iter().filter(|s| s.contains("no longer")).collect::<Vec<_>>();
        let (early, late) = (over(start, found), over(found, now));
        assert_eq!((early.iter().any(|s| s.contains("web")), late.iter().any(|s| s.contains("web"))), (!asks, asks), "{word}: {early:?} {late:?}");
        assert_eq!((early.iter().any(|s| s.contains("WD Red")), late.iter().any(|s| s.contains("WD Red"))), (word == "containers", word != "containers"), "{word}: {early:?} {late:?}");
    }
}

/// 8. "Now" is now, and not the beginning of the day.
#[test]
fn the_count_now_is_that_of_now() {
    let places = fresh("count");
    let start = at(2026, 11, 2, 9, 0);
    let left = start + 3 * HOUR;
    let now = start + 6 * HOUR;
    let me = |t: i64| read_by(0, None, &More { updates: Some(if t < left { 7 } else { 1 }), ..Default::default() });
    run(&mut Keeper::default(), &places, start, now, &|t| vec![me(t)]);
    let text = month(Lang::En, &places, to_days(2026, 11, 2), now);
    assert!(text.contains("Now waiting: 1."), "{text}");
}

/// 9. Two solid-state disks of one model that change places at a restart, as sda and sdb may.
#[test]
fn two_disks_that_change_places_keep_their_wear() {
    let places = fresh("swap");
    let start = at(2026, 11, 2, 9, 0);
    let nas = move |t: i64| {
        let wear = |place: &str, tag, used| Wear { name: format!("{place} Samsung SSD 870 EVO 1TB"), tag, used };
        read_by(7, Some("nas"), &More { wear: if t < start + HOUR { vec![wear("sda", 7, 12), wear("sdb", 9, 3)] } else { vec![wear("sda", 9, 3), wear("sdb", 7, 12)] }, ..Default::default() })
    };
    run(&mut Keeper::default(), &places, start, start + 2 * HOUR, &|t| vec![own(), nas(t)]);
    let said = changes(Lang::En, &lines_of(&places), start, start + 2 * HOUR, true);
    assert!(said.is_empty(), "nothing was worn: {said:#?}");
    let text = month(Lang::En, &places, to_days(2026, 11, 2), start + 2 * HOUR);
    assert!(text.contains("\nnas, sda Samsung SSD 870 EVO 1TB: 3%\nnas, sdb Samsung SSD 870 EVO 1TB: 12%"), "{text}");
    // Three behind one card: with tags each has its figure, without them none has.
    for (tags, count) in [([5, 6, 7], 3), ([0; 3], 0), ([5, 6, 0], 2)] {
        let places = fresh("card-of-disks");
        let wear = |i: usize| Wear { name: "bus/0 SAMSUNG".into(), tag: tags[i], used: [91, 4, 2][i] };
        run(&mut Keeper::default(), &places, start, start + HOUR, &|_| vec![own(), read_by(7, Some("nas"), &More { wear: (0..3).map(wear).collect(), ..Default::default() })]);
        let text = month(Lang::En, &places, to_days(2026, 11, 2), start + HOUR);
        assert_eq!(text.lines().filter(|l| l.starts_with("nas, bus/0 SAMSUNG")).count(), count, "{text}");
    }
}

/// 10. The day view goes by the local day, and a file by the day in UTC, which west of Greenwich begins on the evening
/// before. Run this in several time zones on Linux (TZ=America/New_York).
#[test]
fn today_is_told_from_its_morning_in_every_time_zone() {
    let places = fresh("america");
    let start = at(2026, 11, 2, 9, 0);
    let me = |_: i64| read_by(0, None, &More { restart: true, ..Default::default() });
    let mut k = Keeper::default();
    let noon = at(2026, 11, 10, 12, 0);
    run(&mut k, &places, start, noon, &|t| vec![me(t)]);
    let text = day(Lang::En, &places, to_days(2026, 11, 10));
    assert!(text.starts_with("Already so when the day began\nThis computer: a restart is waiting to finish an update, since 2026-11-02 09:00\n\nWhat changed\nNothing.\n\nFree space on the drives\nThis computer, /: "), "{text}");
    assert!(day(Lang::En, &places, to_days(2026, 11, 11)).starts_with("The diary has nothing for this day."), "tomorrow");
    // Half an hour after midnight the person's own day has its room too, though no day in UTC began in it. Where the
    // clock is that of UTC, both days are one.
    let places = fresh("early");
    run(&mut Keeper::default(), &places, at(2026, 11, 9, 9, 0), at(2026, 11, 10, 0, 30), &|t| vec![me(t)]);
    let text = day(Lang::En, &places, to_days(2026, 11, 10));
    assert!(text.ends_with("\n\nFree space on the drives\nThis computer, /: 500.0 GB of 900.0 GB free"), "{text}");
}

/// 11. Another graphics card is another chip.
#[test]
fn a_new_graphics_card_is_not_compared_with_the_old_one() {
    use crate::pack::{from_percent, About, Day, Note, CPU, EMPTY, GPU, GPU_HEAT};
    let places = fresh("card");
    std::fs::create_dir_all(&places.own).unwrap();
    let today = to_days(2026, 11, 20);
    let write = |d: i64, card: &str, heat: u8| {
        let mut day = Day::new(d);
        for row in &mut day.rows {
            let mut r = EMPTY;
            (r[CPU], r[GPU], r[GPU_HEAT]) = (from_percent(10.0), from_percent(35.0), heat);
            *row = Some(r);
        }
        day.notes.push(Note { row: 0, about: About::Gpu, text: card.into() });
        std::fs::write(places.own.join(crate::dates::write(d)).with_extension("hudlog"), day.pack()).unwrap();
    };
    (1..=3).for_each(|d| write(today - d, "NVIDIA GeForce RTX 5080", 68));
    (91..=96).for_each(|d| write(today - d, "NVIDIA GeForce GTX 1650", 51));
    let (_, heats) = crate::patterns::look(&places, today * DAY_SECONDS + HOUR, None);
    assert!(heats.is_empty(), "{heats:?}");
    // The same card, hotter: that is told.
    let places = fresh("one-card");
    std::fs::create_dir_all(&places.own).unwrap();
    for (d, heat) in (1..=3).map(|d| (d, 68)).chain((91..=96).map(|d| (d, 51))) {
        let mut day = Day::new(today - d);
        for row in &mut day.rows {
            let mut r = EMPTY;
            (r[CPU], r[GPU], r[GPU_HEAT]) = (from_percent(10.0), from_percent(35.0), heat);
            *row = Some(r);
        }
        day.notes.push(Note { row: 0, about: About::Gpu, text: "NVIDIA GeForce GTX 1650".into() });
        std::fs::write(places.own.join(crate::dates::write(today - d)).with_extension("hudlog"), day.pack()).unwrap();
    }
    let (_, heats) = crate::patterns::look(&places, today * DAY_SECONDS + HOUR, None);
    assert!(heats[0].1.iter().any(|h| h.part == "GPU" && h.by > 16.0), "{heats:?}");
}

/// 12. The words for one day, in each language.
#[test]
fn words() {
    let now = at(2026, 11, 20, 12, 0);
    let places = fresh("words");
    for d in 0..=60 {
        let l = Line::new(now - d * DAY_SECONDS, What::Space, Kind::Drive, "", "D:").with("free", ((10 + d * 8) as i64) << 30).with("total", 1000 << 30);
        crate::diary::add(&places.own, crate::dates::day_of(l.at), &[l]).unwrap();
    }
    let said = |l| month(l, &places, to_days(2026, 11, 20), now).lines().find(|l| l.contains("10.0 GB")).unwrap().to_string();
    assert!(said(Lang::En).ends_with("it is full in about a day.") && said(Lang::Es).ends_with("estará llena en aproximadamente un día."), "{}", said(Lang::Es));
}

/// How long the Diary window and the page read, and how often the disk is written on an ordinary day.
#[test]
fn a_month_of_large_days_and_the_writes_of_an_ordinary_day() {
    let places = fresh("large");
    let first = to_days(2026, 11, 1);
    for d in first..first + 30 {
        let lines: Vec<Line> = (0..3000i64)
            .map(|i| Line::new(d * DAY_SECONDS + i * 28, if i % 2 == 0 { What::Began } else { What::Ended }, Kind::Service, "", &format!("service-{}", i % 40)).with("since", d * DAY_SECONDS + i * 28 - 28 * (i % 2)).with("out", 28))
            .collect();
        crate::diary::add(&places.own, d, &lines).unwrap();
    }
    let began = std::time::Instant::now();
    let text = month(Lang::En, &places, first + 3, (first + 40) * DAY_SECONDS) + &day(Lang::En, &places, first + 3);
    let took = began.elapsed();
    println!("a month of 90,000 lines and a day of it: {took:?}, {} letters", text.len());
    assert!(took.as_secs() < 30, "{took:?}");

    let places = fresh("writes");
    let mut k = Keeper::default();
    let start = at(2026, 11, 2, 0, 0);
    let (mut writes, mut size) = (0, 0);
    for t in (start..start + DAY_SECONDS).step_by(10) {
        let hour = (t - start) / HOUR;
        let me = read_by(0, None, &More { restart: hour > 15, updates: Some((hour > 9) as u32 * 3), uptime: Some((t - start) as u64 + 99_999), reach: vec![reach(Target::Internet, if hour == 13 && t % HOUR < 300 { Answer::Out } else { Answer::Yes })], ..Default::default() });
        k.look(&places, &Seen { all: vec![me], top: Some(4e7) }, t, true);
        let now: u64 = std::fs::read_dir(&places.own).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum();
        writes += (now != size) as u32;
        size = now;
    }
    assert!(writes < 40);
}
