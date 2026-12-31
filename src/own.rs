use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::CommandLineToArgvW;

const LONGEST_PATH: usize = 32_768;
/// ProcessImageFileMapping: Windows answers whether an open file is the one that a process runs from.
const IS_IMAGE_OF: PROCESSINFOCLASS = PROCESSINFOCLASS(44);
/// ProcessCommandLineInformation: the words that a process was started with.
const WORDS_OF: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
const ANYTHING: u32 = GENERIC_ALL.0 | GENERIC_WRITE.0;
const TAKE_OVER: u32 = DELETE.0 | WRITE_DAC.0 | WRITE_OWNER.0 | ANYTHING;
const CHANGE_FILE: u32 = TAKE_OVER | FILE_WRITE_DATA.0 | FILE_APPEND_DATA.0;
const CHANGE_FOLDER: u32 = TAKE_OVER | FILE_DELETE_CHILD.0 | FILE_ADD_FILE.0;
const CHANGE_ABOVE: u32 = TAKE_OVER | FILE_DELETE_CHILD.0;
const ADMINISTRATORS: &str = "S-1-5-32-544";
const SYSTEM: &str = "S-1-5-18";
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

/// Packaged apps and their capabilities. Windows lets one in only where the person running it is let in too,
/// so these entries never admit anybody else.
const PACKAGED_APPS: [&str; 2] = ["S-1-15-2-", "S-1-15-3-"];

/// The file of the running program, held open so that nobody can change, move or replace it.
pub struct Image(File);

impl Image {
    /// Opens the file at the program's path and has Windows confirm that it is the one this process runs from.
    /// Names are not compared, because a name can be given to another file, or be out of date.
    /// Any answer but a plain yes gives nothing.
    pub fn hold() -> Option<Image> {
        let file = std::fs::OpenOptions::new()
            .access_mode(FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0)
            .share_mode(FILE_SHARE_READ.0)
            .open(std::env::current_exe().ok()?)
            .ok()?;
        let mut handle = HANDLE(file.as_raw_handle());
        let answer = unsafe {
            let asked = &mut handle as *mut HANDLE as *mut _;
            NtQueryInformationProcess(GetCurrentProcess(), IS_IMAGE_OF, asked, size_of::<HANDLE>() as u32, std::ptr::null_mut())
        };
        (answer == STATUS_SUCCESS).then_some(Image(file))
    }

    /// Where the held file really is, with every link on the way resolved. It cannot change while the file is held.
    pub fn path(&self) -> Option<PathBuf> {
        let mut name = vec![0u16; LONGEST_PATH];
        let handle = HANDLE(self.0.as_raw_handle());
        let length = unsafe { GetFinalPathNameByHandleW(handle, &mut name, VOLUME_NAME_DOS) } as usize;
        (length > 0 && length < name.len()).then(|| plain(&String::from_utf16_lossy(&name[..length])))
    }

    pub fn bytes(&mut self) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        self.0.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// True when only this person, Windows and its administrators can change the program or its folder.
    pub fn is_private(&self) -> bool {
        let Some(path) = self.path() else { return false };
        let Some(me) = me() else { return false };
        let changeable = |at: &Path, rights| others_can(at, rights, &me).unwrap_or(true);
        let mut above = path.ancestors().skip(1);
        !changeable(&path, CHANGE_FILE)
            && above.next().is_some_and(|folder| !changeable(folder, CHANGE_FOLDER))
            && above.all(|folder| !changeable(folder, rights_above(folder)))
    }
}

/// The top of a drive often lets everybody delete it, which means nothing: it cannot be deleted or renamed.
fn rights_above(folder: &Path) -> u32 {
    if folder.parent().is_none() {
        CHANGE_ABOVE & !DELETE.0
    } else {
        CHANGE_ABOVE
    }
}

pub fn plain(path: &str) -> PathBuf {
    match (path.strip_prefix("\\\\?\\UNC\\"), path.strip_prefix("\\\\?\\")) {
        (Some(share), _) => format!("\\\\{share}").into(),
        (None, rest) => rest.unwrap_or(path).into(),
    }
}

