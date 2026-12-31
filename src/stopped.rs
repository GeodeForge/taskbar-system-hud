//! How this computer stopped the last time, for the line in the diary that says it was started: shut down as it should
//! be, or without warning, as in a crash or a power cut. It only reads. On Windows it asks Windows' own System log, which
//! every signed-in account may read. On Linux the program leaves a note for itself: the system ends each service with a
//! signal when it shuts down, and after a crash there was none.

/// How it stopped, as it stands in the diary's figure "stop".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    InOrder = 1,
    WithoutWarning = 2,
}

impl Stop {
    pub fn read(figure: i64) -> Option<Stop> {
        [Stop::InOrder, Stop::WithoutWarning].into_iter().find(|s| *s as i64 == figure)
    }
}

/// Before the start at `boot`, in seconds since 1970. None where it cannot be known.
#[cfg(windows)]
pub fn before(boot: i64) -> Option<Stop> {
    judge(&events::read()?, boot)
}

/// What Windows notes at its ends and starts, by the numbers of its events: 12 the system has started, 13 it is shutting
/// down (Kernel-General); 6005 and 6006 its log was started and ended, 6008 the shutdown before was not expected
/// (EventLog); 41 it started without a clean shutdown (Kernel-Power). The newest first.
#[cfg(any(windows, test))]
fn judge(events: &[(u32, i64)], boot: i64) -> Option<Stop> {
    // The start itself is known to some seconds, and what is noted at it comes within minutes.
    if events.iter().any(|(id, at)| matches!(id, 41 | 6008) && (boot - 60..boot + 900).contains(at)) {
        return Some(Stop::WithoutWarning);
    }
    let mut earlier = events.iter().filter(|(id, at)| *at < boot + 60 && !(matches!(id, 12 | 6005) && *at > boot - 60));
    // Its end stands last before the start. Another start there means that the end between was not noted.
    matches!(earlier.next()?.0, 13 | 6006).then_some(Stop::InOrder)
}

#[cfg(windows)]
mod events {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::EventLog::*;

    const ASKED: PCWSTR = w!(
        "*[System[(Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41) or \
         (Provider[@Name='Microsoft-Windows-Kernel-General'] and (EventID=12 or EventID=13)) or \
         (Provider[@Name='EventLog'] and (EventID=6005 or EventID=6006 or EventID=6008))]]"
    );
    /// More than the ends and starts of a few days.
    const MOST: usize = 24;

    struct Handle(EVT_HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = unsafe { EvtClose(self.0) };
        }
    }

    /// The newest of them, each with its number and its time. None if the log cannot be read.
    pub fn read() -> Option<Vec<(u32, i64)>> {
        unsafe {
            let all = Handle(EvtQuery(None, w!("System"), ASKED, (EvtQueryChannelPath.0 | EvtQueryReverseDirection.0) as u32).ok()?);
            let mut found = Vec::new();
            while found.len() < MOST {
                let mut one = [0isize; 1];
                let mut count = 0;
                if EvtNext(all.0, &mut one, 5000, 0, &mut count).is_err() || count == 0 {
                    break;
                }
                let one = Handle(EVT_HANDLE(one[0]));
                found.extend(text(&one).and_then(|t| super::event_in(&t)));
            }
            Some(found)
        }
    }

    unsafe fn text(one: &Handle) -> Option<String> {
        let mut words = vec![0u16; 16 << 10];
        let (mut used, mut parts) = (0, 0);
        EvtRender(None, one.0, EvtRenderEventXml.0 as u32, (words.len() * 2) as u32, Some(words.as_mut_ptr() as *mut _), &mut used, &mut parts).ok()?;
        Some(String::from_utf16_lossy(&words[..(used as usize / 2).min(words.len())]))
    }
}

