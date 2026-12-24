use super::{acquire_launch_lock, request, sanitize_launch_cwd, surface_ref, workflow_title};
use serde_json::json;

const INTERNAL_BOOTSTRAP: &str = "--internal-claude-slot-bootstrap";
const RELEASE_ENV: &str = "CYS_CLAUDE_SLOT_RELEASE";

fn directive_ack_matches(
    expected_session: &str,
    expected_digest: &str,
    session: &str,
    prompt: &str,
) -> bool {
    use sha2::{Digest, Sha256};

    !expected_session.is_empty()
        && session == expected_session
        && format!("{:x}", Sha256::digest(prompt.as_bytes())) == expected_digest
}

pub(super) fn directive_ack_allowed(session: &str, prompt: &str) -> bool {
    let expected_session = std::env::var_os("CYS_CLAUDE_SLOT_SESSION");
    let expected_digest = std::env::var_os("CYS_CLAUDE_SLOT_DIRECTIVE_SHA256");
    match (expected_session.as_deref(), expected_digest.as_deref()) {
        (None, None) => true,
        (Some(expected_session), Some(expected_digest)) => expected_session
            .to_str()
            .zip(expected_digest.to_str())
            .is_some_and(|(expected_session, expected_digest)| {
                directive_ack_matches(expected_session, expected_digest, session, prompt)
            }),
        _ => false,
    }
}

#[cfg(test)]
#[test]
fn a4094_directive_ack_requires_exact_prompt_and_same_vendor_session() {
    use sha2::{Digest, Sha256};

    let prompt = "Assigned fixture directive\n\nBoot receipt: fixture-nonce";
    let digest = format!("{:x}", Sha256::digest(prompt.as_bytes()));
    assert!(directive_ack_matches(
        "fixture-session",
        &digest,
        "fixture-session",
        prompt
    ));
    assert!(!directive_ack_matches(
        "fixture-session",
        &digest,
        "older-session",
        prompt
    ));
    assert!(!directive_ack_matches(
        "fixture-session",
        &digest,
        "",
        prompt
    ));
    assert!(!directive_ack_matches(
        "fixture-session",
        &digest,
        "fixture-session",
        "fixture-nonce"
    ));
    assert!(!directive_ack_matches(
        "fixture-session",
        &digest,
        "fixture-session",
        &format!("copied {prompt}")
    ));
}

fn read_launch_release(input: &mut impl std::io::Read, expected: &[u8; 64]) -> bool {
    let mut frame = [0; 65];
    input.read_exact(&mut frame).is_ok()
        && &frame[..64] == expected
        && matches!(frame[64], b'\r' | b'\n')
}

/// Private PTY child entry. The daemon supplies the executable and its plan,
/// then releases the exact child after the controlling CLI acknowledges create.
pub(super) fn run_child_entry() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(INTERNAL_BOOTSTRAP)) {
        return None;
    }
    Some(match run_released_child(args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("Claude slot bootstrap: {message}");
            1
        }
    })
}

fn run_released_child(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<i32, &'static str> {
    use std::sync::mpsc;
    use std::time::Duration;

    let program = args.next().ok_or("no approved agent executable")?;
    let path = std::path::Path::new(&program);
    if !path.is_absolute() || !path.is_file() {
        return Err("the approved agent executable could not be opened");
    }
    let profile = std::env::var_os("CLAUDE_CONFIG_DIR").ok_or("no approved slot directory")?;
    if !std::path::Path::new(&profile).is_absolute()
        || std::env::var_os("CYS_ACCOUNT_DIR").as_deref() != Some(profile.as_os_str())
    {
        return Err("the governed profile does not match the approved account directory");
    }
    let token = std::env::var(RELEASE_ENV).map_err(|_| "no daemon release token")?;
    let expected: [u8; 64] = token
        .as_bytes()
        .try_into()
        .map_err(|_| "invalid daemon release token")?;
    if !expected.iter().all(u8::is_ascii_hexdigit) {
        return Err("invalid daemon release token");
    }
    std::env::remove_var(RELEASE_ENV);
    let mut mode = HiddenReleaseMode::begin().map_err(|_| "cannot hide the private PTY release")?;
    println!("CYS_GOVERNED_CLAUDE_RELEASE_READY");
    let (sent, received) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("claude-slot-release".into())
        .spawn(move || {
            let matched = read_launch_release(&mut std::io::stdin().lock(), &expected);
            let _ = sent.send(matched);
        })
        .map_err(|_| "could not start the private release reader")?;
    if received.recv_timeout(Duration::from_secs(120)) != Ok(true) {
        return Err("the daemon did not release this child");
    }
    mode.restore()
        .map_err(|_| "cannot restore the terminal before launching Claude")?;

    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _error = command.exec();
        Err("could not start the approved agent")
    }
    #[cfg(windows)]
    {
        command
            .status()
            .map(|status| status.code().unwrap_or(1))
            .map_err(|_| "could not start the approved agent")
    }
}

#[cfg(unix)]
struct HiddenReleaseMode(Option<libc::termios>);

#[cfg(unix)]
impl HiddenReleaseMode {
    fn begin() -> std::io::Result<Self> {
        let mut old = std::mem::MaybeUninit::uninit();
        // The private entry reads only the existing PTY's stdin.
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, old.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let old = unsafe { old.assume_init() };
        let mut hidden = old;
        hidden.c_lflag &= !(libc::ECHO | libc::ECHONL);
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &hidden) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(Some(old)))
    }

    fn restore(&mut self) -> std::io::Result<()> {
        let Some(old) = self.0.as_ref() else {
            return Ok(());
        };
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, old) } == 0 {
            self.0 = None;
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
}