/// The words that a program was started with, its own name first. None if this program may not know them, or if it is gone.
pub fn words_of(id: u32) -> Option<Vec<String>> {
    // Windows writes where the text is and how long, and then the text. The longest command line has 32,767 characters.
    let mut answer = vec![0u64; 8200];
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let size = size_of_val(&answer[..]) as u32;
        let status = NtQueryInformationProcess(process, WORDS_OF, answer.as_mut_ptr() as *mut _, size, std::ptr::null_mut());
        let _ = CloseHandle(process);
        let line = &*(answer.as_ptr() as *const UNICODE_STRING);
        if status != STATUS_SUCCESS || line.Length == 0 || line.Buffer.is_null() {
            return None;
        }
        let line = HSTRING::from_wide(std::slice::from_raw_parts(line.Buffer.0, line.Length as usize / 2));
        let mut count = 0;
        let words = CommandLineToArgvW(PCWSTR(line.as_ptr()), &mut count);
        if words.is_null() {
            return None;
        }
        let found = std::slice::from_raw_parts(words, count as usize).iter().map(|w| String::from_utf16_lossy(w.as_wide())).collect();
        let _ = LocalFree(Some(HLOCAL(words as *mut _)));
        Some(found)
    }
}

pub unsafe fn written(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    ConvertSidToStringSidW(sid, &mut text).ok()?;
    let copy = text.to_string().ok();
    let _ = LocalFree(Some(HLOCAL(text.0 as *mut _)));
    copy
}

/// The account number of the person who runs this program.
pub fn me() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut user = [0u64; 32];
        let mut size = 0;
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(user.as_mut_ptr() as *mut _),
            size_of_val(&user) as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        read.ok()?;
        written((*(user.as_ptr() as *const TOKEN_USER)).User.Sid)
    }
}

unsafe fn trusted(sid: PSID, me: &str) -> Option<bool> {
    let sid = written(sid)?;
    let known = sid == me || [ADMINISTRATORS, SYSTEM, TRUSTED_INSTALLER].contains(&&*sid);
    Some(known || PACKAGED_APPS.iter().any(|p| sid.starts_with(p)))
}

/// Reads a list of permissions. Entries that refuse are passed over, so the answer errs on the side of yes.
unsafe fn lets_others(list: *const ACL, rights: u32, me: &str) -> Option<bool> {
    // No list at all means that everyone may do everything.
    if list.is_null() {
        return Some(true);
    }
    for i in 0..(*list).AceCount as u32 {
        let mut entry = std::ptr::null_mut();
        GetAce(list, i, &mut entry).ok()?;
        let header = *(entry as *const ACE_HEADER);
        if header.AceFlags as u32 & INHERIT_ONLY_ACE.0 != 0 {
            continue;
        }
        match header.AceType {
            // The plain and the conditional "allow".
            0 | 9 => {
                let allow = entry as *const ACCESS_ALLOWED_ACE;
                let who = PSID(&raw const (*allow).SidStart as *mut _);
                if (*allow).Mask & rights != 0 && !trusted(who, me)? {
                    return Some(true);
                }
            }
            // The four kinds of "refuse".
            1 | 6 | 10 | 12 => {}
            // Nothing else belongs on a file, and Windows may still honour it.
            _ => return Some(true),
        }
    }
    Some(false)
}

