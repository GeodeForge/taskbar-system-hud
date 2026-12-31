//! Whose turn it is to share this computer's readings: the meters' while they run, and before sign-in and after them the
//! service's (early.rs). A named lock says so. Whoever holds it has the port, and Windows gives it back by itself when the
//! program that holds it ends, however it ends.
//!
//! The lock's name and what holding it means are a promise for every 1.x version, as the names at /now are: the service's
//! copy of the program does not update itself, so an older service and newer meters have to understand each other.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::READ_CONTROL;
use windows::Win32::System::Threading::{
    CreateMutexExW, OpenMutexW, ReleaseMutex, WaitForSingleObject, MUTEX_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE,
    SYNCHRONIZATION_ACCESS_RIGHTS,
};

/// Do not change this name before 2.0.
pub const NAME: &str = "Global\\TaskbarSystemHudShares";
/// The account that makes the lock, LOCAL SERVICE. Nobody else can make one that is owned by it.
pub const MAKER: &str = "S-1-5-19";
/// To wait for it, to give it back and to see who made it: all that anybody needs, and all that the person is given.
const USE: SYNCHRONIZATION_ACCESS_RIGHTS = SYNCHRONIZATION_ACCESS_RIGHTS(SYNCHRONIZATION_SYNCHRONIZE.0 | MUTEX_MODIFY_STATE.0 | READ_CONTROL.0);
/// The service holds the lock only for the moment of looking whether it can, so the meters wait no longer than this.
const MOMENT: u32 = 500;

struct Lock(HANDLE);

// Used by one thread at a time. That it is the same one from taking it to giving it back is `serve::keep`'s doing.
unsafe impl Send for Lock {}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Lock {
    /// Whether this account made it. A lock of this name that somebody else made first says nothing about the port.
    fn is_of(&self, maker: &str) -> bool {
        let mut owner = PSID::default();
        let mut all = PSECURITY_DESCRIPTOR::default();
        unsafe {
            if GetSecurityInfo(self.0, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, Some(&mut all)).is_err() {
                return false;
            }
            let same = crate::own::written(owner).is_some_and(|owner| owner == maker);
            let _ = LocalFree(Some(HLOCAL(all.0)));
            same
        }
    }

    /// Takes it, also from a program that ended without giving it back.
    fn take(&self, wait: u32) -> WAIT_EVENT {
        match unsafe { WaitForSingleObject(self.0, wait) } {
            WAIT_ABANDONED => WAIT_OBJECT_0,
            other => other,
        }
    }

    fn give_back(&self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
        }
    }
}

/// Who may use the lock, in Windows' own notation: the account that makes it, Windows, its administrators, and the person
/// who added the service, who may only use it. `person` is an account number that early.rs has checked.
fn permissions(maker: &str, person: &str) -> String {
    format!("O:{maker}D:P(A;;GA;;;{maker})(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x{:x};;;{person})", USE.0)
}

fn make(name: &HSTRING, maker: &str, person: &str) -> Option<Lock> {
    let mut all = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(permissions(maker, person)), SDDL_REVISION_1, &mut all, None).ok()?;
        let who = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: all.0, bInheritHandle: false.into() };
        // One that is there already is opened by this too.
        let made = CreateMutexExW(Some(&who), PCWSTR(name.as_ptr()), 0, USE.0).ok().map(Lock);
        let _ = LocalFree(Some(HLOCAL(all.0)));
        made
    }
}

/// The service's side.
pub struct Port {
    name: HSTRING,
    maker: String,
    person: String,
    lock: Option<Lock>,
}

impl Port {
    pub fn new(name: &str, maker: &str, person: &str) -> Port {
        Port { name: name.into(), maker: maker.into(), person: person.into(), lock: None }
    }

    /// Whether the port is the service's now, since no meters hold the lock. The lock may be older than this service, where
    /// the meters kept it while the service was started again. One that another account made is never given way to, and is
    /// looked for again each time, so that it is replaced once it is gone.
    pub fn is_free(&mut self) -> bool {
        if self.lock.is_none() {
            self.lock = make(&self.name, &self.maker, &self.person).filter(|l| l.is_of(&self.maker));
        }
        let Some(lock) = self.lock.as_ref() else { return true };
        match lock.take(0) {
            WAIT_OBJECT_0 => {
                lock.give_back();
                true
            }
            WAIT_TIMEOUT => false,
            _ => {
                self.lock = None;
                true
            }
        }
    }
}

/// The meters' side.
pub struct Turn {
    name: HSTRING,
    maker: String,
    held: Option<Lock>,
}

impl Turn {
    pub fn new(name: &str, maker: &str) -> Turn {
        Turn { name: name.into(), maker: maker.into(), held: None }
    }

