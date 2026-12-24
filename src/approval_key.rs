//! CEO A5990 B: the key that signs approvals. Until 0.15.5 it stood in a file every program of the user can read; whoever read it could write himself a valid yes.
//!
//! - Mac, a daemon signed by a maker: the key is in the login keychain. The system gives it only to programs of the same maker; everybody else gets nothing, also when he
//!   puts a key of his own there (the daemon cannot read that one). The question window of the system is switched off in the daemon: a locked keychain is an answer, not a hang.
//! - Windows, Linux, a build without a maker, and the switch `approval-key-in-file` in `~/.cys`: the file as before, and an approval counts only when a daemon wrote down that
//!   it signed it (`approval.rs`). A program of the same user can write that record too: it raises the bar and is no wall.

use std::path::Path;

pub const SWITCH: &str = "approval-key-in-file";

/// `false`: the key stays in the file on a signed Mac too, as on Windows and Linux. The way out of 0.15.6 when the key proof on its signed files is red (cut row 98).
const IN_KEYCHAIN: bool = false;

/// Read once, when the daemon asks for the first time.
static IN_FILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub enum Key {
    Kept(Vec<u8>),
    InFile,
    /// The place is there and did not open; the number is the system's.
    Closed(i32),
}

/// The plain line for a key that cannot be read.
pub fn closed_line(code: i32, base: &Path) -> String {
    format!(
        "승인을 확인하지 못했습니다. 맥의 키체인에 있는 승인 열쇠를 읽을 수 없습니다(번호 {code}). 맥에 로그인해 키체인이 열려 있는지 보고 자비스를 다시 시작하세요. 그래도 안 되면 빈 파일 {} 을 만들고 자비스를 다시 시작하세요. 예전 방식(파일)으로 돌아가고, 승인은 다시 받아야 합니다(기록에 남습니다).",
        base.join(SWITCH).display()
    )
}

pub fn key(base: &Path) -> Key {
    #[cfg(target_os = "macos")]
    if IN_KEYCHAIN && !*IN_FILE.get_or_init(|| base.join(SWITCH).exists()) && crate::app_only::mac::own_team().is_some() {
        return mac::kept();
    }
    let _ = base;
    Key::InFile
}

/// Were the approvals of the old file taken over already? Only then is that file without meaning for good.
pub fn taken_over() -> bool {
    #[cfg(target_os = "macos")]
    return matches!(mac::read(c"taken over"), Ok(Some(_)));
    #[cfg(not(target_os = "macos"))]
    false
}

