// Deadline-bounded transport recorder for the Row 25 native test fixtures.

use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(super) struct Recording {
    pub connections: Vec<Vec<u8>>,
    pub peer_events: Vec<String>,
}

fn remaining(deadline: Instant, phase: &str) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| format!("fixture recorder reached its overall deadline while {phase}"))
}

fn wait_ready(deadline: Instant, phase: &str) -> Result<(), String> {
    std::thread::park_timeout(remaining(deadline, phase)?.min(Duration::from_millis(2)));
    Ok(())
}

fn reply(
    stream: &mut UnixStream,
    bytes: &[u8],
    deadline: Instant,
) -> Result<Option<String>, String> {
    let mut pending = bytes;
    while !pending.is_empty() {
        remaining(deadline, "writing a reply")?;
        match stream.write(pending) {
            Ok(0) => return Err("fixture recorder could not write its response".into()),
            Ok(n) => pending = &pending[n..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                wait_ready(deadline, "writing a reply")?;
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::NotConnected
                ) =>
            {
                return Ok(Some(error.to_string()));
            }
            Err(error) => return Err(format!("fixture recorder reply: {error}")),
        }
    }
    Ok(None)
}

pub(super) fn record(
    listener: UnixListener,
    deadline: Instant,
    done: &AtomicBool,
    mut respond: impl FnMut(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<Recording, String> {
    listener
        .set_nonblocking(true)
        .map_err(|error| format!("fixture recorder listener nonblocking setup: {error}"))?;
    let mut recording = Recording {
        connections: Vec::new(),
        peer_events: Vec::new(),
    };
    loop {
        remaining(deadline, "accepting a connection")?;
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if done.load(Ordering::Acquire) {
                    return Ok(recording);
                }
                wait_ready(deadline, "accepting a connection")?;
                continue;
            }
            Err(error) => return Err(format!("fixture recorder accept: {error}")),
        };
        stream
            .set_nonblocking(true)
            .map_err(|error| format!("fixture recorder connection nonblocking setup: {error}"))?;
        let mut bytes = Vec::new();
        let mut frame_start = 0;
        let mut writable = true;
        let mut chunk = [0; 8192];
        loop {
            remaining(deadline, "reading a connection to EOF")?;
            match stream.read(&mut chunk) {
                Ok(0) => {
                    if frame_start != bytes.len() {
                        return Err(format!(
                            "fixture recorder EOF after an incomplete RPC frame ({} bytes)",
                            bytes.len() - frame_start
                        ));
                    }
                    recording.connections.push(bytes);
                    break;
                }
                Ok(n) => {
                    let scan_from = bytes.len();
                    bytes.extend_from_slice(&chunk[..n]);
                    for (offset, byte) in chunk[..n].iter().enumerate() {
                        if *byte == b'\n' {
                            let end = scan_from + offset + 1;
                            // The RPC client waits for a response before it closes.
                            // Respond to each complete line and still drain to EOF.
                            let response = respond(&bytes[frame_start..end])?;
                            frame_start = end;
                            if writable {
                                if let Some(reason) = reply(&mut stream, &response, deadline)? {
                                    recording
                                        .peer_events
                                        .push(format!("reply after peer closure: {reason}"));
                                    writable = false;
                                }
                            }
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    wait_ready(deadline, "reading a connection to EOF")?;
                }
                Err(error)
                    if error.kind() == io::ErrorKind::ConnectionReset
                        && frame_start == bytes.len() =>
                {
                    recording
                        .peer_events
                        .push(format!("peer reset after complete frames: {error}"));
                    recording.connections.push(bytes);
                    break;
                }
                Err(error) => return Err(format!("fixture recorder read: {error}")),
            }
        }
    }
}

pub(super) fn verify_submission(
    writes: &[&str],
    returns: usize,
    clears: usize,
    expected: &str,
    ambiguous: bool,
) -> Result<(), String> {
    if writes != [expected] {
        return Err(format!(
            "expected exactly one matching write, got {}",
            writes.len()
        ));
    }
    if ambiguous && (returns != 0 || clears != 0) {
        return Err(format!(
            "ambiguous adoption issued {returns} Return(s) and cleared {clears} marker(s)"
        ));
    }
    if !ambiguous && returns != 1 {
        return Err(format!("expected exactly one Return, got {returns}"));
    }
    Ok(())
}
