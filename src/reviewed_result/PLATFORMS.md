# Reviewed-result reader: platform primitives for its file contract (A4264 Step 0)

Status: measured from sources on the build machine, 2026-12-14. Nothing here changes product behaviour.
This module is the reviewed crate (tip `406a30a2`) moved in verbatim. It is compiled on macOS only, and nothing calls it until the CLI entry lands (A4264 W2).

Sources (paths below are relative to these roots):
- `std/` = Rust standard library source of the toolchain the repo builds with (rustc 1.98.0 `88d9e12ae` 2026-08-18): `~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/src/rust/library/std/src`
- `libc/` = libc 0.2.186, the version in `Cargo.lock`
- `wsys/` = windows-sys 0.59.0, cys's `cfg(windows)` dependency
- `rustix/` = rustix 1.1.4, in `Cargo.lock` only through `tar` -> `xattr` (`cargo tree -i`). It is not a direct dependency of cys.
- `files.rs` and `mod.rs` = this directory

## The contract (what the macOS reader does)

| # | Requirement | macOS primitive in the reader |
| --- | --- | --- |
| C1 | Do not follow a link in any path component. | `O_NOFOLLOW_ANY` on every open (`files.rs:13`, `:42`). `ELOOP` maps to `Unsafe` (`:45`). |
| C2 | Every literal ancestor must be a searchable directory. This blocks Darwin's `..namedfork/rsrc` through a regular file. | Each prefix is opened with `O_SEARCH` (= `O_EXEC \| O_DIRECTORY`) before the final open (`files.rs:26-37`). |
| C3 | Regular files only. A FIFO must not block the open. | `O_NONBLOCK` (`files.rs:14`, `:42`), then `is_file()` on the opened handle (`:73-76`). |
| C4 | One handle. The data comes from one descriptor, and the name must still denote it after the read. | `fstat` before and after on the same descriptor, then a reopen by name. All three must agree on dev, ino, len, mtime(+ns) and ctime(+ns) (`files.rs:58-88`). |

The reader's hand-written Darwin constants equal libc's Apple values:
- `O_NOFOLLOW_ANY` 0x20000000: `libc/src/unix/bsd/apple/mod.rs:1992`
- `O_SEARCH` = `O_EXEC | O_DIRECTORY`: `:1994`, `:1993`, `:1988`
- `O_NONBLOCK` 4: `libc/src/unix/bsd/mod.rs:239`
- `ELOOP` 62: `apple/mod.rs:2259`

The reader refuses to build anywhere else (`files.rs:2-3`, `compile_error!`). It also imports `std::os::unix` (`files.rs:7`; `tests.rs:3`).

## Linux

| # | What Linux offers | Where | Gap for this module |
| --- | --- | --- | --- |
| C1 | `openat2(2)` with `RESOLVE_NO_SYMLINKS` refuses a symlink in any component. `RESOLVE_BENEATH` also confines the lookup under the root descriptor. | `libc/src/unix/linux_like/linux/mod.rs:484` (`open_how`), `:1805-1808` (`RESOLVE_*`). `SYS_openat2` = 437: `.../gnu/b64/x86_64/not_x32.rs:420`, `.../gnu/b64/aarch64/mod.rs:933`. | libc has no `openat2` wrapper, so the call goes through `libc::syscall`, which needs `unsafe`. The module is `#![forbid(unsafe_code)]` (`mod.rs:1`). The safe wrapper is `rustix::fs::openat2` (`rustix/src/fs/openat2.rs:14`, `ResolveFlags::NO_SYMLINKS` at `rustix/src/backend/linux_raw/fs/types.rs:286`), but using it makes rustix a direct dependency: a `Cargo.toml` change. On a kernel without the syscall the call fails. That failure must become a refusal, never a retry without the flag. |
| C1 (alt.) | A walk from a held directory descriptor, opening each component with `openat(O_NOFOLLOW \| O_DIRECTORY)`. std does exactly this in `remove_dir_all`. | `std/sys/fs/unix.rs:2467-2472` (`openat_nofollow_dironly`) | std's public `openat` API, `std::fs::Dir`, is unstable (`feature = "dirfd"`, issue 120426: `std/fs.rs:186-187`, `:1567`, `:1594`). The repo builds on stable, so this also needs libc (`unsafe`) or rustix. |
| C2 | No resource forks. A regular-file ancestor gives `ENOTDIR`, which the reader's `_ =>` arm already maps to `Unreadable` (`files.rs:47`). The `O_SEARCH` analog is `O_PATH \| O_DIRECTORY`. | `O_PATH`: `libc/.../gnu/b64/x86_64/mod.rs:343`, `.../aarch64/mod.rs:270` | Only the flag constant differs. |
| C3 | `O_NONBLOCK` and `fstat` work as on macOS. | `std::os::unix` (stable) | none |
| C4 | `std::os::unix::fs::MetadataExt` (dev, ino, len, mtime/_nsec, ctime/_nsec) is stable on Linux. `unchanged()` (`files.rs:58-66`) compiles as it is. | std | none |

**Linux result:** C2 to C4 port as they are. C1 has no safe primitive within the current dependencies. It needs either rustix as a direct dependency or one `unsafe` syscall, and both lie outside this module's reservation.