/// Whether anyone but this person, Windows and its administrators holds one of these rights, or owns the file
/// and could give them to themselves.
fn others_can(path: &Path, rights: u32, me: &str) -> Option<bool> {
    unsafe {
        let mut list: *mut ACL = std::ptr::null_mut();
        let mut owner = PSID::default();
        let mut all = PSECURITY_DESCRIPTOR::default();
        GetNamedSecurityInfoW(
            &HSTRING::from(path.as_os_str()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut list),
            None,
            &mut all,
        )
        .ok()
        .ok()?;
        let answer = trusted(owner, me).and_then(|known| if known { lets_others(list, rights, me) } else { Some(true) });
        let _ = LocalFree(Some(HLOCAL(all.0)));
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::BOOL;
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hud-own-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn child(folder: &Path, test: &str) -> bool {
        let exe = folder.join("running.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        run(&exe, test)
    }

    fn run(exe: &Path, test: &str) -> bool {
        std::process::Command::new(exe).args(["--exact", test, "--ignored"]).status().unwrap().success()
    }

    fn run_in_copy(name: &str, test: &str) {
        let folder = scratch(name);
        std::fs::create_dir(folder.join("HUD")).unwrap();
        let passed = child(&folder.join("HUD"), test);
        let _ = std::fs::remove_dir_all(&folder);
        assert!(passed);
    }

    #[test]
    fn a_planted_file_is_never_taken_for_the_running_program() {
        run_in_copy("renamed", "own::tests::child_renamed");
        run_in_copy("lookalike", "own::tests::child_renamed_to_a_lookalike");
        run_in_copy("linked", "own::tests::child_linked");
        run_in_copy("folder", "own::tests::child_folder_renamed");
    }

    /// Even an exact copy is refused, so nothing but the running file itself can pass.
    fn plant_and_look(exe: &Path, from: &Path) {
        std::fs::write(exe, b"planted").unwrap();
        assert!(Image::hold().is_none());
        std::fs::remove_file(exe).unwrap();
        std::fs::copy(from, exe).unwrap();
        assert!(Image::hold().is_none());
    }

    fn own_copy() -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        assert!(exe.ends_with("running.exe"));
        exe
    }

    #[test]
    #[ignore = "run by a_planted_file_is_never_taken_for_the_running_program, in a copy"]
    fn child_renamed() {
        let exe = own_copy();
        std::fs::rename(&exe, exe.with_file_name("moved.exe")).unwrap();
        plant_and_look(&exe, &exe.with_file_name("moved.exe"));
    }

    #[test]
    #[ignore = "run by a_planted_file_is_never_taken_for_the_running_program, in a copy"]
    fn child_renamed_to_a_lookalike() {
        // Renamed under way to a name with a Kelvin sign, which turns into a plain k in lower case.
        let exe = own_copy();
        let like = exe.with_file_name("tas\u{212A}bar.exe");
        std::fs::rename(&exe, &like).unwrap();
        plant_and_look(&exe, &like);
    }

    #[test]
    #[ignore = "run by a_planted_file_is_never_taken_for_the_running_program, in a copy"]
    fn child_linked() {
        let exe = own_copy();
        let other = exe.with_file_name("other.exe");
        std::fs::hard_link(&exe, &other).unwrap();
        std::fs::remove_file(&exe).unwrap();
        plant_and_look(&exe, &other);
    }

    #[test]
    #[ignore = "run by a_planted_file_is_never_taken_for_the_running_program, in a copy"]
    fn child_folder_renamed() {
        let exe = own_copy();
        let folder = exe.parent().unwrap();
        let away = folder.with_file_name("HUD2");
        std::fs::rename(folder, &away).unwrap();
        std::fs::create_dir(folder).unwrap();
        plant_and_look(&exe, &away.join("running.exe"));
    }

    #[test]
    fn a_folder_moved_after_the_program_ran_is_still_accepted() {
        let folder = scratch("moved");
        let (before, after) = (folder.join("before"), folder.join("after"));
        std::fs::create_dir(&before).unwrap();
        assert!(child(&before, "own::tests::child_accepted"));
        std::fs::rename(&before, &after).unwrap();
        let again = run(&after.join("running.exe"), "own::tests::child_accepted");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(again);
    }

    #[test]
    #[ignore = "run by a_folder_moved_after_the_program_ran_is_still_accepted, in a copy"]
    fn child_accepted() {
        let exe = own_copy();
        let held = Image::hold().unwrap();
        assert_eq!(held.path().unwrap().file_name(), exe.file_name());
    }

    fn list(text: &str, rights: u32) -> Option<bool> {
        unsafe {
            let mut all = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(text), SDDL_REVISION_1, &mut all, None)
                .unwrap();
            let (mut here, mut list, mut unused) = (BOOL(0), std::ptr::null_mut(), BOOL(0));
            GetSecurityDescriptorDacl(all, &mut here, &mut list, &mut unused).unwrap();
            lets_others(list, rights, "S-1-5-21-1-2-3-1001")
        }
    }

    #[test]
    fn every_kind_of_entry_that_lets_others_in_is_noticed() {
        assert_eq!(list("D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;S-1-5-21-1-2-3-1001)(A;;FRFX;;;BU)", CHANGE_FOLDER), Some(false));
        assert_eq!(list("D:(A;;FA;;;S-1-5-21-1-2-3-1002)", CHANGE_FILE), Some(true));
        assert_eq!(list("D:(D;;FA;;;WD)", CHANGE_FILE), Some(false));
        assert_eq!(list("D:NO_ACCESS_CONTROL", CHANGE_FILE), Some(true));
        let kind = "bf967a86-0de6-11d0-a285-00aa003049e2";
        assert_eq!(list(&format!("D:(OA;;FA;{kind};;AU)"), CHANGE_FILE), Some(true));
        assert_eq!(list(&format!("D:(OD;;FA;{kind};;AU)"), CHANGE_FILE), Some(false));
    }

    #[test]
    fn the_usual_rights_at_the_top_of_a_second_drive_do_not_count_against_a_private_folder() {
        let usual = "D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1301bf;;;AU)(A;OICI;0x1200a9;;;BU)";
        assert_eq!(list(usual, rights_above(Path::new("D:\\"))), Some(false));
        assert_eq!(list(usual, rights_above(Path::new("D:\\Tools"))), Some(true));
        assert_eq!(list(usual, CHANGE_FOLDER), Some(true));
    }

    #[test]
    fn paths_are_written_the_way_windows_starts_them() {
        assert_eq!(plain("\\\\?\\C:\\a b\\c.exe"), Path::new("C:\\a b\\c.exe"));
        assert_eq!(plain("\\\\?\\UNC\\nas\\share\\c.exe"), Path::new("\\\\nas\\share\\c.exe"));
    }

    #[test]
    fn the_held_program_is_the_running_one_and_cannot_be_swapped() {
        let folder = scratch("held");
        let passed = child(&folder, "own::tests::child_held");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(passed);
    }

    #[test]
    #[ignore = "run by the_held_program_is_the_running_one_and_cannot_be_swapped, in a copy"]
    fn child_held() {
        let exe = std::env::current_exe().unwrap();
        assert!(exe.ends_with("running.exe"));
        let before = std::fs::read(&exe).unwrap();
        let mut held = Image::hold().unwrap();
        assert!(std::fs::rename(&exe, exe.with_file_name("moved.exe")).is_err());
        assert!(std::fs::rename(exe.parent().unwrap(), exe.parent().unwrap().with_extension("moved")).is_err());
        assert!(std::fs::write(&exe, b"planted").is_err());
        assert!(held.bytes() == Some(before));
    }

    fn allow(path: &Path, who: &str, rights: &str) {
        let grant = format!("*{who}:{rights}");
        let how = ["/inheritance:r", "/grant", &grant];
        let done = crate::trial::hidden("icacls").arg(path).args(how).output().unwrap();
        assert!(done.status.success());
    }

    #[test]
    fn a_folder_that_others_can_change_is_noticed() {
        const SIGNED_IN: &str = "S-1-5-11";
        let folder = scratch("rights");
        let file = folder.join("a.exe");
        let me = me().unwrap();
        allow(&folder, &me, "(OI)(CI)(F)");
        std::fs::write(&file, b"a").unwrap();
        assert_eq!(others_can(&file, CHANGE_FILE, &me), Some(false));
        assert_eq!(others_can(&folder, CHANGE_FOLDER, &me), Some(false));
        allow(&folder, "S-1-15-2-1", "(M)");
        assert_eq!(others_can(&folder, CHANGE_FOLDER, &me), Some(false));
        allow(&folder, SIGNED_IN, "(RX)");
        assert_eq!(others_can(&folder, CHANGE_FOLDER, &me), Some(false));
        allow(&folder, SIGNED_IN, "(OI)(CI)(IO)(M)");
        assert_eq!(others_can(&folder, CHANGE_FOLDER, &me), Some(false));
        allow(&folder, SIGNED_IN, "(M)");
        assert_eq!(others_can(&folder, CHANGE_FOLDER, &me), Some(true));
        assert_eq!(others_can(&folder, CHANGE_FOLDER, "S-1-5-21-1"), Some(true));
        assert_eq!(others_can(&folder.join("missing"), CHANGE_FILE, &me), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_private() {
        let me = me().unwrap();
        println!("this copy is private: {:?}", Image::hold().map(|i| i.is_private()));
        for at in ["C:\\", "C:\\Users", "C:\\Program Files", "C:\\Taskbar System HUD"] {
            println!("{at}: others can change it {:?}", others_can(Path::new(at), CHANGE_ABOVE, &me));
        }
    }
}