pub fn set_taken_over() -> Result<(), i32> {
    #[cfg(target_os = "macos")]
    return mac::add(c"taken over", b"1");
    #[cfg(not(target_os = "macos"))]
    Ok(())
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Key;
    use crate::app_only::mac::{symbol, Held};
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::Mutex;
    type Ref = *const c_void;
    const SERVICE: &CStr = c"com.cysjavis.approval-key";
    const NOT_THERE: i32 = -25300;
    const THERE_ALREADY: i32 = -25299;
    /// This Mac has no such call: no number of the system.
    const NO_CALL: i32 = -1;

    /// The key, made at the first call on this Mac. A key that was read once stays with this daemon.
    pub fn kept() -> Key {
        static KEY: Mutex<Option<Vec<u8>>> = Mutex::new(None);
        let mut key = KEY.lock().unwrap_or_else(|e| e.into_inner());
        if key.is_none() {
            match read(c"key").and_then(|k| match k {
                Some(k) => Ok(k),
                None => {
                    add(c"key", &fresh().ok_or(NO_CALL)?)?;
                    read(c"key")?.ok_or(NOT_THERE) // what stands there counts: another department's daemon may have been first
                }
            }) {
                Ok(k) if k.len() == 32 => *key = Some(k),
                Ok(_) => return Key::Closed(NOT_THERE),
                Err(code) => return Key::Closed(code),
            }
        }
        key.clone().map_or(Key::Closed(NOT_THERE), Key::Kept)
    }

    fn fresh() -> Option<[u8; 32]> {
        let mut k = [0u8; 32];
        std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom").ok()?, &mut k).ok()?;
        Some(k)
    }

    pub fn read(account: &CStr) -> Result<Option<Vec<u8>>, i32> {
        let mut out: Ref = std::ptr::null();
        // SAFETY: the types are the ones of Apple's headers; the answer is held and released once, its bytes are copied before that.
        unsafe {
            let query = item(account, Some(constant(c"kCFBooleanTrue")?), None)?;
            let r = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref, *mut Ref) -> i32>(call(c"SecItemCopyMatching")?)(query.0, &mut out);
            match r {
                0 => {}
                NOT_THERE => return Ok(None),
                code => return Err(code),
            }
            let out = held(out)?;
            let len = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref) -> isize>(call(c"CFDataGetLength")?)(out.0);
            let at = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref) -> *const u8>(call(c"CFDataGetBytePtr")?)(out.0);
            Ok(Some(if len > 0 && !at.is_null() { std::slice::from_raw_parts(at, len as usize).to_vec() } else { Vec::new() }))
        }
    }

    /// Adds, and leaves what stands there already.
    pub fn add(account: &CStr, value: &[u8]) -> Result<(), i32> {
        // SAFETY: as in `read`.
        unsafe {
            let data = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref, *const u8, isize) -> Ref>(call(c"CFDataCreate")?);
            let data = held(data(std::ptr::null(), value.as_ptr(), value.len() as isize))?;
            let item = item(account, None, Some(data.0))?;
            match std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref, *mut Ref) -> i32>(call(c"SecItemAdd")?)(item.0, std::ptr::null_mut()) {
                0 | THERE_ALREADY => Ok(()),
                code => Err(code),
            }
        }
    }

    fn call(name: &CStr) -> Result<*mut c_void, i32> {
        symbol(name).map_err(|_| NO_CALL)
    }

    unsafe fn constant(name: &CStr) -> Result<Ref, i32> {
        Ok(unsafe { *(call(name)? as *const Ref) })
    }

    unsafe fn held(r: Ref) -> Result<Held, i32> {
        Ok(Held(r, unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref)>(call(c"CFRelease")?) }))
    }

    /// The description of one entry: to read its bytes, or with the bytes to add. No window ever asks the user.
    unsafe fn item(account: &CStr, give: Option<Ref>, data: Option<Ref>) -> Result<Held, i32> {
        type Text = unsafe extern "C" fn(Ref, *const c_char, u32) -> Ref;
        type Dict = unsafe extern "C" fn(Ref, *const Ref, *const Ref, isize, Ref, Ref) -> Ref;
        unsafe {
            std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u8) -> i32>(call(c"SecKeychainSetUserInteractionAllowed")?)(0);
            let text = std::mem::transmute::<*mut c_void, Text>(call(c"CFStringCreateWithCString")?);
            let text = |s: &CStr| held(text(std::ptr::null(), s.as_ptr(), 0x0800_0100));
            let (service, account, label) = (text(SERVICE)?, text(account)?, text(c"CYSJavis approval key")?);
            let mut keys = vec![constant(c"kSecClass")?, constant(c"kSecAttrService")?, constant(c"kSecAttrAccount")?];
            let mut values = vec![constant(c"kSecClassGenericPassword")?, service.0, account.0];
            if let Some(yes) = give {
                keys.push(constant(c"kSecReturnData")?);
                values.push(yes);
            }
            if let Some(data) = data {
                keys.extend([constant(c"kSecValueData")?, constant(c"kSecAttrLabel")?]);
                values.extend([data, label.0]);
            }
            let (k, v) = (call(c"kCFTypeDictionaryKeyCallBacks")?, call(c"kCFTypeDictionaryValueCallBacks")?);
            held(std::mem::transmute::<*mut c_void, Dict>(call(c"CFDictionaryCreate")?)(std::ptr::null(), keys.as_ptr(), values.as_ptr(), keys.len() as isize, k, v))
        }
    }

    /// Only in a scratch HOME with a scratch keychain (`A5990/kept-key-rig-717.sh`): never against the keychain of a user.
    #[cfg(test)]
    #[test]
    #[ignore = "needs the scratch keychain of its rig"]
    fn the_key_is_made_once_and_stays() {
        assert!(std::env::var("HOME").is_ok_and(|h| h.starts_with("/private/tmp/")), "not a scratch HOME");
        let want = std::env::var("KEPT_KEY").unwrap_or_default();
        match (want.as_str(), kept()) {
            ("mine", Key::Kept(a)) => {
                assert!(!super::taken_over() || std::env::var("AGAIN").is_ok());
                super::set_taken_over().unwrap();
                assert!(super::taken_over());
                assert_eq!(read(c"key").unwrap().unwrap(), a);
                println!("key {}", &crate::pack::sha256_hex(&a)[..12]); // the rig's own scratch key: is it the same in the next process?
            }
            ("closed", Key::Closed(code)) => assert_ne!(code, NOT_THERE),
            (w, Key::Kept(_)) => panic!("wanted {w}, the key was given"),
            (w, Key::Closed(c)) => panic!("wanted {w}, closed {c}"),
            (w, Key::InFile) => panic!("wanted {w}, in the file"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_without_a_maker_keeps_the_file() {
        assert!(matches!(key(Path::new("/nowhere")), Key::InFile));
    }

    #[test]
    fn the_line_names_both_ways_on() {
        let t = closed_line(-25293, Path::new("/x/.cys"));
        assert!(t.contains("-25293") && t.contains("로그인") && t.contains("/x/.cys/approval-key-in-file") && !t.contains("token") && !t.contains("secret"), "{t}");
    }
}
