# The M4 end-to-end install check on Windows (plans/m4-installable-alpha.md
# §7): installs vinex with dist's PowerShell installer from a local server,
# through the documented one-liner, and checks what it writes and prints.
# Runs under Windows PowerShell 5.1 (powershell.exe), as the one-liner does.
#
#   powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\install-check.ps1 `
#       run -Dir <served-dir> -Url <base-url> -Target <triple> -Version <v> [-Cases <n>,<n>...]
#   powershell.exe ... -File scripts\install-check.ps1 release -Tag <tag> -Version <v> [-GithubBase <url>]
#
# `release` checks a published release (case 26): the README's one-liner for
# <tag> installs a vinex that reports <version>. -GithubBase replaces
# https://github.com in the one-liner and is given to the installer as
# VINEX_INSTALLER_GITHUB_BASE_URL (a local test).
#
# <served-dir> is the directory served at <base-url>: vinex-installer.ps1 and
# the archives; `run` adds `empty\` to it while it runs. `-Cases` runs the
# listed cases in that order (default: 15).
# Each case prints `ok <n>` or `FAIL <n>: expected ... / got ...`; the script
# exits 1 if any case failed, 2 on a usage error. Every installer runs in a
# minimal environment (see $inherited), with TEMP in the scratch directory,
# and the user Path (HKCU\Environment) is restored after each case, even on
# failure.

param(
    [string]$Mode = '',
    [string]$Dir = '',
    [string]$Url = '',
    [string]$Target = '',
    [string]$Version = '',
    [string]$Cases = '15',
    [string]$Tag = '',
    [string]$GithubBase = ''
)

$ErrorActionPreference = 'Stop'
$script:failed = $false

function Usage {
    [Console]::Error.WriteLine('usage: install-check.ps1 run -Dir <served-dir> -Url <base-url> -Target <triple> -Version <v> [-Cases <n>,<n>...]')
    [Console]::Error.WriteLine('       install-check.ps1 release -Tag <tag> -Version <v> [-GithubBase <url>]')
    exit 2
}

# What the one-liner fetches, and the installer's VINEX_DOWNLOAD_URL (none in
# release mode: the installer's own release URL is what is checked).
$script:installerUrl = "$Url/vinex-installer.ps1"
$script:downloadUrl = $Url

function Say([string]$line) {
    [Console]::Out.WriteLine($line)
}

function Ok($n) {
    Say "ok $n"
}

function Fail($n, $expected, $got) {
    Say "FAIL ${n}: expected $expected / got $got"
    $script:failed = $true
}

# A fresh empty directory under the scratch directory.
function Fresh {
    $path = Join-Path $script:scratch ([guid]::NewGuid().ToString('N').Substring(0, 8))
    (New-Item -ItemType Directory -Path $path).FullName
}

# The user Path as stored (unexpanded) with its registry type, or $null.
function Get-UserPath {
    $key = Get-Item -LiteralPath 'HKCU:\Environment'
    if ($key.GetValueNames() -notcontains 'Path') { return $null }
    [pscustomobject]@{
        Value = $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
        Kind  = $key.GetValueKind('Path')
    }
}

# The entries of a saved user Path.
function Entries($saved) {
    if ($null -eq $saved) { return @() }
    @($saved.Value -split ';' | Where-Object { $_ -ne '' })
}

# Puts the user Path back as it was before case $n, if it is unchanged but
# for the installer's edit (one entry added in front), then broadcasts
# WM_SETTINGCHANGE as the installer does, so that new shells see it.
# Otherwise another program changed it during the case: it is left as it is,
# and the case fails. (A change between this check and the write is still
# lost; the window is short.)
function Restore-UserPath($n, $saved) {
    $now = Get-UserPath
    if ($null -eq $now -and $null -eq $saved) { return }
    if ($null -ne $now -and $null -ne $saved -and $now.Value -ceq $saved.Value -and $now.Kind -eq $saved.Kind) {
        return
    }
    $nowEntries = @(Entries $now)
    $savedEntries = @(Entries $saved)
    if ($nowEntries.Count -ne $savedEntries.Count + 1 -or
        (@($nowEntries | Select-Object -Skip 1) -join ';') -cne ($savedEntries -join ';')) {
        Fail $n 'the user Path as saved, or with one entry added in front (left as it is)' "$($now.Value)"
        return
    }
    if ($null -eq $saved) {
        Remove-ItemProperty -LiteralPath 'HKCU:\Environment' -Name Path
    } else {
        Set-ItemProperty -LiteralPath 'HKCU:\Environment' -Name Path -Value $saved.Value -Type $saved.Kind
    }
    $dummy = 'vinex-install-check-' + [guid]::NewGuid().ToString()
    [Environment]::SetEnvironmentVariable($dummy, 'x', 'User')
    [Environment]::SetEnvironmentVariable($dummy, [NullString]::Value, 'User')
}

