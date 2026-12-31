//! A reading that waits on a device, its driver or another program can take for ever when that is stuck. Each such reading is
//! made by a thread of its own. The loop that wants it waits for a moment and then goes on without it: that figure is
//! missing, the others are there, and nothing else stops. Once one has been missing for a while, the person is told.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a loop that runs each second waits for one of its readings, and for how long an answer that came too late still counts.
pub const MOMENT: Duration = Duration::from_millis(500);
pub const FRESH: Duration = Duration::from_secs(5);

/// The readings of devices that owe an answer, by their numbers, each with the moment from which that is worth telling.
static OWED: Mutex<BTreeMap<u64, Instant>> = Mutex::new(BTreeMap::new());
/// How long past its time an answer may be before the person is told, and the longest time that a device is given. What has
/// more of it, such as the search for updates, may well take long.
const TOLD_AFTER: Duration = Duration::from_secs(30);
const DEVICE: Duration = Duration::from_secs(60);

/// Whether a device has given no answer for so long that the person is told.
pub fn stuck() -> bool {
    OWED.lock().unwrap().values().any(|from| *from <= Instant::now())
}

/// A reading with a thread of its own. It is asked with `A` and gives `T`.
pub struct Aside<A, T> {
    ask: Sender<(A, Instant)>,
    told: Receiver<T>,
    patience: Duration,
    fresh: Duration,
    /// When the answer that has not come yet was asked for.
    owed: Option<Instant>,
    /// Since when there is no answer that could be used.
    missing: Option<Instant>,
    asked: u64,
    /// How many questions have an answer that came in time to be used.
    answered: Arc<AtomicU64>,
    number: u64,
}

impl<A, T> Drop for Aside<A, T> {
    fn drop(&mut self) {
        OWED.lock().unwrap().remove(&self.number);
    }
}

impl<A: Send + 'static, T: Send + 'static> Aside<A, T> {
    /// `make` runs in the new thread, because what a driver gives may belong to the thread that asked it.
    pub fn start<W: FnMut(A) -> T>(patience: Duration, fresh: Duration, make: impl FnOnce() -> W + Send + 'static) -> Aside<A, T> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let (ask, asked) = channel::<(A, Instant)>();
        let (tell, told) = channel();
        let answered = Arc::new(AtomicU64::new(0));
        let count = answered.clone();
        // Without room for one more thread nobody listens, and the reading is missing.
        let _ = std::thread::Builder::new().spawn(move || {
            #[cfg(windows)]
            unsafe {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut work = make();
            for (n, (what, since)) in (1u64..).zip(asked) {
                let answer = work(what);
                if since.elapsed() < fresh {
                    // Nothing is owed any more, also where nobody asks again, as of a disk that was unplugged since.
                    let mut all = OWED.lock().unwrap();
                    count.store(n, Ordering::Relaxed);
                    all.remove(&number);
                }
                if tell.send(answer).is_err() {
                    return;
                }
            }
        });
        Aside { ask, told, patience, fresh, owed: None, missing: None, asked: 0, answered, number }
    }

    /// One for a loop that runs each second.
    pub fn each_second<W: FnMut(A) -> T>(make: impl FnOnce() -> W + Send + 'static) -> Aside<A, T> {
        Aside::start(MOMENT, FRESH, make)
    }

    /// What the reading gives, or None if it takes longer than its time. It is not asked again before it has answered. A driver that
    /// always takes a little too long still has a figure: its last answer counts while it is fresh.
    pub fn ask(&mut self, what: A) -> Option<T> {
        let mut late = None;
        if let Some(since) = self.owed {
            let answer = self.told.try_recv().ok()?;
            self.owed = None;
            late = Some(answer).filter(|_| since.elapsed() < self.fresh);
        }
        let asked = Instant::now();
        if self.ask.send((what, asked)).is_err() {
            return late;
        }
        self.asked += 1;
        let answer = self.told.recv_timeout(self.patience).ok();
        self.owed = answer.is_none().then_some(asked);
        if answer.is_some() || late.is_some() {
            self.missing = None;
        }
        self.owe(asked);
        answer.or(late)
    }

    /// Writes down what is owed, by the first question that has had no answer to use.
    fn owe(&mut self, asked: Instant) {
        let since = self.owed.map(|_| *self.missing.get_or_insert(asked));
        let mut all = OWED.lock().unwrap();
        // The answer may have come just now, and its thread has paid the debt before it was written down.
        match since.filter(|_| self.patience < DEVICE && self.answered.load(Ordering::Relaxed) < self.asked) {
            Some(since) => _ = all.insert(self.number, since + self.patience * 2 + TOLD_AFTER),
            None => _ = all.remove(&self.number),
        }
    }

    /// Whether an answer has not come yet.
    pub fn owes(&self) -> bool {
        self.owed.is_some()
    }
}

/// Asks the same of many places, such as each drive for its room. The one that does not answer keeps the thread that waits for
/// it, and the others are asked by a new one.
pub struct Each<T> {
    make: fn(&str) -> T,
    patience: Duration,
    fresh: Duration,
    free: Option<Aside<String, T>>,
    stuck: Vec<(String, Aside<String, T>)>,
}

impl<T: Send + 'static> Each<T> {
    pub fn new(patience: Duration, fresh: Duration, make: fn(&str) -> T) -> Each<T> {
        Each { make, patience, fresh, free: None, stuck: Vec::new() }
    }

