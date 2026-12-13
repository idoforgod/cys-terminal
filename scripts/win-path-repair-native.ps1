param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Evidence,
    [switch]$Restricted
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:GITHUB_REF -ne 'refs/heads/fix/0156-row6-windows-path') {
    throw 'Row 6 registry rehearsal requires the authorized disposable Windows branch runner.'
}
$Installer = (Resolve-Path -LiteralPath $Installer).Path
$Evidence = [IO.Path]::GetFullPath($Evidence)
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

public static class Row6Native {
    static IntPtr HKCU = new IntPtr(unchecked((int)0x80000001));
    [DllImport("advapi32", CharSet=CharSet.Unicode)] static extern int RegOpenKeyEx(
        IntPtr root, string name, int reserved, int access, out IntPtr key);
    [DllImport("advapi32", CharSet=CharSet.Unicode)] static extern int RegQueryValueEx(
        IntPtr key, string name, IntPtr reserved, out int kind, byte[] data, ref int length);
    [DllImport("advapi32", CharSet=CharSet.Unicode)] static extern int RegSetValueEx(
        IntPtr key, string name, int reserved, int kind, byte[] data, int length);
    [DllImport("advapi32", CharSet=CharSet.Unicode)] static extern int RegDeleteValue(IntPtr key, string name);
    [DllImport("advapi32")] static extern int RegCloseKey(IntPtr key);

    public sealed class Raw {
        public int Kind;
        public byte[] Bytes;
    }
    static void Win(int rc) {
        if (rc != 0) throw new Win32Exception(rc);
    }
    public static Raw Read() {
        IntPtr key;
        Win(RegOpenKeyEx(HKCU, "Environment", 0, 1, out key));
        try {
            var data = new byte[65536];
            int len = data.Length, kind;
            int rc = RegQueryValueEx(key, "Path", IntPtr.Zero, out kind, data, ref len);
            if (rc == 2) return null;
            Win(rc);
            Array.Resize(ref data, len);
            return new Raw { Kind = kind, Bytes = data };
        } finally { RegCloseKey(key); }
    }
    public static void Seed(Raw value) {
        IntPtr key;
        Win(RegOpenKeyEx(HKCU, "Environment", 0, 2, out key));
        try {
            if (value == null) {
                int rc = RegDeleteValue(key, "Path");
                if (rc != 2) Win(rc);
            } else {
                Win(RegSetValueEx(key, "Path", 0, value.Kind, value.Bytes, value.Bytes.Length));
            }
        } finally { RegCloseKey(key); }
    }