# Whether two paths name the same directory (a trailing \ or a / aside).
function Same-Dir([string]$a, [string]$b) {
    [IO.Path]::GetFullPath($a).TrimEnd('\') -eq [IO.Path]::GetFullPath($b).TrimEnd('\')
}

$powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'

# The variables the installer inherits from this script: what Windows and
# powershell.exe need to start, and what $HOME comes from (HOMEDRIVE,
# HOMEPATH, USERPROFILE). Nothing else: no GITHUB_PATH, XDG_*, VINEX_*,
# INSTALLER_*, CARGO_*, proxy or other variable of the caller's reaches it,
# as `env -i` does in install-check.sh.
$inherited = @(
    'ALLUSERSPROFILE', 'APPDATA', 'COMPUTERNAME', 'ComSpec', 'CommonProgramFiles',
    'CommonProgramFiles(x86)', 'CommonProgramW6432', 'HOMEDRIVE', 'HOMEPATH',
    'LOCALAPPDATA', 'NUMBER_OF_PROCESSORS', 'OS', 'PATH', 'PATHEXT',
    'PROCESSOR_ARCHITECTURE', 'PROCESSOR_IDENTIFIER', 'PROCESSOR_LEVEL',
    'PROCESSOR_REVISION', 'ProgramData', 'ProgramFiles', 'ProgramFiles(x86)',
    'ProgramW6432', 'PUBLIC', 'SystemDrive', 'SystemRoot', 'USERDOMAIN', 'USERNAME',
    'USERPROFILE', 'windir'
)

# Runs the documented one-liner (for $script:installerUrl) in a new
# powershell.exe, from a fresh directory, with only the $inherited
# variables, VINEX_DOWNLOAD_URL ($script:downloadUrl, if any), TEMP and TMP
# at <dir>\tmp (design §7: the installer downloads and unpacks there), and
# the variables in $set. Returns its exit code, stdout and stderr.
function Install([string]$dir, [hashtable]$set) {
    $tmp = (New-Item -ItemType Directory -Force -Path (Join-Path $dir 'tmp')).FullName
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $powershell
    $psi.Arguments = "-ExecutionPolicy Bypass -c `"irm $script:installerUrl | iex`""
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.WorkingDirectory = Fresh
    $env_ = $psi.EnvironmentVariables
    $env_.Clear()
    foreach ($name in $inherited) {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ($null -ne $value) { $env_[$name] = $value }
    }
    if ($script:downloadUrl) { $env_['VINEX_DOWNLOAD_URL'] = $script:downloadUrl }
    # GetTempPath reads TMP first, then TEMP.
    $env_['TMP'] = $tmp
    $env_['TEMP'] = $tmp
    foreach ($name in $set.Keys) { $env_[$name] = $set[$name] }
    $p = [Diagnostics.Process]::Start($psi)
    $out = $p.StandardOutput.ReadToEndAsync()
    $err = $p.StandardError.ReadToEndAsync()
    $p.WaitForExit()
    [pscustomobject]@{ Code = $p.ExitCode; Out = $out.Result; Err = $err.Result }
}

function Lines([string]$text) {
    @($text -split "`r?`n" | Where-Object { $_ -ne '' })
}

# The output of a case, indented, for the log.
function Show($n, $r) {
    Say "# case $n (exit $($r.Code)):"
    foreach ($line in Lines $r.Out) { Say "    stdout| $line" }
    foreach ($line in Lines $r.Err) { Say "    stderr| $line" }
}

# The directory the installer said it installed to, or $null.
function Installed-To($r) {
    $found = @(Lines $r.Out | Where-Object { $_ -like 'installing to *' })
    if ($found.Count -ne 1) { return $null }
    $found[0].Substring('installing to '.Length)
}

# Runs a case; the user Path is restored after it, even on failure.
function Run-Case($n, [scriptblock]$body) {
    $saved = Get-UserPath
    try {
        & $body
    } catch {
        Fail $n 'no error' "$_"
    } finally {
        Restore-UserPath $n $saved
    }
}

# The installer with XDG_BIN_HOME and LOCALAPPDATA in a scratch directory.
function Case-15 {
    $s = Fresh
    $bin = Join-Path $s 'bin'
    $appdata = Join-Path $s 'appdata'
    $before = @(Entries (Get-UserPath))
    $r = Install $s @{ XDG_BIN_HOME = $bin; LOCALAPPDATA = $appdata }
    $after = @(Entries (Get-UserPath))
    Show 15 $r
    $exe = Join-Path $bin 'vinex.exe'
    $to = Installed-To $r
    $downloading = "downloading vinex $Version ($Target)"
    $receipt = Join-Path $appdata 'vinex\vinex-receipt.json'
    if ($r.Code -ne 0) {
        Fail 15 'exit 0' "exit $($r.Code): $($r.Err)"
    } elseif (@(Lines $r.Out) -cnotcontains $downloading) {
        Fail 15 "stdout line '$downloading'" $r.Out
    } elseif ($null -eq $to -or -not (Same-Dir $to $bin)) {
        Fail 15 "stdout line 'installing to $bin'" $r.Out
    } elseif (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        Fail 15 $exe (@(Get-ChildItem -LiteralPath $s -Recurse -Name) -join ' ')
    } elseif (-not (Test-Path -LiteralPath $receipt -PathType Leaf)) {
        Fail 15 "a receipt at $receipt" (@(Get-ChildItem -LiteralPath $s -Recurse -Name) -join ' ')
    } elseif ($after.Count -ne $before.Count + 1 -or -not (Same-Dir $after[0] $bin) -or
              (@($after | Select-Object -Skip 1) -join ';') -cne ($before -join ';')) {
        Fail 15 "the user Path gaining $bin" "$($after -join ';') (before: $($before -join ';'))"
    } else {
        Say "    user Path entry added: $($after[0])"
        $got = @(& $exe --version)
        $codes = @($LASTEXITCODE)
        $got += @(& $exe eval '1 + 1')
        $codes += $LASTEXITCODE
        $want = @("vinex $Version", '2')
        if (($got -join "`n") -cne ($want -join "`n") -or ($codes -join ',') -ne '0,0') {
            Fail 15 "$($want -join ', '), exit 0 twice" "$($got -join ', '), exit $($codes -join ' then ')"
        } else {
            Ok 15
        }
    }
}

# No XDG_* set: the installer goes to PowerShell's own $HOME joined with
# .local\bin (design U7), as powershell.exe resolves $HOME on this runner.
# The binary it writes there is removed after the case, and so are .local\bin
# and .local if the case created them and they are left empty.
function Case-16 {
    $s = Fresh
    $appdata = Join-Path $s 'appdata'
    $shellHome = (& $powershell -NoProfile -Command '$HOME' | Out-String).Trim()
    $want = Join-Path $shellHome '.local\bin'
    $exe = Join-Path $want 'vinex.exe'
    if (Test-Path -LiteralPath $exe) {
        Fail 16 "no $exe before the install (remove it to run case 16)" 'it exists'
        return
    }
    # Innermost first.
    $created = @($want, (Split-Path -Parent $want)) | Where-Object { -not (Test-Path -LiteralPath $_) }
    try {
        $r = Install $s @{ LOCALAPPDATA = $appdata }
        Show 16 $r
        $to = Installed-To $r
        Say "    powershell.exe's `$HOME: $shellHome"
        if ($r.Code -ne 0) {
            Fail 16 'exit 0' "exit $($r.Code): $($r.Err)"
        } elseif ($null -eq $to -or -not (Same-Dir $to $want)) {
            Fail 16 "stdout line 'installing to $want'" $r.Out
        } elseif (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
            Fail 16 $exe 'no such file'
        } else {
            Ok 16
        }
    } finally {
        Remove-Item -LiteralPath $exe -Force -ErrorAction SilentlyContinue
        foreach ($d in $created) {
            if ((Test-Path -LiteralPath $d) -and -not (Get-ChildItem -LiteralPath $d -Force)) {
                Remove-Item -LiteralPath $d -Force
            }
        }
    }
}