#[cfg(windows)]
struct HiddenReleaseMode(windows_sys::Win32::Foundation::HANDLE, Option<u32>);

#[cfg(windows)]
impl HiddenReleaseMode {
    fn begin() -> std::io::Result<Self> {
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_ECHO_INPUT, STD_INPUT_HANDLE,
        };
        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        let mut old = 0;
        if unsafe { GetConsoleMode(handle, &mut old) } == 0
            || unsafe { SetConsoleMode(handle, old & !ENABLE_ECHO_INPUT) } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(handle, Some(old)))
    }

    fn restore(&mut self) -> std::io::Result<()> {
        use windows_sys::Win32::System::Console::SetConsoleMode;
        let Some(old) = self.1 else {
            return Ok(());
        };
        if unsafe { SetConsoleMode(self.0, old) } != 0 {
            self.1 = None;
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
}

impl Drop for HiddenReleaseMode {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

fn launch_pending(role: &str, cwd: String, slot: &str) -> Result<(u64, bool), String> {
    let prepared = request(
        "claude_slot.prepare",
        json!({"slot_id": slot, "role": role, "cwd": cwd, "adapter": "claude"}),
    )?;
    let reservation = prepared["reservation"]
        .as_str()
        .filter(|value| !value.is_empty());
    let generation = prepared["lease_generation"]
        .as_u64()
        .filter(|value| *value > 0);
    let (Some(reservation), Some(generation)) = (reservation, generation) else {
        return Err("Claude slot prepare returned an invalid reservation".into());
    };
    if prepared["slot_id"] != slot || prepared["role"] != role || prepared["adapter"] != "claude" {
        return Err("Claude slot prepare returned a different launch plan".into());
    }
    if let Some(notice) = prepared["profile_notice"].as_str() {
        if notice.chars().any(char::is_control) {
            return Err("Claude slot prepare returned an invalid profile notice".into());
        }
        eprintln!("{notice}");
    }

    let cwd = Some(
        prepared["cwd"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Claude slot prepare returned no approved cwd")?
            .to_string(),
    );
    let created = request(
        "surface.create",
        json!({
            "cwd": cwd, "title": workflow_title(role, "claude", &cwd), "role": role,
            "rows": 40, "cols": 140, "env": {},
            "claude_slot_id": slot, "expected_lease_generation": generation,
            "claude_slot_reservation": reservation,
        }),
    )?;

    let sid = created["surface_id"]
        .as_u64()
        .filter(|value| *value > 0)
        .ok_or("Claude slot create returned an invalid surface")?;
    let boot_generation = created["boot_generation"]
        .as_u64()
        .filter(|value| *value > 0)
        .ok_or("Claude slot create returned an invalid boot generation")?;
    let nonce = created["boot_nonce"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or("Claude slot create returned no boot nonce")?;
    let reused = created["idempotent_reuse"].as_bool() == Some(true);
    let ready = created["state"] == "ready";
    if created["plan"] != prepared || !(created["state"] == "pending" || (reused && ready)) {
        return Err("Claude slot create returned a different launch plan or state".into());
    }
    if !reused {
        request(
            "claude_slot.bootstrap",
            json!({
                "surface_id": sid, "reservation": reservation,
                "boot_generation": boot_generation, "boot_nonce": nonce,
            }),
        )?;
    }
    Ok((sid, ready))
}

pub(super) fn launch(role: &str, agent: &str, cwd: Option<String>, slot: &str) -> i32 {
    if agent != "claude" {
        eprintln!("error: --claude-slot requires the built-in Claude adapter");
        return 1;
    }
    let _lock = acquire_launch_lock();
    let cwd = cwd.filter(|value| !value.is_empty()).or_else(|| {
        std::env::current_dir()
            .ok()?
            .into_os_string()
            .into_string()
            .ok()
    });
    let Some(cwd) = cwd else {
        eprintln!("error: the Claude slot launch needs a UTF-8 working directory");
        return 1;
    };
    match launch_pending(role, sanitize_launch_cwd(cwd), slot) {
        Ok((sid, true)) => {
            println!("{}", surface_ref(sid));
            0
        }
        Ok((sid, false)) => {
            eprintln!("Claude slot is pending verification; work delivery is held");
            println!("{}", surface_ref(sid));
            cys::EXIT_GATE_PENDING
        }
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}

#[cfg(test)]
mod child_handoff_tests {
    use super::read_launch_release;
    use std::io::Cursor;

    #[test]
    fn a4094_child_handoff_accepts_only_its_exact_bounded_release_frame() {
        let expected = [b'a'; 64];
        let mut matching = [b'a'; 65];
        matching[64] = b'\n';
        assert!(read_launch_release(&mut Cursor::new(matching), &expected));
        matching[64] = b'\r';
        assert!(read_launch_release(&mut Cursor::new(matching), &expected));

        let mut wrong = matching;
        wrong[13] = b'b';
        assert!(!read_launch_release(&mut Cursor::new(wrong), &expected));
        assert!(!read_launch_release(
            &mut Cursor::new(&matching[..64]),
            &expected
        ));
        matching[64] = b'a';
        assert!(!read_launch_release(&mut Cursor::new(matching), &expected));
    }
}