## Windows

| # | What Windows offers | Where | Gap for this module |
| --- | --- | --- | --- |
| C1 | `CreateFileW` + `FILE_FLAG_OPEN_REPARSE_POINT` opens a link instead of its target. std's own lstat-style opens use it. Per documentation, it acts on the final component only, so an intermediate symlink or junction is still followed (not measured here). | `std/sys/fs/windows.rs:1402-1403`, `:1578-1579`; `wsys/.../Win32/Storage/FileSystem/mod.rs:725` | Not a per-component guarantee. |
| C1 | **Per-component, race-free:** `NtOpenFile`/`NtCreateFile` relative to a held parent handle (`RootDirectory`), with `OBJ_DONT_REPARSE` + `FILE_OPEN_REPARSE_POINT`. std uses this in `remove_dir_all` (`open_link_no_reparse`). | `std/sys/fs/windows/remove_dir_all.rs:75-112`; `wsys/.../Wdk/Storage/FileSystem/mod.rs:614` (`NtCreateFile`), `:644` (`NtOpenFile`), `:1324` (`FILE_OPEN_REPARSE_POINT`); `wsys/.../Win32/System/Kernel/mod.rs:33` (`OBJ_DONT_REPARSE`); `wsys/.../Wdk/Foundation/mod.rs:1104` (`OBJECT_ATTRIBUTES`); `wsys/.../Win32/Foundation/mod.rs:8358` (`STATUS_REPARSE_POINT_ENCOUNTERED`) | std notes that `OBJ_DONT_REPARSE` "may not be available in earlier versions of Windows", and it retries WITHOUT the flag on `INVALID_PARAMETER` (`remove_dir_all.rs:87-110`). The reader must not copy that fallback: no flag means refuse. cys's windows-sys features (`Cargo.toml`, `[target.'cfg(windows)'.dependencies]`) lack `Wdk_Storage_FileSystem`, `Wdk_Foundation` and `Win32_System_Kernel`, which means a `Cargo.toml` change. The calls are FFI (`unsafe`). |
| C2 | No resource forks. NTFS alternate data streams, however, are named `name:stream`. | `mod.rs:99` | `parse()` refuses a colon only as `<letter>:` at the start (`mod.rs:99`; tested only as `D:file`, `tests.rs:68`). A path like `ab:s` passes `parse()` and could name a stream on Windows. A Windows reader must refuse `:` in every component. |
| C2 | Win32 path normalisation rewrites names: `...\nul` becomes `\\.\NUL`, and `..` is resolved. | `std/sys/path/windows.rs:215-225` (comment on `is_absolute_exact`) | The crate's own test accepts a path with trailing spaces (`" %2e%2e/텍스트  "`, `tests.rs:77-78`). Per documentation, Win32 strips trailing dots and spaces (not measured here). A Windows reader must open NT-native (relative, no Win32 normalisation) or refuse such names. |
| C3 | `GetFileType` == `FILE_TYPE_DISK`, plus `GetFileInformationByHandleEx(FileAttributeTagInfo)` (not a directory, not a reparse point) on the opened handle. std's `Metadata::is_file()` is stable. | `wsys/.../Win32/Storage/FileSystem/mod.rs:186`, `:190`, `:763`, `:780`, `:2056` | FFI (`unsafe`). The feature `Win32_Storage_FileSystem` is already enabled. |
| C4 | Handle identity is the volume serial plus the file index. std exposes both only as unstable (`windows_by_handle`, issue 63010), and the change time too (`windows_change_time`, issue 121478). On stable: `GetFileInformationByHandle` or `GetFileInformationByHandleEx(FileIdInfo)`. Windows also has a stronger primitive with no macOS equivalent: open with a share mode that denies write and delete for the life of the handle (`OpenOptionsExt::share_mode`, stable). | `std/os/windows/fs.rs:584-614` (unstable), `:193` (`share_mode`); `wsys/.../Win32/Storage/FileSystem/mod.rs:185`, `:793`, `:2174` | FFI (`unsafe`) for identity. Stable std gives size, creation time and last-write time only. |

**Windows result:** every requirement has a primitive, but none is reachable with safe, stable Rust and cys's current windows-sys features. A Windows reader needs: new windows-sys features (`Cargo.toml`), `unsafe` FFI, and a Windows path grammar on top of `parse()` (refuse `:` in any component, plus device names and trailing dots/spaces).

## What follows for A4264

- **W1 (this move).** The crate's own gate stays. The module is declared `#[cfg(target_os = "macos")]` in `src/lib.rs`, so it is absent on Windows and Linux, and `cargo check --target x86_64-pc-windows-msvc --all-targets` compiles cys without it. No file of the module changes for another platform.
- **W2 (CLI entry).** Per the plan, off macOS the entry returns the spec's UNREADABLE-class refusal and never a MATCH on an unproven platform. A new result code goes to dept-6 through the head first.
- **A Windows or Linux reader** is a separate unit. It needs a dependency or feature change, `unsafe` FFI and native measurement, all outside the A4264 reservations.
- **Native Windows and Linux: UNMEASURED.** The build machine is macOS, and the MSVC run is a cross-check that only compiles.