    pub fn ask(&mut self, place: &str) -> Option<T> {
        let make = self.make;
        let mut one = match self.stuck.iter().position(|s| s.0 == place) {
            Some(at) => self.stuck.swap_remove(at).1,
            None => self.free.take().unwrap_or_else(|| Aside::start(self.patience, self.fresh, move || move |place: String| make(&place))),
        };
        let answer = one.ask(place.to_string());
        if one.owes() {
            self.stuck.push((place.to_string(), one));
        } else {
            self.free = Some(one);
        }
        answer
    }

    /// How many places have not answered yet.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.stuck.len()
    }

    /// Forgets the places that are not there any more, and with them what they owe: nobody will ask them again.
    pub fn keep(&mut self, there: impl Fn(&str) -> bool) {
        self.stuck.retain(|s| there(&s.0));
    }
}

/// Does something once and waits for it no longer than `patience`.
pub fn once<T: Send + 'static>(patience: Duration, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    #[cfg(all(test, windows))]
    let work = {
        let lent = crate::trial::lend();
        move || {
            lent.take();
            work()
        }
    };
    let mut work = Some(work);
    Aside::start(patience, patience, || move |()| work.take().map(|w| w())).ask(()).flatten()
}

type Link = Aside<bool, (bool, Option<String>)>;

/// The connections whose traffic the Net meter counts, in the words of detail.rs, asked for aside: the adapters' drivers give
/// them, and Windows' list of networks. The log, the web page and the top speed all ask here. None while there is no answer.
pub fn connection(names: bool) -> Option<Option<String>> {
    static ONE: Mutex<Option<Link>> = Mutex::new(None);
    connection_by(&ONE, names, crate::detail::connection)
}

/// How long the words of a connection count. The log asks for them each half minute.
const LINK_FRESH: Duration = Duration::from_secs(90);

