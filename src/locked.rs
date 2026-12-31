//! Locks a short text to the person's Windows account before it goes into the registry (DPAPI): another account, and
//! another computer that the profile was moved to, cannot open it. A program that runs under the same account still can.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

/// What a locked text begins with in the registry. No access token has a colon (phone.rs, token).
const LOCKED: &str = "locked:";

/// What stands in the registry in the place of a text.
#[derive(Debug, PartialEq)]
pub enum Kept {
    Nothing,
    /// As a trial copy of 1.2.0 wrote it.
    Plain(String),
    Opened(String),
    /// Locked, and not by this account on this computer.
    Shut,
}

/// Hands what Windows gave to `take`, wipes it and gives the memory back.
unsafe fn taken<T>(given: CRYPT_INTEGER_BLOB, take: impl FnOnce(&[u8]) -> T) -> Option<T> {
    if given.pbData.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts_mut(given.pbData, given.cbData as usize);
    let got = take(bytes);
    bytes.iter_mut().for_each(|b| std::ptr::write_volatile(b, 0));
    let _ = LocalFree(Some(HLOCAL(given.pbData as *mut _)));
    Some(got)
}

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut _ }
}

/// The text as it is written to the registry, or none if Windows does not lock it.
pub fn lock(text: &str) -> Option<String> {
    let mut given = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&blob(text.as_bytes()), PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut given).ok()?;
        taken(given, |b| LOCKED.to_string() + &b.iter().map(|b| format!("{b:02x}")).collect::<String>())
    }
}

/// What the registry holds, opened if it is locked and can be.
pub fn open(kept: &str) -> Kept {
    let kept = kept.trim();
    let Some(figures) = kept.strip_prefix(LOCKED) else {
        return if kept.is_empty() { Kept::Nothing } else { Kept::Plain(kept.into()) };
    };
    let byte = |two: &[u8]| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok();
    let Some(bytes) = figures.as_bytes().chunks(2).map(byte).collect::<Option<Vec<u8>>>() else { return Kept::Shut };
    let mut given = CRYPT_INTEGER_BLOB::default();
    let opened = unsafe {
        CryptUnprotectData(&blob(&bytes), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut given).ok().and_then(|_| taken(given, |b| String::from_utf8(b.to_vec()).ok()))
    };
    opened.flatten().map_or(Kept::Shut, Kept::Opened)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_locked_opens_again_and_nothing_else_does() {
        let kept = lock("tk_abc.1").unwrap();
        assert!(kept.starts_with(LOCKED) && !kept.contains("tk_abc.1"), "{kept}");
        assert_eq!(open(&kept), Kept::Opened("tk_abc.1".into()));
        assert_ne!(lock("tk_abc.1").unwrap(), kept, "each time another");
        // As on another computer: the bytes are whole and Windows has no key for them.
        let mut other = kept.clone().into_bytes();
        let at = other.len() - 9;
        other[at] = if other[at] == b'0' { b'1' } else { b'0' };
        assert_eq!(open(std::str::from_utf8(&other).unwrap()), Kept::Shut);
        assert_eq!([open("locked:"), open("locked:zz"), open(&kept[..kept.len() - 40])], [Kept::Shut, Kept::Shut, Kept::Shut]);
        assert_eq!([open(""), open(" tk_1 ")], [Kept::Nothing, Kept::Plain("tk_1".into())]);
    }
}