    /// Takes the port over from the service if `wanted`, which is asked only where there is one, and gives it back if not.
    /// Without a service, or with one that somebody else added, there is nothing to take and the meters share as ever.
    pub fn follow(&mut self, wanted: impl FnOnce() -> bool) {
        if let Some(lock) = self.held.as_ref() {
            if !wanted() {
                lock.give_back();
                self.held = None;
            }
            return;
        }
        let Some(lock) = (unsafe { OpenMutexW(USE, false, &self.name) }).ok().map(Lock) else { return };
        if lock.is_of(&self.maker) && wanted() && lock.take(MOMENT) == WAIT_OBJECT_0 {
            self.held = Some(lock);
        }
    }

    #[cfg(test)]
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(lock) = self.held.as_ref() {
            lock.give_back();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::PWSTR;
    use windows::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;
    use windows::Win32::Security::DACL_SECURITY_INFORMATION;

    const SOMEBODY: &str = "S-1-5-21-1111111111-2222222222-3333333333-1001";

    fn name(of: &str) -> String {
        format!("Local\\hud-turn-{of}-{}", std::process::id())
    }

    fn me() -> String {
        crate::own::me().unwrap()
    }

    /// In a thread of its own, as another program would.
    fn elsewhere<T: Send>(does: impl FnOnce() -> T + Send) -> T {
        std::thread::scope(|s| s.spawn(does).join().unwrap())
    }

    #[test]
    fn the_port_goes_to_the_meters_and_comes_back() {
        let (name, me) = (name("back"), me());
        let mut port = Port::new(&name, &me, SOMEBODY);
        let mut meters = Turn::new(&name, &me);
        // No service yet, so there is nothing to take.
        meters.follow(|| panic!("asked without a service"));
        assert!(port.is_free() && port.is_free());
        meters.follow(|| false);
        assert!(!meters.is_held());
        meters.follow(|| true);
        assert!(meters.is_held());
        assert!(!elsewhere(|| port.is_free()));
        meters.follow(|| false);
        assert!(!meters.is_held() && elsewhere(|| port.is_free()));
        // A program that ends without giving it back.
        elsewhere(|| {
            let mut meters = Turn::new(&name, &me);
            meters.follow(|| true);
            assert!(meters.is_held());
            std::mem::forget(meters);
        });
        assert!(port.is_free());
    }

    /// The meters keep the lock while the service is started again. The new one finds it and still gives way.
    #[test]
    fn a_service_that_was_started_again_knows_its_lock() {
        let (name, me) = (name("again"), me());
        let mut port = Port::new(&name, &me, &me);
        assert!(port.is_free());
        let mut meters = Turn::new(&name, &me);
        meters.follow(|| true);
        drop(port);
        assert!(!elsewhere(|| Port::new(&name, &me, &me).is_free()));
    }

    /// Whoever makes a lock of that name first cannot keep the service off the port, nor the meters from trying it.
    #[test]
    fn a_lock_that_somebody_else_made_is_not_given_way_to() {
        let (name, me) = (name("foreign"), me());
        let foreign = make(&HSTRING::from(&name), &me, &me).unwrap();
        assert_eq!(foreign.take(0), WAIT_OBJECT_0);
        // Not even one made by the person whose meters may take the port.
        let mut port = Port::new(&name, MAKER, &me);
        assert!(elsewhere(|| port.is_free() && port.is_free()));
        let mut meters = Turn::new(&name, MAKER);
        meters.follow(|| panic!("asked of a foreign lock"));
        assert!(!meters.is_held());
    }

    /// The permissions as Windows keeps them: the maker, Windows and the administrators, and the one person, who may use the
    /// lock and not change it. Nobody else is in the list.
    #[test]
    fn only_the_person_who_added_it_may_take_the_lock() {
        let lock = make(&HSTRING::from(name("who")), &me(), SOMEBODY).unwrap();
        assert!(lock.is_of(&me()) && !lock.is_of(MAKER));
        let list = unsafe {
            let mut all = PSECURITY_DESCRIPTOR::default();
            GetSecurityInfo(lock.0, SE_KERNEL_OBJECT, DACL_SECURITY_INFORMATION, None, None, None, None, Some(&mut all)).ok().unwrap();
            let mut text = PWSTR::null();
            ConvertSecurityDescriptorToStringSecurityDescriptorW(all, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut text, None).unwrap();
            text.to_string().unwrap()
        };
        assert!(list.starts_with("D:P("), "{list}");
        let all: Vec<&str> = list["D:P(".len()..].trim_end_matches(')').split(")(").collect();
        assert_eq!(all.len(), 4, "{list}");
        assert_eq!(all.iter().filter(|a| a.ends_with(&format!(";0x120001;;;{SOMEBODY}"))).count(), 1, "{list}");
        assert!([";;;SY", ";;;BA"].iter().all(|who| all.iter().any(|a| a.ends_with(who))), "{list}");
    }
}