fn connection_by(one: &Mutex<Option<Link>>, names: bool, read: fn(bool) -> Option<String>) -> Option<Option<String>> {
    let mut one = one.lock().unwrap();
    let one = one.get_or_insert_with(|| Aside::start(MOMENT, LINK_FRESH, move || move |names| (names, read(names))));
    // One asked with the networks' names is no answer for somebody who has just turned those off.
    one.ask(names).filter(|said| said.0 == names).map(|said| said.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::sync::Arc;

    /// A driver that hangs holds nobody up, is asked once and not each time, and gives its figure again when it is well.
    #[test]
    fn a_reading_that_hangs_is_missing_and_comes_back() {
        let gate = Arc::new(Mutex::new(()));
        let asked = Arc::new(AtomicU32::new(0));
        let (door, count) = (gate.clone(), asked.clone());
        let mut one = Aside::start(Duration::from_millis(100), Duration::from_millis(500), move || {
            move |n: u32| {
                count.fetch_add(1, Ordering::SeqCst);
                drop(door.lock().unwrap());
                n
            }
        });
        // The first may wait for its thread on a busy computer.
        while one.ask(1).is_none() {}
        assert!(!one.owes());
        let held = gate.lock().unwrap();
        let before = asked.load(Ordering::SeqCst);
        let began = Instant::now();
        for _ in 0..50 {
            assert_eq!(one.ask(2), None);
        }
        assert!(began.elapsed() < Duration::from_secs(5), "only the first of them waits: {:?}", began.elapsed());
        std::thread::sleep(Duration::from_millis(600));
        assert!(asked.load(Ordering::SeqCst) <= before + 1);
        drop(held);
        // What it says of the time when it hung is too old.
        let mut said = one.ask(3);
        while said.is_none() {
            said = one.ask(3);
        }
        assert_eq!(said, Some(3));
    }

    /// A device that owes an answer is told of after a while, until it answers or is no longer asked. What may take long is not.
    #[test]
    fn a_device_that_hangs_is_told_of() {
        let from = |number: u64| OWED.lock().unwrap().get(&number).copied();
        let gate = Arc::new(Mutex::new(()));
        let held = gate.lock().unwrap();
        let slow = |patience: Duration| {
            let door = gate.clone();
            Aside::start(patience, Duration::from_secs(5), move || move |()| drop(door.lock().unwrap()))
        };
        let mut device = slow(Duration::from_millis(50));
        assert_eq!((device.ask(()), device.ask(())), (None, None));
        let told = from(device.number).unwrap();
        assert!(told > Instant::now() + Duration::from_secs(20) && told < Instant::now() + Duration::from_secs(40));
        OWED.lock().unwrap().insert(device.number, Instant::now());
        assert!(stuck());
        let gone = slow(Duration::from_millis(50));
        let number = gone.number;
        let mut gone = gone;
        gone.ask(());
        assert!(from(number).is_some());
        drop(gone);
        assert_eq!(from(number), None);
        drop(held);
        while device.ask(()).is_none() {}
        assert_eq!(from(device.number), None);
    }

    /// What was owed is paid as the answer comes, also where nobody asks again: a disk that took long once and was then
    /// unplugged, or a reading that was switched off meanwhile.
    #[test]
    fn an_answer_that_comes_late_is_owed_no_longer() {
        let gate = Arc::new(Mutex::new(()));
        let held = gate.lock().unwrap();
        let door = gate.clone();
        let mut one = Aside::start(Duration::from_millis(50), Duration::from_secs(60), move || move |()| drop(door.lock().unwrap()));
        assert_eq!(one.ask(()), None);
        let owed = |number: u64| OWED.lock().unwrap().contains_key(&number);
        assert!(owed(one.number));
        drop(held);
        let began = Instant::now();
        while owed(one.number) {
            assert!(began.elapsed() < Duration::from_secs(20), "nobody asks again");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A place that hangs and is then gone is forgotten, and nothing is told of it any more.
    #[test]
    fn a_place_that_is_gone_owes_nothing() {
        fn room(place: &str) -> usize {
            if place != "a" {
                std::thread::sleep(Duration::from_secs(600));
            }
            place.len()
        }
        let mut each = Each::new(Duration::from_millis(50), Duration::from_secs(60), room);
        assert_eq!([each.ask("E:"), each.ask("F:")], [None, None]);
        let numbers = each.stuck.iter().map(|s| s.1.number).collect::<Vec<_>>();
        let owed = || numbers.iter().map(|n| OWED.lock().unwrap().contains_key(n)).collect::<Vec<_>>();
        assert_eq!(owed(), [true, true]);
        each.keep(|place| place == "a" || place == "F:");
        assert_eq!(owed(), [false, true]);
    }

    /// Answers that always come too late to be used are a reading that is missing, and it is told as long as that lasts.
    #[test]
    fn one_that_always_answers_too_late_is_told_of() {
        let mut one = Aside::start(Duration::from_millis(20), Duration::from_millis(40), || {
            |()| std::thread::sleep(Duration::from_millis(120))
        });
        let from = |number: u64| OWED.lock().unwrap().get(&number).copied();
        assert_eq!(one.ask(()), None);
        let first = from(one.number).unwrap();
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!((one.ask(()), from(one.number)), (None, Some(first)));
        }
    }

    /// The connection's words are missing while they are not known, and no network's name is given to somebody who has turned
    /// those off since the question.
    #[test]
    fn a_connection_that_hangs_holds_nobody_up() {
        static GATE: Mutex<()> = Mutex::new(());
        static ONE: Mutex<Option<Link>> = Mutex::new(None);
        fn read(names: bool) -> Option<String> {
            drop(GATE.lock().unwrap());
            Some(if names { "Wi-Fi Home" } else { "Wi-Fi" }.into())
        }
        let ask = |names| connection_by(&ONE, names, read);
        let held = GATE.lock().unwrap();
        let began = Instant::now();
        assert_eq!([ask(true), ask(true), ask(true)], [None, None, None]);
        assert!(began.elapsed() < Duration::from_secs(5));
        drop(held);
        std::thread::sleep(Duration::from_millis(300));
        let held = GATE.lock().unwrap();
        assert_eq!(ask(false), None, "what came late has the name in it");
        drop(held);
        let mut said = ask(false);
        while said.is_none() {
            said = ask(false);
        }
        assert_eq!(said, Some(Some("Wi-Fi".into())));
    }

    /// One that is always a little slower than the time it has gives its last figure, and not none at all.
    #[test]
    fn a_slow_reading_gives_its_last_figure() {
        let mut one = Aside::start(Duration::from_millis(20), Duration::from_secs(20), || {
            |n: u32| {
                std::thread::sleep(Duration::from_millis(60));
                n
            }
        });
        assert_eq!(one.ask(1), None);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(one.ask(2), Some(1));
    }

    /// One drive that hangs is missing, and the others are read all the same, each time.
    #[test]
    fn one_place_that_hangs_leaves_the_others() {
        fn room(place: &str) -> usize {
            if place == "stuck" {
                std::thread::sleep(Duration::from_secs(600));
            }
            place.len()
        }
        let mut each = Each::new(Duration::from_millis(300), Duration::from_secs(1), room);
        let began = Instant::now();
        for _ in 0..5 {
            assert_eq!(["a", "stuck", "abc"].map(|p| each.ask(p)), [Some(1), None, Some(3)]);
        }
        assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
        assert_eq!(each.stuck.len(), 1);
    }
}
