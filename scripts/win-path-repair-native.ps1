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
$installerHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $Installer).Hash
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
    [DllImport("kernel32")] static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32", SetLastError=true)] static extern bool IsProcessInJob(
        IntPtr process, IntPtr job, [MarshalAs(UnmanagedType.Bool)] out bool result);
    public static bool? InJob() {
        bool result;
        return IsProcessInJob(GetCurrentProcess(), IntPtr.Zero, out result) ? result : (bool?)null;
    }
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
function InvokeFixtureChild([string]$Image, [string[]]$Arguments, [int]$TimeoutMs, [hashtable]$Vars = @{}) {
    $start = [Row6Native]::FreshProcess($Image, $scratch)
    foreach ($arg in $Arguments) { $start.ArgumentList.Add($arg) }
    foreach ($entry in $Vars.GetEnumerator()) { $start.Environment[$entry.Key] = $entry.Value }
    $child = [Diagnostics.Process]::Start($start)
    if ($null -eq $child) { throw "No process handle for $Image." }
    try {
        if (-not $child.WaitForExit($TimeoutMs)) {
            $child.Kill($true)
            $null = $child.WaitForExit(2000)
            throw [TimeoutException]::new("$Image exceeded ${TimeoutMs}ms.")
        }
        return $child.ExitCode
    } finally {
        $child.Dispose()
    }
}