/// An event's number and time in Windows' own XML: <EventID Qualifiers='0'>6006</EventID> and SystemTime='2026-12-21T14:24:43.1Z'.
#[cfg(any(windows, test))]
fn event_in(xml: &str) -> Option<(u32, i64)> {
    let id = xml.split_once("<EventID")?.1.split_once('>')?.1.split_once('<')?.0.trim().parse().ok()?;
    let time = xml.split_once("SystemTime=")?.1.get(1..20)?;
    let (day, clock) = time.split_once('T')?;
    let parts: Vec<i64> = clock.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let [h, m, s] = parts[..] else { return None };
    Some((id, crate::dates::read(day)? * crate::dates::DAY_SECONDS + h * 3600 + m * 60 + s))
}

#[cfg(unix)]
pub use note::{before, start};

#[cfg(unix)]
mod note {
    use super::Stop;
    use std::ffi::CString;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicPtr, Ordering};
    use std::sync::OnceLock;

    /// In the program's own folder: "running" while it runs, and "ended" once it was asked to end.
    const NOTE: &str = "last-end";
    const RUNNING: &[u8] = b"running\n";
    const ENDED: &[u8] = b"ended\n";

    /// The note's path for the signal, which may only use what is there already.
    static PATH: AtomicPtr<libc::c_char> = AtomicPtr::new(std::ptr::null_mut());
    /// What the note said when the program started: whether it was ended, and when.
    static LAST: OnceLock<Option<(bool, i64)>> = OnceLock::new();

    /// Reads the note of the run before, and leaves a new one when this run is asked to end.
    pub fn start(folder: &Path) {
        let file = folder.join(NOTE);
        let _ = LAST.set(read(&file));
        // On the disk at once: a power cut in the next minute must not leave the note of the run before.
        let _ = std::fs::File::create(&file).and_then(|mut f| f.write_all(RUNNING).and_then(|_| f.sync_all()));
        let Ok(path) = CString::new(file.as_os_str().as_bytes()) else { return };
        PATH.store(path.into_raw(), Ordering::SeqCst);
        unsafe {
            let mut act: libc::sigaction = std::mem::zeroed();
            act.sa_sigaction = on_end as extern "C" fn(libc::c_int) as usize;
            // The last comes when a terminal is closed, unless it was started with nohup, which stays as it is.
            for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
                let mut was: libc::sigaction = std::mem::zeroed();
                libc::sigaction(signal, std::ptr::null(), &mut was);
                if was.sa_sigaction != libc::SIG_IGN {
                    libc::sigaction(signal, &act, std::ptr::null_mut());
                }
            }
        }
    }

    fn read(file: &Path) -> Option<(bool, i64)> {
        let said = std::fs::read(file).ok()?;
        let at = std::fs::metadata(file).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
        [(RUNNING, false), (ENDED, true)].iter().find(|w| w.0 == said).map(|w| (w.1, at))
    }

    /// Only calls that are allowed in a signal. The log needs no more, since each of its rows is written whole.
    extern "C" fn on_end(_: libc::c_int) {
        unsafe {
            let path = PATH.load(Ordering::SeqCst);
            let file = libc::open(path, libc::O_WRONLY | libc::O_TRUNC);
            if file >= 0 {
                libc::write(file, ENDED.as_ptr() as *const _, ENDED.len());
                libc::fsync(file);
            }
            libc::_exit(0);
        }
    }

    pub fn before(boot: i64) -> Option<Stop> {
        judge(*LAST.get()?, boot)
    }

    fn judge(last: Option<(bool, i64)>, boot: i64) -> Option<Stop> {
        match last? {
            // It ran until the computer went, whenever its note was written.
            (false, at) if at < boot => Some(Stop::WithoutWarning),
            // However long the computer was off then.
            (true, at) if at < boot + 60 => Some(Stop::InOrder),
            _ => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_note_tells_an_end_from_a_crash() {
            let boot = 1_000_000;
            assert_eq!(judge(Some((true, boot - 20)), boot), Some(Stop::InOrder));
            assert_eq!(judge(Some((false, boot - 90_000)), boot), Some(Stop::WithoutWarning));
            // Shut down in the evening and started in the morning, or after the holidays.
            assert_eq!([1860, 36_000, 20 * 86_400].map(|off| judge(Some((true, boot - off)), boot)), [Some(Stop::InOrder); 3]);
            // The computer did not stop at all since the note was written.
            assert_eq!([judge(Some((false, boot + 500)), boot), judge(Some((true, boot + 500)), boot), judge(None, boot)], [None; 3]);
        }

        const FOLDER: &str = "HUD_NOTE_FOLDER";

        /// The other process of the test below.
        #[test]
        #[ignore = "waits to be ended"]
        fn runs_until_it_is_ended() {
            let Ok(folder) = std::env::var(FOLDER) else { return };
            start(Path::new(&folder));
            std::thread::sleep(std::time::Duration::from_secs(60));
        }

        /// The real signal, in a process of its own: the note says "running" while it runs and "ended" after it was asked
        /// to end, and still "running" after it was killed.
        #[test]
        fn a_signal_leaves_the_note() {
            let folder = std::env::temp_dir().join(format!("hud-note-{}", std::process::id()));
            for (signal, ended) in [(libc::SIGTERM, true), (libc::SIGHUP, true), (libc::SIGKILL, false)] {
                let _ = std::fs::remove_dir_all(&folder);
                std::fs::create_dir_all(&folder).unwrap();
                let mut other = std::process::Command::new(std::env::current_exe().unwrap());
                let mut other = other.args(["--ignored", "--exact", "stopped::note::tests::runs_until_it_is_ended"]).env(FOLDER, &folder).stdout(std::process::Stdio::null()).spawn().unwrap();
                for _ in 0..1000 {
                    if read(&folder.join(NOTE)).is_some() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
                unsafe { libc::kill(other.id() as i32, signal) };
                let gone = other.wait().unwrap();
                assert_eq!((read(&folder.join(NOTE)).unwrap().0, gone.success()), (ended, ended));
            }
            std::fs::remove_dir_all(folder).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_notes_tell_an_end_from_a_crash() {
        let boot = 1_000_000;
        // As on a real computer: its end, the start some seconds later, and the log's own start after that.
        let clean = [(6005, boot + 13), (12, boot + 3), (13, boot - 8), (6006, boot - 17), (6005, boot - 900_000), (12, boot - 900_010)];
        assert_eq!(judge(&clean, boot), Some(Stop::InOrder));
        let crash = [(6005, boot + 13), (6008, boot + 13), (41, boot + 5), (12, boot + 3), (6005, boot - 900_000), (12, boot - 900_010), (13, boot - 900_020)];
        assert_eq!(judge(&crash, boot), Some(Stop::WithoutWarning));
        // A crash before the last start but one is not this one's.
        let older = [(6005, boot + 13), (12, boot + 3), (6006, boot - 17), (6005, boot - 5000), (41, boot - 5005), (12, boot - 5010)];
        assert_eq!(judge(&older, boot), Some(Stop::InOrder));
        // Neither an end nor a word of a crash: not known.
        assert_eq!(judge(&[(12, boot + 3), (6005, boot - 5000), (13, boot - 5020)], boot), None);
        assert_eq!(judge(&[], boot), None);
    }

    #[test]
    fn an_event_is_read_from_its_xml() {
        let xml = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='EventLog'/><EventID Qualifiers='32768'>6006</EventID><TimeCreated SystemTime='2026-12-21T14:24:43.1234567Z'/></System></Event>";
        assert_eq!(event_in(xml), Some((6006, crate::dates::to_days(2026, 12, 21) * 86_400 + 14 * 3600 + 24 * 60 + 43)));
        assert_eq!(event_in("<Event/>"), None);
        assert_eq!([Stop::read(1), Stop::read(2), Stop::read(0)], [Some(Stop::InOrder), Some(Stop::WithoutWarning), None]);
    }

    /// This computer's own log can be read without administrator rights, and holds a start.
    #[cfg(windows)]
    #[test]
    fn the_system_log_can_be_read() {
        let all = events::read().unwrap();
        println!("{all:?}");
        assert!(all.windows(2).all(|w| w[0].1 + 7200 >= w[1].1));
    }
}
