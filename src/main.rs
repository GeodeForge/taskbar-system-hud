#![cfg_attr(windows, windows_subsystem = "windows")]

/// A saved setting's name: a wide string for the Windows registry, plain text in the Linux settings file.
#[cfg(windows)]
macro_rules! name {
    ($text:literal) => {
        windows::core::w!($text)
    };
}
#[cfg(unix)]
macro_rules! name {
    ($text:literal) => {
        $text
    };
}

/// Marks a message kept in a constant, so that the test in lang.rs finds it and checks it has its translations.
macro_rules! texts {
    ($text:expr) => {
        $text
    };
}

#[cfg(windows)]
type Name = windows::core::PCWSTR;
#[cfg(unix)]
type Name = &'static str;

#[cfg(windows)]
mod afterburner;
mod alert;
mod aside;
#[cfg(windows)]
mod amd;
#[cfg(windows)]
mod archive;
#[cfg(windows)]
mod ask;
#[cfg(windows)]
mod band;
mod book;
#[cfg(windows)]
mod chart;
mod choices;
#[cfg_attr(unix, path = "linux/clock.rs")]
mod clock;
mod connector;
#[cfg(windows)]
mod counters;
#[cfg(windows)]
mod csv;
mod dates;
mod diary;
#[cfg(windows)]
mod diary_box;
mod diary_sums;
mod diary_text;
#[cfg(test)]
mod diary_weeks;
mod drives;
#[cfg(windows)]
mod early;
mod lang;
#[cfg_attr(unix, path = "linux/detail.rs")]
mod detail;
#[cfg(windows)]
mod dismiss;
#[cfg(windows)]
mod heat;
#[cfg(windows)]
mod helper;
mod log;
mod more;
#[cfg(windows)]
mod news;
#[cfg(windows)]
mod limits;
#[cfg(windows)]
mod look;
#[cfg(windows)]
mod locked;
#[cfg(windows)]
mod mark;
#[cfg(windows)]
mod outside;
#[cfg(windows)]
mod own;
mod now;
mod pack;
mod other;
mod patterns;
mod phone;
mod power;
#[cfg(windows)]
mod power_read;
#[cfg(unix)]
use linux::power as power_read;
#[cfg(windows)]
mod phone_box;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod place;
#[cfg(windows)]
mod remote;
mod rate;
mod report;
mod serve;
#[cfg(windows)]
mod share;
#[cfg(windows)]
mod sample;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod shelf;
#[cfg(windows)]
mod smooth;
#[cfg(windows)]
mod span;
mod stopped;
#[cfg(windows)]
mod store;
#[cfg(windows)]
mod summary;
#[cfg(windows)]
mod speed;
#[cfg(all(windows, test))]
mod trial;
#[cfg(windows)]
mod turn;
#[cfg(windows)]
mod unplugged_box;
#[cfg(windows)]
mod viewer;
#[cfg(windows)]
mod wake;
mod warn;
#[cfg(windows)]
mod warn_box;
mod watched;
#[cfg(windows)]
mod watched_box;
#[cfg(unix)]
mod json;
#[cfg(windows)]
mod kept;
#[cfg(unix)]
mod linux;

#[cfg(unix)]
use linux::{read_number, save_number, OWN_KEY};

#[cfg(windows)]
include!("desktop.rs");

/// A number brought between two others that are worked out, such as from the size of a screen. Where those two cross, the
/// lower one holds. `clamp` ends the program there.
#[cfg(windows)]
fn within<T: PartialOrd>(number: T, low: T, high: T) -> T {
    let number = if number > high { high } else { number };
    if number < low {
        low
    } else {
        number
    }
}

#[cfg(unix)]
fn main() {
    linux::main()
}