    [DllImport("userenv", SetLastError=true)] static extern bool CreateEnvironmentBlock(
        out IntPtr block, IntPtr token, bool inherit);
    [DllImport("userenv")] static extern bool DestroyEnvironmentBlock(IntPtr block);
    public static ProcessStartInfo FreshProcess(string file, string cwd) {
        var start = new ProcessStartInfo(file) { WorkingDirectory = cwd, UseShellExecute = false };
        IntPtr block;
        using (var identity = WindowsIdentity.GetCurrent()) {
            if (!CreateEnvironmentBlock(out block, identity.Token, false))
                throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        try {
            start.Environment.Clear();
            IntPtr cursor = block;
            while (Marshal.ReadInt16(cursor) != 0) {
                string item = Marshal.PtrToStringUni(cursor);
                int split = item.IndexOf('=');
                if (split > 0) start.Environment[item.Substring(0, split)] = item.Substring(split + 1);
                cursor = IntPtr.Add(cursor, (item.Length + 1) * 2);
            }
            return start;
        } finally { DestroyEnvironmentBlock(block); }
    }

    [StructLayout(LayoutKind.Sequential)]
    struct FileId { public ulong volume, low, high; }
    [DllImport("kernel32", SetLastError=true)] static extern bool GetFileInformationByHandleEx(
        SafeFileHandle file, int informationClass, out FileId id, uint size);
    static FileId ReadFileId(SafeFileHandle file) {
        FileId id;
        // FileIdInfo (18) returns the volume serial and all 128 file-ID bits.
        if (!GetFileInformationByHandleEx(file, 18, out id, (uint)Marshal.SizeOf<FileId>()))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        return id;
    }
    public static bool SameFile(string reported, string installed) {
        using (var first = File.OpenHandle(reported, FileMode.Open, FileAccess.Read, FileShare.Read))
        using (var second = File.OpenHandle(installed, FileMode.Open, FileAccess.Read, FileShare.Read)) {
            var a = ReadFileId(first);
            var b = ReadFileId(second);
            return a.volume == b.volume && a.low == b.low && a.high == b.high;
        }
    }

    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct Startup {
        public uint size;
        public string reserved, desktop, title;
        public uint x, y, w, h, cols, rows, fill, flags;
        public ushort show, reservedSize;
        public IntPtr reservedData, stdin, stdout, stderr;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Child { public IntPtr process, thread; public uint pid, tid; }
    [DllImport("advapi32", SetLastError=true)] static extern bool CreateRestrictedToken(
        IntPtr token, uint flags, uint a, IntPtr b, uint c, IntPtr d, uint e, IntPtr f, out IntPtr result);
    [DllImport("advapi32", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcessAsUser(IntPtr token, string app, StringBuilder command,
        IntPtr p, IntPtr t, bool inherit, uint flags, IntPtr env, string cwd, ref Startup start, out Child child);
    [DllImport("kernel32", SetLastError=true)] static extern uint WaitForSingleObject(IntPtr handle, uint ms);
    [DllImport("kernel32", SetLastError=true)] static extern bool GetExitCodeProcess(IntPtr process, out int code);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32")] static extern bool TerminateProcess(IntPtr process, uint code);
    public static int RestrictedChild(string app, string command) {
        IntPtr token;
        using (var identity = WindowsIdentity.GetCurrent(TokenAccessLevels.MaximumAllowed)) {
            // LUA_TOKEN plus DISABLE_MAX_PRIVILEGE. Application controls remain enabled.
            if (!CreateRestrictedToken(identity.Token, 5, 0, IntPtr.Zero, 0, IntPtr.Zero, 0, IntPtr.Zero, out token))
                throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        try {
            var start = new Startup { size = (uint)Marshal.SizeOf(typeof(Startup)) };
            Child child;
            if (!CreateProcessAsUser(token, app, new StringBuilder(command), IntPtr.Zero, IntPtr.Zero, false,
                0, IntPtr.Zero, Environment.CurrentDirectory, ref start, out child))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            try {
                if (WaitForSingleObject(child.process, 240000) != 0) {
                    TerminateProcess(child.process, 1);
                    WaitForSingleObject(child.process, 5000);
                    throw new InvalidOperationException("restricted Windows fixture timed out");
                }
                int rc;
                if (!GetExitCodeProcess(child.process, out rc)) throw new Win32Exception(Marshal.GetLastWin32Error());
                return rc;
            } finally { CloseHandle(child.thread); CloseHandle(child.process); }
        } finally { CloseHandle(token); }
    }

    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    delegate IntPtr WindowProc(IntPtr h, uint m, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct WindowClass {
        public uint style; public WindowProc procedure; public int clsExtra, wndExtra;
        public IntPtr instance, icon, cursor, background;
        public string menu, name;
    }
    [StructLayout(LayoutKind.Sequential)] struct Msg {
        public IntPtr h; public uint message; public IntPtr w, l;
        public uint time; public int x, y; public uint reserved;
    }
    [DllImport("kernel32", CharSet=CharSet.Unicode)] static extern IntPtr GetModuleHandle(string name);
    [DllImport("user32", CharSet=CharSet.Unicode, SetLastError=true)] static extern ushort RegisterClass(ref WindowClass cls);
    [DllImport("user32", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr CreateWindowEx(
        uint ex, string cls, string label, uint style, int x, int y, int w, int h,
        IntPtr parent, IntPtr menu, IntPtr instance, IntPtr param);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr DefWindowProc(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern int GetMessage(out Msg msg, IntPtr h, uint min, uint max);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr DispatchMessage(ref Msg msg);
    static int notices;
    static readonly ManualResetEvent ready = new ManualResetEvent(false);
    static readonly WindowProc proc = OnMessage;
    static IntPtr OnMessage(IntPtr h, uint m, IntPtr w, IntPtr l) {
        if (m == 0x1a && l != IntPtr.Zero && Marshal.PtrToStringUni(l) == "Environment")
            Interlocked.Increment(ref notices);
        return DefWindowProc(h, m, w, l);
    }
    public static int Notices { get { return Volatile.Read(ref notices); } }
    public static void Listen() {
        new Thread(() => {
            var cls = new WindowClass { instance = GetModuleHandle(null), procedure = proc, name = "CysRow6EnvironmentProbe" };
            if (RegisterClass(ref cls) == 0) return;
            if (CreateWindowEx(0, cls.name, "Row6 probe", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero,
                               cls.instance, IntPtr.Zero) == IntPtr.Zero) return;
            ready.Set();
            Msg msg;
            while (GetMessage(out msg, IntPtr.Zero, 0, 0) > 0) DispatchMessage(ref msg);
        }) { IsBackground = true }.Start();
        if (!ready.WaitOne(5000)) throw new InvalidOperationException("a native broadcast receiver could not be opened");
    }
}
'@

$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    if ($Restricted) { throw 'Windows native PATH fixture still has an elevated token.' }
    $shell = (Get-Process -Id $PID).Path
    $command = '"{0}" -NoProfile -File "{1}" -Installer "{2}" -Evidence "{3}" -Restricted' -f $shell,$PSCommandPath,$Installer,$Evidence
    $code = [Row6Native]::RestrictedChild($shell, $command)
    if (Test-Path -LiteralPath $Evidence) { Get-Content -LiteralPath $Evidence }
    if ($code -ne 0) { throw "Restricted Windows public PATH fixture rc=$code" }
    exit 0
}

function RawEqual($left, $right) {
    if ($null -eq $left -or $null -eq $right) { return ($null -eq $left -and $null -eq $right) }
    return $left.Kind -eq $right.Kind -and
        [Convert]::ToBase64String($left.Bytes) -ceq [Convert]::ToBase64String($right.Bytes)
}
function Check([bool]$ok, [string]$cell) {
    if (-not $ok) { throw $cell }
    $script:Cells.Add($cell)
}
function SameResolvedExecutable([string]$Reported, [string]$Installed) {
    if ([string]::IsNullOrEmpty($Reported)) { return $false }
    return [Row6Native]::SameFile($Reported, $Installed)
}
function Lookup([bool]$Expected, [string]$Command) {
    $cmdPath = Join-Path $env:SystemRoot 'System32\cmd.exe'
    $start = [Row6Native]::FreshProcess($cmdPath, $scratch)
    foreach ($arg in @('/d', '/c', "where.exe $Command && $Command --version")) { $start.ArgumentList.Add($arg) }
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $child = [Diagnostics.Process]::Start($start)
    $reader = $child.StandardOutput.ReadToEndAsync()
    $errorReader = $child.StandardError.ReadToEndAsync()
    if (-not $child.WaitForExit(15000)) { $child.Kill($true); throw 'cmd.exe command lookup timed out' }
    $text = $reader.GetAwaiter().GetResult()
    $null = $errorReader.GetAwaiter().GetResult()
    $code = $child.ExitCode
    $child.Dispose()
    if ($Expected) {
        return ($code -eq 0 -and (SameResolvedExecutable ($text -split '\r?\n')[0] $cys))
    }
    return ($code -ne 0)
}
function LookupPowerShell {
    $shell = (Get-Process -Id $PID).Path
    $start = [Row6Native]::FreshProcess($shell, $scratch)
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($arg in @('-NoProfile', '-Command',
        '$item = Get-Command cys.exe -CommandType Application -ErrorAction Stop; $item.Source; & cys.exe --version; exit $LASTEXITCODE')) {
        $start.ArgumentList.Add($arg)
    }
    $child = [Diagnostics.Process]::Start($start)
    $reader = $child.StandardOutput.ReadToEndAsync()
    $errorReader = $child.StandardError.ReadToEndAsync()
    if (-not $child.WaitForExit(15000)) { $child.Kill($true); throw 'PowerShell command lookup timed out' }
    $text = $reader.GetAwaiter().GetResult()
    $null = $errorReader.GetAwaiter().GetResult()
    $code = $child.ExitCode
    $child.Dispose()
    return ($code -eq 0 -and (SameResolvedExecutable ($text -split '\r?\n')[0] $cys))
}

$Cells = [Collections.Generic.List[string]]::new()
$state = Join-Path $env:LOCALAPPDATA 'cys-path-repair'
$cys = Join-Path $env:LOCALAPPDATA 'cys\cys.exe'
if ((Test-Path -LiteralPath $state) -or (Test-Path -LiteralPath $cys)) {
    throw 'The Windows PATH fixture requires a clean hosted installation and receipt history.'
}
$scratch = (New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ('row6-' + [guid]::NewGuid()))).FullName
$original = [Row6Native]::Read()
$sample = [Row6Native+Raw]::new()
$sample.Kind = 2
$sample.Bytes = [Text.Encoding]::Unicode.GetBytes("; ; " + [char]0)
try {
    [Row6Native]::Seed($sample)
    Check (RawEqual ([Row6Native]::Read()) $sample) 'raw fixture preserves separator-only REG_EXPAND_SZ'
    Check (Lookup $false 'cys.exe') 'fresh cmd cannot resolve Cys before install'
    [Row6Native]::Listen()
    $preceding = [Row6Native]::Notices
    $setup = Start-Process -FilePath $Installer -ArgumentList '/S' -Wait -PassThru
    Check ($setup.ExitCode -eq 0) 'per-user NSIS install succeeded'
    $alias = if ($cys.StartsWith('\\')) { '\\?\UNC\' + $cys.Substring(2) } else { '\\?\' + $cys }
    Check (SameResolvedExecutable $alias $cys) 'verbatim report names the installed file'
    Check (-not (SameResolvedExecutable $Installer $cys)) 'different executable refused by file identity'
    $after = [Row6Native]::Read()
    $pathText = [Text.Encoding]::Unicode.GetString($after.Bytes)
    $seedPrefix = [Text.Encoding]::Unicode.GetString($sample.Bytes).TrimEnd([char]0) + ';'
    Check ($after.Kind -eq $sample.Kind -and $pathText.EndsWith([char]0) -and
        $pathText.StartsWith($seedPrefix, [StringComparison]::Ordinal)) 'post-install prefix and registry type'
    $added = $pathText.Substring($seedPrefix.Length, $pathText.Length - $seedPrefix.Length - 1)
    Check ([IO.Path]::IsPathFullyQualified($added) -and -not $added.Contains(';') -and
        -not $added.StartsWith('\\?\') -and -not $added.StartsWith('\\.\') -and
        (SameResolvedExecutable ([IO.Path]::Combine($added, 'cys.exe')) $cys)) 'PATH holds one ordinary directory for the installed file'
    Check ([Row6Native]::Notices -gt $preceding) 'native Environment broadcast received'
    Check (Lookup $true 'cys.exe') 'fresh cmd resolves and runs installed executable'
    Check (LookupPowerShell) 'fresh PowerShell resolves and runs installed executable'
    $lock = [IO.File]::Open((Join-Path $state 'lock'), 'Open', 'ReadWrite', 'None')
    try {
        & $cys path-repair install
        Check ($LASTEXITCODE -ne 0 -and (RawEqual ([Row6Native]::Read()) $after)) 'another process cannot write with the state lock held'
    } finally { $lock.Dispose() }
    & $cys path-repair install
    Check ($LASTEXITCODE -eq 0 -and (RawEqual ([Row6Native]::Read()) $after)) 'same install generation is idempotent'
    & $cys path-repair undo
    Check ($LASTEXITCODE -eq 0 -and (RawEqual ([Row6Native]::Read()) $sample)) 'installed CLI undo restores exact bytes and kind'
    Check (Lookup $false 'cys.exe') 'fresh cmd cannot resolve Cys after undo'
    & $cys path-repair undo
    Check ($LASTEXITCODE -eq 0 -and (RawEqual ([Row6Native]::Read()) $sample)) 'repeated undo leaves exact value'
} finally {
    [Row6Native]::Seed($original)
    if (-not (RawEqual ([Row6Native]::Read()) $original)) { throw 'Native fixture failed to restore its starting HKCU PATH.' }
    [ordered]@{
        commit = $env:GITHUB_SHA
        run = $env:GITHUB_RUN_ID
        image = $env:ImageVersion
        installerSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $Installer).Hash
        installedSha256 = if (Test-Path -LiteralPath $cys) { (Get-FileHash -Algorithm SHA256 -LiteralPath $cys).Hash } else { $null }
        passed = @($Cells.ToArray())
        restored = $true
    } | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath $Evidence -Encoding utf8
}
Get-Content -LiteralPath $Evidence