# No archive at the download URL: the install fails on the server's 404,
# naming the URL, downloading into the case's own temporary directory, and
# writes no vinex.exe (there or anywhere else under the case's directory).
function Case-17 {
    $s = Fresh
    $r = Install $s @{
        VINEX_DOWNLOAD_URL = "$Url/empty"
        XDG_BIN_HOME = (Join-Path $s 'bin')
        LOCALAPPDATA = (Join-Path $s 'appdata')
    }
    Show 17 $r
    $missing = "$Url/empty/vinex-$Target.zip"
    $tmp = Join-Path $s 'tmp'
    # "  failed to download <url> to <path>: <the WebClient error>"
    $notFound = @(Lines $r.Out | Where-Object {
        $_ -match '^\s*failed to download (\S+) to (.+): The remote server returned an error: \(404\)' -and
        $Matches[1] -ceq $missing -and $Matches[2].StartsWith("$tmp\", [StringComparison]::OrdinalIgnoreCase)
    })
    $written = @(Get-ChildItem -LiteralPath $s -Recurse -Filter 'vinex.exe' -Name)
    if ($r.Code -eq 0) {
        Fail 17 'a non-zero exit' 'exit 0'
    } elseif ($notFound.Count -ne 1) {
        Fail 17 "the line 'failed to download $missing to $tmp\...: The remote server returned an error: (404) ...'" "$($r.Out)$($r.Err)"
    } elseif ($written.Count -ne 0) {
        Fail 17 'no vinex.exe' ($written -join ' ')
    } else {
        Ok 17
    }
}

# Case 26: the README's one-liner for -Tag, with XDG_BIN_HOME and
# LOCALAPPDATA in a scratch directory, installs a vinex.exe that reports
# -Version and evaluates.
function Case-26 {
    $s = Fresh
    $bin = Join-Path $s 'bin'
    $set = @{ XDG_BIN_HOME = $bin; LOCALAPPDATA = (Join-Path $s 'appdata') }
    if ($GithubBase) { $set['VINEX_INSTALLER_GITHUB_BASE_URL'] = $GithubBase }
    $r = Install $s $set
    Say "# one-liner: irm $script:installerUrl | iex"
    Show 26 $r
    $exe = Join-Path $bin 'vinex.exe'
    if ($r.Code -ne 0) {
        Fail 26 'exit 0' "exit $($r.Code): $($r.Err)"
    } elseif (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        Fail 26 $exe (@(Get-ChildItem -LiteralPath $s -Recurse -Name) -join ' ')
    } else {
        $got = @(& $exe --version)
        $codes = @($LASTEXITCODE)
        $got += @(& $exe eval '1 + 1')
        $codes += $LASTEXITCODE
        $want = @("vinex $Version", '2')
        if (($got -join "`n") -cne ($want -join "`n") -or ($codes -join ',') -ne '0,0') {
            Fail 26 "$($want -join ', '), exit 0 twice" "$($got -join ', '), exit $($codes -join ' then ')"
        } else {
            Ok 26
        }
    }
}

if ($Mode -eq 'release') {
    if (-not $Tag -or -not $Version) { Usage }
    $base = 'https://github.com'
    if ($GithubBase) { $base = $GithubBase }
    $script:installerUrl = "$base/vinexhq/vinex/releases/download/$Tag/vinex-installer.ps1"
    $script:downloadUrl = $null
    $script:scratch = (New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid()))).FullName
    try {
        Run-Case 26 { Case-26 }
    } finally {
        Remove-Item -LiteralPath $script:scratch -Recurse -Force -ErrorAction SilentlyContinue
    }
    if ($script:failed) { exit 1 }
    exit 0
}

