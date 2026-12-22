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
#[cfg(windows)]
mod amd;
#[cfg(windows)]
mod band;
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
mod drives;
mod lang;
#[cfg_attr(unix, path = "linux/detail.rs")]
mod detail;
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
mod mark;
#[cfg(windows)]
mod own;
mod pack;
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
#[cfg(windows)]
mod store;
#[cfg(windows)]
mod summary;
#[cfg(windows)]
mod speed;
#[cfg(windows)]
mod viewer;
#[cfg(windows)]
mod wake;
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

#[cfg(unix)]
fn main() {
    linux::main()
}