function FixtureError([System.Management.Automation.ErrorRecord]$Record) {
    $cause = $Record.Exception
    while ($cause.InnerException) { $cause = $cause.InnerException }
    $nativeCode = if ($cause -is [ComponentModel.Win32Exception]) { $cause.NativeErrorCode } else { $null }
    return [pscustomobject]@{ type = $cause.GetType().Name; nativeErrorCode = $nativeCode; message = $cause.Message }
}
function ReadChildReceipt([string]$Path, [string]$Nonce, [int]$ExitCode) {
    $lines = [IO.File]::ReadAllLines($Path)
    if ($lines.Length -lt 2 -or $lines[0] -cne $Nonce -or $lines[-1] -cne [string]$ExitCode) {
        throw 'Child scratch receipt has the wrong nonce or exit status.'
    }
    return [pscustomobject]@{ exitCode = $ExitCode; output = @($lines | Select-Object -Skip 1 -SkipLast 1) }
}
function InvokeReceiptChild([string]$Image, [string[]]$Arguments, [string]$Mode) {
    $nonce = $runNonce + [guid]::NewGuid().ToString('N')
    $name = "$nonce.txt"
    $path = Join-Path $scratch $name
    if (Test-Path -LiteralPath $path) { throw 'Child scratch receipt already exists.' }
    $code = InvokeFixtureChild $Image $Arguments 15000 @{
        ROW6_RECEIPT = $name; ROW6_NONCE = $nonce; ROW6_MODE = $Mode
    }
    return ReadChildReceipt $path $nonce $code
}
function MeasureLaunch([scriptblock]$Probe) {
    try {
        return (& $Probe)
    } catch {
        return [pscustomobject]@{ status = 'FAIL'; error = (FixtureError $_) }
    }
}
function Lookup([bool]$Expected) {
    $result = InvokeReceiptChild $cmdPath @('/d', '/c', '.\row6-receipt.cmd') 'lookup'
    if (-not $Expected) { return ($result.exitCode -eq 1 -and $result.output.Count -eq 0) }
    return ($result.exitCode -eq 0 -and (SameResolvedExecutable $result.output[0] $cys))
}
function LookupPowerShell {
    $result = InvokeReceiptChild $shell @('-NoProfile', '-NonInteractive', '-File', '.\row6-receipt.ps1') 'lookup'
    return ($result.exitCode -eq 0 -and (SameResolvedExecutable $result.output[0] $cys))
}
function CysPathRepair([string]$Action) {
    return (InvokeFixtureChild $cys @('path-repair', $Action) 10000)
}
function ReadPathHookResult([string]$InstallDirectory, [datetime]$StartedAt) {
    $result = [ordered]@{ source = 'cys-path-repair-hook.txt'; status = 'missing' }
    $path = Join-Path $InstallDirectory $result.source
    try {
        $handle = [IO.File]::OpenRead($path)
        try {
            $length = $handle.Length
            if ($length -lt 1 -or $length -gt 256) { throw 'Hook record size is outside its contract.' }
            $bytes = [byte[]]::new($length)
            $handle.ReadExactly($bytes)
            if ($handle.ReadByte() -ne -1) { throw 'Hook record grew during read.' }
        } finally { $handle.Dispose() }
    } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] {
        return $result
    } catch {
        $result.status = 'unreadable'
        $result.error = FixtureError $_
        return $result
    }
    $record = [Text.Encoding]::ASCII.GetString($bytes)
    $format = '\Aaction=install status=(exit|start-error|wait-error|exit-query-error|timeout) code=(-?[0-9]{1,10}) timeout=([01]) utcFileTime=([0-9]{1,18}) version=([0-9A-Za-z.+-]{1,64}) termination=(none|confirmed|unconfirmed)\r\n\z'
    if ($record -cnotmatch $format) {
        $result.status = 'invalid'
        return $result
    }
    try { $utc = [datetime]::FromFileTimeUtc([long]$Matches[4]) } catch {
        $result.status = 'invalid'
        return $result
    }
    if ($utc -lt $StartedAt -or $utc -gt [datetime]::UtcNow) {
        $result.status = 'stale'
        return $result
    }
    if (($Matches[1] -ceq 'timeout') -ne ($Matches[3] -ceq '1')) {
        $result.status = 'invalid'
        return $result
    }
    $result.status = $Matches[1]
    $result.code = [long]$Matches[2]
    $result.timeout = ($Matches[3] -ceq '1')
    $result.utc = $utc.ToString('o')
    $result.version = $Matches[5]
    $result.termination = $Matches[6]
    return $result
}
function MeasureOldFlagControl {
    $result = [ordered]@{
        status = 'unmeasured'; flag = '0x08000000'; argument = '--version'
        parent = 'x86 Unicode NSIS GUI'; consoleCP = $null
        startError = $null; startErrorHex = $null; exitCode = $null; exitHex = $null
        compilerExit = $null; launcherExit = $null; error = $null
    }
    try {
        $compiler = Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'
        $source = Join-Path $PSScriptRoot 'tests\row6-old-flag-control.nsi'
        $scriptCopy = Join-Path $scratch 'row6-old-flag-control.nsi'
        Copy-Item -LiteralPath $source -Destination $scriptCopy
        $result.compilerExit = InvokeFixtureChild $compiler @('/V1', '/WX', '/INPUTCHARSET', 'UTF8', $scriptCopy) 15000
        if ($result.compilerExit -ne 0) { throw 'The old-flag launcher did not compile.' }
        $launcher = Join-Path $scratch 'row6-old-flag-control.exe'
        $result.launcherExit = InvokeFixtureChild $launcher @() 15000 @{
            ROW6_OLD_FLAG_CYS = $cys; ROW6_OLD_FLAG_CWD = $expectedInstallDirectory
        }
        if ($result.launcherExit -ne 0) { throw 'The old-flag launcher did not leave a usable result.' }
        $receipt = Join-Path $scratch 'row6-old-flag-result.txt'
        $record = [IO.File]::ReadAllText($receipt)
        if ($record -cnotmatch '\Astatus=(parent-has-console|start-error|wait-error|timeout|exit-query-error|exit) code=(-?[0-9]{1,10}) consoleCP=([0-9]{1,10})\r\n\z') {
            throw 'The old-flag launcher returned an invalid result.'
        }
        $code = [long]$Matches[2]
        $result.status = $Matches[1]
        $result.consoleCP = [long]$Matches[3]
        $hex = '0x{0:X8}' -f ($code -band [long]4294967295)
        if ($result.status -ceq 'exit') {
            $result.exitCode = $code
            $result.exitHex = $hex
        } elseif ($result.status -ceq 'start-error') {
            $result.startError = $code
            $result.startErrorHex = $hex
        }
    } catch { $result.error = FixtureError $_ }
    return $result
}
function MeasureRawPath($Image, [string]$ExpectedPrefix) {
    $present = $null -ne $Image
    $decoded = if ($present) { [Text.Encoding]::Unicode.GetString($Image.Bytes) } else { $null }
    return [ordered]@{
        present = $present
        registryType = if ($present) { $Image.Kind } else { $null }
        bytesHex = if ($present) { [Convert]::ToHexString($Image.Bytes) } else { $null }
        decoded = $decoded
        predicates = [ordered]@{
            regExpandSz = ($present -and $Image.Kind -eq 2)
            finalUtf16Nul = ($present -and $decoded.EndsWith([char]0))
            exactPrefix = ($present -and $decoded.StartsWith($ExpectedPrefix, [StringComparison]::Ordinal))
        }
    }
}
function InvokeNotTheHook([string]$ExpectedPrefix) {
    # The installer sends the hook output to its details page and discards the
    # status. A separate invocation supplies evidence of its own attempt only.
    $program = @'
@echo off
setlocal DisableDelayedExpansion
set "ERRORLEVEL="
"%ROW6_DIAG_EXE%" path-repair install > "row6-not-the-hook.stdout" 2> "row6-not-the-hook.stderr"
exit /b %errorlevel%
'@
    [IO.File]::WriteAllText((Join-Path $scratch 'row6-not-the-hook.cmd'),
        $program.Replace("`r`n", "`n").Replace("`n", "`r`n") + "`r`n", [Text.Encoding]::ASCII)
    $notTheHook.exitCode = InvokeFixtureChild $cmdPath @('/d', '/c', '.\row6-not-the-hook.cmd') 15000 @{ ROW6_DIAG_EXE = $cys }
    $notTheHook.pathAfter = MeasureRawPath ([Row6Native]::Read()) $ExpectedPrefix
    foreach ($stream in 'stdout', 'stderr') {
        $path = Join-Path $scratch "row6-not-the-hook.$stream"
        if ([IO.File]::Exists($path)) { $notTheHook[$stream] = [IO.File]::ReadAllText($path) }
    }
}
function WriteReceiptPrograms {
    $cmd = @'
@echo off
setlocal DisableDelayedExpansion
set "ERRORLEVEL="
> "%ROW6_RECEIPT%" echo(%ROW6_NONCE%
if "%ROW6_MODE%"=="probe" goto probe
"%SystemRoot%\System32\where.exe" cys.exe >> "%ROW6_RECEIPT%"
set "result=%errorlevel%"
if not "%result%"=="0" goto finish
cys.exe --version
set "result=%errorlevel%"
goto finish
:probe
>> "%ROW6_RECEIPT%" echo(row6-scratch-probe
set "result=0"
:finish
>> "%ROW6_RECEIPT%" echo(%result%
exit /b %result%
'@
    [IO.File]::WriteAllText((Join-Path $scratch 'row6-receipt.cmd'),
        $cmd.Replace("`r`n", "`n").Replace("`n", "`r`n") + "`r`n", [Text.Encoding]::ASCII)
    @'
$item = Get-Command cys.exe -CommandType Application -ErrorAction Stop
& cys.exe --version
$code = $LASTEXITCODE
[IO.File]::WriteAllLines((Join-Path (Get-Location).Path $env:ROW6_RECEIPT), @($env:ROW6_NONCE, $item.Source, [string]$code))
exit $code
'@ | Set-Content -LiteralPath (Join-Path $scratch 'row6-receipt.ps1') -Encoding utf8
}

$Cells = [Collections.Generic.List[string]]::new()
$diagnostics = [ordered]@{
    bareNoOp = @{ status = 'NOT_RUN' }
    childReceipt = @{ status = 'NOT_RUN' }
}
$context = $null
$failure = $null
$registryTouched = $false
$restored = $false
$state = Join-Path $env:LOCALAPPDATA 'cys-path-repair'
$cys = Join-Path $env:LOCALAPPDATA 'cys\cys.exe'
$expectedInstallDirectory = [IO.Path]::GetDirectoryName($cys)
$postInstallPath = $null
$postInstallAssertionReached = $false
$oldFlagControl = [ordered]@{ status = 'not-run' }
$pathHook = [ordered]@{ source = 'cys-path-repair-hook.txt'; status = 'not-read' }
$notTheHook = [ordered]@{ label = 'not-the-hook'; attempted = $false; exitCode = $null; stdout = $null; stderr = $null; pathAfter = $null; error = $null }
$shell = (Get-Process -Id $PID).Path
$cmdPath = Join-Path $env:SystemRoot 'System32\cmd.exe'
function WriteFixtureEvidence([switch]$PathCheckpoint) {
    $stagedEvidence = "$Evidence.next"
    [ordered]@{
        commit = $env:GITHUB_SHA
        run = $env:GITHUB_RUN_ID
        image = $env:ImageVersion
        installerSha256 = $installerHash
        installedSha256 = if (-not $PathCheckpoint -and (Test-Path -LiteralPath $cys)) { (Get-FileHash -Algorithm SHA256 -LiteralPath $cys).Hash } else { $null }
        diagnostics = $diagnostics
        launchContext = $context
        expectedInstallDirectory = $expectedInstallDirectory
        postInstallPath = $postInstallPath
        pathHook = $pathHook
        oldFlagControl = $oldFlagControl
        notTheHook = $notTheHook
        passed = @($Cells.ToArray())
        registryTouched = $registryTouched
        restored = $restored
        failure = $failure
    } | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $stagedEvidence -Encoding utf8
    [IO.File]::Move($stagedEvidence, $Evidence, $true)
}

$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    try {
        if ($Restricted) { throw 'Windows native PATH fixture still has an elevated token.' }
        $command = '"{0}" -NoProfile -File "{1}" -Installer "{2}" -Evidence "{3}" -Restricted' -f $shell,$PSCommandPath,$Installer,$Evidence
        $code = [Row6Native]::RestrictedChild($shell, $command)
        if (Test-Path -LiteralPath $Evidence) { Get-Content -LiteralPath $Evidence }
        if ($code -ne 0) { throw "Restricted Windows public PATH fixture rc=$code" }
        if (-not (Test-Path -LiteralPath $Evidence)) { throw 'Restricted fixture did not leave its receipt.' }
    } catch {
        if (-not (Test-Path -LiteralPath $Evidence)) {
            $failure = FixtureError $_
            $registryTouched = $null # Child did not leave evidence of whether it reached the registry.
            WriteFixtureEvidence
        }
        throw
    }
    exit 0
}
$originalRead = $false
$sample = [Row6Native+Raw]::new()
$sample.Kind = 2
$sample.Bytes = [Text.Encoding]::Unicode.GetBytes("; ; " + [char]0)
$seedPrefix = [Text.Encoding]::Unicode.GetString($sample.Bytes).TrimEnd([char]0) + ';'
try {
    if ((Test-Path -LiteralPath $state) -or (Test-Path -LiteralPath $cys)) {
        throw 'The Windows PATH fixture requires a clean hosted installation and receipt history.'
    }
    $scratch = (New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ('row6-' + [guid]::NewGuid()))).FullName
    $runNonce = [guid]::NewGuid().ToString('N')
    WriteReceiptPrograms
    $context = [ordered]@{
        cmd = $cmdPath
        cwd = $scratch
        restricted = [bool]$Restricted
        inJob = [Row6Native]::InJob()
        powershell = $PSVersionTable.PSVersion.ToString()
        dotnet = [Environment]::Version.ToString()
    }
    $original = [Row6Native]::Read()
    $originalRead = $true
    $diagnostics.bareNoOp = MeasureLaunch {
        $code = InvokeFixtureChild $cmdPath @('/d', '/c', 'exit 0') 5000
        if ($code -ne 0) { throw "Bare CMD no-op exited $code." }
        @{ status = 'PASS'; exitCode = $code }
    }
    WriteFixtureEvidence
    $diagnostics.childReceipt = MeasureLaunch {
        $result = InvokeReceiptChild $cmdPath @('/d', '/c', '.\row6-receipt.cmd') 'probe'
        if ($result.exitCode -ne 0 -or $result.output.Count -ne 1 -or $result.output[0] -cne 'row6-scratch-probe') {
            throw 'Child scratch receipt probe did not return its expected marker and exit 0.'
        }
        @{ status = 'PASS'; exitCode = $result.exitCode; nonceVerified = $true }
    }
    WriteFixtureEvidence
    if ($diagnostics.bareNoOp.status -ne 'PASS' -or $diagnostics.childReceipt.status -ne 'PASS') {
        throw 'Bare launch or child scratch receipt failed before any registry write.'
    }

    $registryTouched = $true
    WriteFixtureEvidence
    [Row6Native]::Seed($sample)
    Check (RawEqual ([Row6Native]::Read()) $sample) 'raw fixture preserves separator-only REG_EXPAND_SZ'
    Check (Lookup $false) 'fresh cmd cannot resolve Cys before install'
    [Row6Native]::Listen()
    $preceding = [Row6Native]::Notices
    $installStarted = [datetime]::UtcNow
    $setup = InvokeFixtureChild $Installer @('/S') 75000
    $after = [Row6Native]::Read()
    $postInstallPath = MeasureRawPath $after $seedPrefix
    WriteFixtureEvidence -PathCheckpoint
    $pathHook = ReadPathHookResult $expectedInstallDirectory $installStarted
    $pathHook.productReceiptDirectoryPresent = Test-Path -LiteralPath $state -PathType Container
    WriteFixtureEvidence -PathCheckpoint
    Check ($setup -eq 0) 'per-user NSIS install succeeded'
    $alias = if ($cys.StartsWith('\\')) { '\\?\UNC\' + $cys.Substring(2) } else { '\\?\' + $cys }
    Check (SameResolvedExecutable $alias $cys) 'verbatim report names the installed file'
    Check (-not (SameResolvedExecutable $Installer $cys)) 'different executable refused by file identity'
    $pathText = [Text.Encoding]::Unicode.GetString($after.Bytes)
    $postInstallAssertionReached = $true
    Check ($after.Kind -eq $sample.Kind -and $pathText.EndsWith([char]0) -and
        $pathText.StartsWith($seedPrefix, [StringComparison]::Ordinal)) 'post-install prefix and registry type'
    $added = $pathText.Substring($seedPrefix.Length, $pathText.Length - $seedPrefix.Length - 1)
    Check ([IO.Path]::IsPathFullyQualified($added) -and -not $added.Contains(';') -and
        -not $added.StartsWith('\\?\') -and -not $added.StartsWith('\\.\') -and
        (SameResolvedExecutable ([IO.Path]::Combine($added, 'cys.exe')) $cys)) 'PATH holds one ordinary directory for the installed file'
    Check ([Row6Native]::Notices -gt $preceding) 'native Environment broadcast received'
    Check (Lookup $true) 'fresh cmd resolves and runs installed executable'
    Check (LookupPowerShell) 'fresh PowerShell resolves and runs installed executable'
    $lock = [IO.File]::Open((Join-Path $state 'lock'), 'Open', 'ReadWrite', 'None')
    try {
        $code = CysPathRepair 'install'
        Check ($code -ne 0 -and (RawEqual ([Row6Native]::Read()) $after)) 'another process cannot write with the state lock held'
    } finally { $lock.Dispose() }
    $code = CysPathRepair 'install'
    Check ($code -eq 0 -and (RawEqual ([Row6Native]::Read()) $after)) 'same install generation is idempotent'
    $code = CysPathRepair 'undo'
    Check ($code -eq 0 -and (RawEqual ([Row6Native]::Read()) $sample)) 'installed CLI undo restores exact bytes and kind'
    Check (Lookup $false) 'fresh cmd cannot resolve Cys after undo'
    $code = CysPathRepair 'undo'
    Check ($code -eq 0 -and (RawEqual ([Row6Native]::Read()) $sample)) 'repeated undo leaves exact value'
} catch {
    $failure = FixtureError $_
    if ($Cells.Contains('different executable refused by file identity') -and $postInstallPath -and -not (
        $postInstallPath.predicates.regExpandSz -and $postInstallPath.predicates.finalUtf16Nul -and $postInstallPath.predicates.exactPrefix)) {
        $notTheHook.attempted = $true
        try { InvokeNotTheHook $seedPrefix } catch { $notTheHook.error = FixtureError $_ }
    }
    throw
} finally {
    try {
        if ($registryTouched) { [Row6Native]::Seed($original) }
        if ($originalRead) {
            $restored = RawEqual ([Row6Native]::Read()) $original
            if (-not $restored) { throw 'Native fixture failed to preserve its starting HKCU PATH.' }
        }
    } catch {
        $failure = FixtureError $_
        throw
    } finally {
        # Run after the existing checks and cleanup to keep this report-only and
        # avoid changing the time available for the notification assertion.
        if ($postInstallAssertionReached -and $restored) {
            $oldFlagControl = MeasureOldFlagControl
        }
        WriteFixtureEvidence
    }
}
Get-Content -LiteralPath $Evidence