if ($Mode -ne 'run' -or -not $Dir -or -not $Url -or -not $Target -or -not $Version) { Usage }
$list = @($Cases -split ',')
foreach ($n in $list) {
    if ($n -notin @('15', '16', '17')) { Usage }
}
if (-not (Test-Path -LiteralPath (Join-Path $Dir 'vinex-installer.ps1') -PathType Leaf)) {
    [Console]::Error.WriteLine("no vinex-installer.ps1 in $Dir")
    exit 2
}

# <served-dir>\empty, served while the cases run (case 17), removed after.
$empty = Join-Path $Dir 'empty'
if (Test-Path -LiteralPath $empty) {
    [Console]::Error.WriteLine("$empty exists (left by an earlier run?)")
    exit 2
}
$null = New-Item -ItemType Directory -Path $empty
$script:scratch = (New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid()))).FullName
try {
    foreach ($n in $list) {
        switch ($n) {
            '15' { Run-Case 15 { Case-15 } }
            '16' { Run-Case 16 { Case-16 } }
            '17' { Run-Case 17 { Case-17 } }
        }
    }
} finally {
    Remove-Item -LiteralPath $script:scratch -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $empty -Recurse -Force -ErrorAction SilentlyContinue
}

if ($script:failed) { exit 1 }
exit 0
