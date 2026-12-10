<#
  restore-nand.ps1 - write a full SPI NAND image back with SNANDer + CH341A,
  1 MiB at a time. Every piece is erased, written and read back before moving on.

  Why: a full 256 MB write takes 30+ minutes and one contact glitch ruins it.
  Here a glitch only costs the current piece: the script tells you what to do
  (re-seat the chip or replug the CH341A), waits until the chip answers again
  and redoes that piece.

  For every piece:  read it and compare with the image -> already correct? skip
                    otherwise ERASE -> WRITE -> READ BACK -> must match exactly
  If a pass had to rewrite anything, another pass re-reads the WHOLE chip
  (writing nothing unless something is wrong) to prove every byte matches.
  Only then it says DONE.

  If the CH341A keeps freezing, run an ELEVATED PowerShell ("Run as
  administrator"): the script can then reset the USB device itself after a
  freeze instead of asking you to unplug it by hand every time.

  Run it from the folder with SNANDer.exe, after closing detect-loop / any SNANDer:
    .\restore-nand.ps1                      restore dump1.bin (default)
    .\restore-nand.ps1 -StartMiB 120        continue from 120 MiB after a stop
    .\restore-nand.ps1 -StartMiB 18 -EndMiB 82   only process the 18..82 MiB region
    .\restore-nand.ps1 -VerifyOnly          only read and compare, never writes
    .\restore-nand.ps1 -Image other.bin     write a different full-chip image
    .\restore-nand.ps1 -ChunkKiB 128        even smaller pieces (very flaky link)
    .\restore-nand.ps1 -NoUsbReset          never cycle the USB device myself
  Every SNANDer run is logged to restore-nand.log next to this script.
#>
[CmdletBinding()]
param(
    [string]$Image      = 'dump1.bin',
    [int]   $StartMiB   = 0,
    [int]   $EndMiB     = 0,
    [int]   $ChunkKiB   = 256,
    [switch]$VerifyOnly,
    [switch]$OnePass,
    [int]   $MaxTries   = 6,
    [int]   $MaxRecov   = 8,
    [int]   $MaxPasses  = 3,
    [switch]$NoUsbReset,
    [string]$ExpectChip = 'GD5F2GM7UE',
    [string]$Snander    = ''
)

$ErrorActionPreference = 'Stop'

if (-not ('NandRestoreUtil' -as [type])) {
    Add-Type -TypeDefinition @'
public static class NandRestoreUtil {
    public static bool AllFF(byte[] a) {
        for (int i = 0; i < a.Length; i++) if (a[i] != 0xFF) return false;
        return true;
    }
    public static int DiffCount(byte[] a, byte[] b) {
        if (a == null || b == null || a.Length != b.Length) return -1;
        int n = 0;
        for (int i = 0; i < a.Length; i++) if (a[i] != b[i]) n++;
        return n;
    }
}
'@
}

# ------------------------------------------------------------------ setup
$here = $PSScriptRoot
if (-not $Snander) { $Snander = Join-Path $here 'SNANDer.exe' }
if (-not (Test-Path -LiteralPath $Snander)) { throw "SNANDer.exe not found: $Snander" }
$Snander = (Resolve-Path -LiteralPath $Snander).Path

if (-not (Test-Path -LiteralPath $Image) -and -not [IO.Path]::IsPathRooted($Image)) {
    $alt = Join-Path $here $Image
    if (Test-Path -LiteralPath $alt) { $Image = $alt }
}
if (-not (Test-Path -LiteralPath $Image)) { throw "Image file not found: $Image" }
$Image = (Resolve-Path -LiteralPath $Image).Path

if ($ChunkKiB -lt 128 -or ($ChunkKiB % 128) -ne 0) { throw '-ChunkKiB must be a multiple of 128 (one NAND block is 128 KiB)' }
$CHUNK  = [long]$ChunkKiB * 1KB
$imgLen = (Get-Item -LiteralPath $Image).Length
if (($imgLen % $CHUNK) -ne 0) { throw "Image size ($imgLen bytes) is not a multiple of $ChunkKiB KiB" }
$nChunks    = [long]($imgLen / $CHUNK)
$startChunk = [long][math]::Floor([long]$StartMiB * 1MB / $CHUNK)
if ($startChunk -lt 0 -or $startChunk -ge $nChunks) { throw '-StartMiB is outside the image' }
$endChunk = $nChunks
if ($EndMiB -gt 0) {
    $endChunk = [long][math]::Ceiling([long]$EndMiB * 1MB / $CHUNK)
    if ($endChunk -gt $nChunks) { $endChunk = $nChunks }
    if ($endChunk -le $startChunk) { throw "-EndMiB ($EndMiB) must be greater than -StartMiB ($StartMiB)" }
}

$work = Join-Path $env:TEMP 'nand-restore'
New-Item -ItemType Directory -Force -Path $work | Out-Null
$chunkFile = Join-Path $work 'chunk.bin'
$backFile  = Join-Path $work 'readback.bin'
$log       = Join-Path $here 'restore-nand.log'

# Generous timeouts (seconds) until real speeds are known; after that a run
# that takes 4x longer than the slowest good one is treated as frozen.
$mibPerChunk  = $CHUNK / 1MB
$firstTimeout = @{ Id = 25; Erase = [int](30 + 20 * $mibPerChunk); Write = [int](60 + 180 * $mibPerChunk); Read = [int](45 + 90 * $mibPerChunk) }
$slowest      = @{ Erase = 0.0; Write = 0.0; Read = 0.0 }

$script:ChipLine     = $null   # detection line seen at start, e.g. 'GIGADEVICE GD5F2GM7UE, Flash Size: 256MB, OOB Size: 128B'
$script:LastChipLine = $null
$script:ResumeMiB    = $StartMiB
$script:LastChunkSec = 0
$script:RecovLeft    = 0   # recovery cycles left for the current piece (set per piece)

# Can we power-cycle the CH341A ourselves (needs admin + the device present)?
# Doing it in software is exactly like physically unplugging and replugging.
$script:UsbId    = $null
$script:CanReset = $false
if (-not $NoUsbReset) {
    try {
        $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltinRole]::Administrator)
        $dev = Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue |
               Where-Object { $_.InstanceId -match 'VID_1A86' } | Select-Object -First 1
        if ($dev) { $script:UsbId = $dev.InstanceId }
        $script:CanReset = [bool]($isAdmin -and $script:UsbId -and (Get-Command Disable-PnpDevice -ErrorAction SilentlyContinue))
    } catch { }
}

# ------------------------------------------------------------------ helpers
function Beep([int]$Hz = 1000, [int]$Ms = 200) { try { [console]::Beep($Hz, $Ms) } catch { } }

function Show-Status([string]$Text, [string]$Color = 'Gray') {
    Write-Host -NoNewline ("`r" + $Text.PadRight(79)) -ForegroundColor $Color
}

function Invoke-Snander([string]$ArgLine, [int]$TimeoutSec) {
    # Read stdout/stderr straight off the pipes (drained asynchronously so a big
    # output can't deadlock, and read-to-end so a fast call's output is never
    # lost to a file-flush race). Returns everything the tool printed.
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName               = $Snander
    $psi.Arguments              = $ArgLine
    $psi.WorkingDirectory       = $work
    $psi.UseShellExecute        = $false
    $psi.CreateNoWindow         = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError  = $true
    $proc = [Diagnostics.Process]::Start($psi)
    $soTask = $proc.StandardOutput.ReadToEndAsync()
    $seTask = $proc.StandardError.ReadToEndAsync()
    $timedOut = -not $proc.WaitForExit($TimeoutSec * 1000)
    if ($timedOut) {
        try { $proc.Kill() } catch { }
        try { $null = $proc.WaitForExit(5000) } catch { }
    }
    $sw.Stop()
    $text = ''
    try { $text += $soTask.GetAwaiter().GetResult() } catch { }
    try { $text += $seTask.GetAwaiter().GetResult() } catch { }
    try { $proc.Dispose() } catch { }
    $clean = $text -replace '(Read|Written|Erase) \d{1,2}% \[\d+\] of \[\d+\] bytes *\r', ''
    $note = ''
    if ($timedOut) { $note = ', TIMED OUT - killed' }
    Add-Content -LiteralPath $log -Value ("==== {0}  SNANDer {1}  ({2:N1}s{3})`r`n{4}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $ArgLine, $sw.Elapsed.TotalSeconds, $note, $clean.Trim())
    New-Object psobject -Property @{ Text = $text; TimedOut = $timedOut; Seconds = $sw.Elapsed.TotalSeconds }
}

# ''          = fine
# USB / HANG / NOCHIP / WRONGID = connection trouble: fix contact or replug, then redo
# ECC / FLASHFAIL / BAD / INCOMPLETE = it ran, but the result can't be trusted
# FATAL:...   = SNANDer did something other than asked -> stop everything
function Get-Problem($R, [string]$Op = '', [long]$Addr = 0, [long]$Len = 0) {
    $t = $R.Text
    if ($R.TimedOut) { return 'HANG' }
    if ($t -notmatch 'Found programmer device' -or
        $t -match 'LIBUSB_|Programmer device not found|Failed to (write|read|submit|claim|alloc)|Could not (configure|enable|disable)') { return 'USB' }
    $m = [regex]::Match($t, 'Detected SPI NAND Flash: *([^\r\n]+)')
    if (-not $m.Success) { return 'NOCHIP' }
    $script:LastChipLine = $m.Groups[1].Value.Trim()
    if ($ExpectChip -and $script:LastChipLine -notmatch [regex]::Escape($ExpectChip)) { return 'WRONGID' }
    if ($script:ChipLine -and $script:LastChipLine -ne $script:ChipLine) { return 'WRONGID' }
    if ($t -match 'Disable Flash ECC') { return 'FATAL:SNANDer says the chip ECC is disabled (the dump was read with ECC on)' }
    if ($Op) {
        if ($t -match 'Set full erase chip') { return 'FATAL:SNANDer started a FULL CHIP erase instead of one piece' }
        $m = [regex]::Match($t, "$Op addr = 0x([0-9A-Fa-f]+), len = 0x([0-9A-Fa-f]+)")
        if (-not $m.Success) { return 'INCOMPLETE' }
        $a2 = [Convert]::ToInt64($m.Groups[1].Value, 16)
        $l2 = [Convert]::ToInt64($m.Groups[2].Value, 16)
        if ($a2 -ne $Addr -or $l2 -ne $Len) {
            return ('FATAL:SNANDer used address 0x{0:X} length 0x{1:X} instead of 0x{2:X} / 0x{3:X}' -f $a2, $l2, $Addr, $Len)
        }
    }
    if ($t -match 'Program Fail|erase block fail|Erase Fail') { return 'FLASHFAIL' }
    if ($t -match 'ECC cannot') { return 'ECC' }
    if ($t -match 'Status: BAD') { return 'BAD' }
    if ($Op -and $t -notmatch 'Status: OK|100% \[') { return 'INCOMPLETE' }
    return ''
}

function Get-ProblemText([string]$P) {
    switch ($P) {
        'USB'        { return 'CH341A not responding -> UNPLUG it from USB, wait 3 s, plug it back in' }
        'HANG'       { return 'SNANDer froze and was stopped -> unplug the CH341A, wait 3 s, plug it back in' }
        'NOCHIP'     { return 'no contact with the chip (reads all 0xFF) -> re-seat / press the chip' }
        'WRONGID'    { return 'chip ID read wrong (partial contact) -> re-seat / press the chip' }
        'ECC'        { return 'uncorrectable ECC errors' }
        'FLASHFAIL'  { return 'chip reported an erase/program failure' }
        'BAD'        { return 'SNANDer reported Status: BAD' }
        'INCOMPLETE' { return 'SNANDer did not finish' }
    }
    return $P
}

function Get-ProblemShort([string]$P) {
    switch ($P) {
        'USB'     { return 'CH341A not responding - unplug/replug it' }
        'HANG'    { return 'CH341A not responding - unplug/replug it' }
        'NOCHIP'  { return 'no chip contact - re-seat/press it' }
        'WRONGID' { return 'bad chip ID - re-seat/press it' }
    }
    return $P
}

# Power-cycle the CH341A in software (disable then re-enable the USB device).
# Same effect as unplugging and replugging. Needs admin; returns $false if it
# can't, so the caller falls back to asking the user to replug by hand.
function Reset-Usb {
    if (-not $script:CanReset) { return $false }
    try {
        Disable-PnpDevice -InstanceId $script:UsbId -Confirm:$false -ErrorAction Stop
        Start-Sleep -Milliseconds 900
        Enable-PnpDevice  -InstanceId $script:UsbId -Confirm:$false -ErrorAction Stop
        Start-Sleep -Milliseconds 1600
        Add-Content -LiteralPath $log -Value ("==== {0}  USB reset (disable/enable {1})" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $script:UsbId)
        return $true
    } catch {
        $script:CanReset = $false   # lost the right to do it; don't try again
        return $false
    }
}

# Called on any connection problem. If we can reset the USB device ourselves we
# do that (hands-free); otherwise we tell the user what to do. Either way we then
# poll until the chip is detected twice in a row. 'contact' problems (NOCHIP /
# WRONGID) are about the chip in the socket, not the USB link, so a USB reset
# won't help those - we just wait for the user to press/re-seat the chip.
function Wait-Chip([string]$Why) {
    Write-Host ''
    $usbLevel = ($Why -eq 'USB' -or $Why -eq 'HANG')
    if ($usbLevel -and (Reset-Usb)) {
        Write-Host '  >> CH341A stopped responding - reset it over USB myself, reconnecting...' -ForegroundColor Yellow
    } else {
        $color = 'Yellow'; if ($usbLevel) { $color = 'Red' }
        Write-Host ('  >> ' + (Get-ProblemText $Why)) -ForegroundColor $color
        Beep 600 400
    }
    $good = 0
    $n = 0
    while ($good -lt 2) {
        Start-Sleep -Milliseconds 700
        $n++
        $r = Invoke-Snander '-i' $firstTimeout.Id
        $p = Get-Problem $r
        if ($p -like 'FATAL:*') { throw $p.Substring(6) }
        if ($p) {
            $good = 0
            Show-Status ('     waiting ({0}): {1}' -f $n, (Get-ProblemShort $p)) 'DarkGray'
            # a wedged link sometimes needs a second cycle to come back
            if ($usbLevel -and $script:CanReset -and ($n % 8) -eq 0) { [void](Reset-Usb) }
        } else {
            $good++
        }
    }
    Write-Host ''
    Write-Host '  >> chip answers again - HOLD STILL, continuing' -ForegroundColor Green
    Beep 1400 150
}

# One erase / write / read of one piece. A connection problem is recovered here
# (reset / replug, then redo), drawing on the current piece's shared recovery
# budget ($script:RecovLeft). When that budget is spent the problem code is
# returned instead, so the caller stops with a clear message rather than looping
# forever on a spot that never answers. Returns '' on success, 'REDO' when a
# write was interrupted (the piece must be erased again before retrying), or a
# problem code.
function Invoke-Op([string]$Op, [long]$Addr, [long]$Len) {
    while ($true) {
        if ($Op -eq 'Erase') {
            $argLine = "-e -a $Addr -l $Len"
        } elseif ($Op -eq 'Write') {
            $argLine = "-a $Addr -l $Len -w `"$chunkFile`""
        } else {
            Remove-Item -LiteralPath $backFile -Force -ErrorAction SilentlyContinue
            $argLine = "-a $Addr -l $Len -r `"$backFile`""
        }
        $timeout = $firstTimeout[$Op]
        if ($slowest[$Op] -gt 0) { $timeout = [int][math]::Min($timeout, [math]::Max(30, 4 * $slowest[$Op] + 15)) }
        $r = Invoke-Snander $argLine $timeout
        $p = Get-Problem $r $Op $Addr $Len
        if ($p -like 'FATAL:*') { throw $p.Substring(6) }
        if ($p -eq 'USB' -or $p -eq 'HANG' -or $p -eq 'NOCHIP' -or $p -eq 'WRONGID') {
            if ($script:RecovLeft -le 0) { return $p }   # piece's recovery budget spent; caller decides
            $script:RecovLeft--
            Wait-Chip $p
            if ($Op -eq 'Write') { return 'REDO' }
            continue
        }
        if (-not $p -and $Op -eq 'Read') {
            if (-not (Test-Path -LiteralPath $backFile) -or (Get-Item -LiteralPath $backFile).Length -ne $Len) { $p = 'INCOMPLETE' }
        }
        if (-not $p -and $r.Seconds -gt $slowest[$Op]) { $slowest[$Op] = $r.Seconds }
        return $p
    }
}

# Reads the piece and compares it with the image: '' = identical, else the reason.
# A handful of wrong bytes is usually a misread over a shaky contact (SPI has no
# checksum), so in that case it reads once more before calling it different.
function Test-Chunk([long]$Addr, [byte[]]$Want) {
    $d = 0
    for ($attempt = 1; $attempt -le 2; $attempt++) {
        $p = Invoke-Op 'Read' $Addr ([long]$Want.Length)
        if ($p) { return (Get-ProblemText $p) }
        $d = [NandRestoreUtil]::DiffCount($Want, [IO.File]::ReadAllBytes($backFile))
        if ($d -eq 0) { return '' }
        if ($d -gt 1024) { break }
    }
    return "$d bytes differ"
}

# Returns 'same' (already correct), 'fixed' (rewritten and verified)
# or 'diff: <reason>' (only with -VerifyOnly).
function Restore-Chunk([long]$Addr, [byte[]]$Want, [string]$Pos) {
    $len = [long]$Want.Length
    $script:RecovLeft = $MaxRecov   # one shared recovery budget for this whole piece
    $why = Test-Chunk $Addr $Want
    if (-not $why) { return 'same' }
    if ($VerifyOnly) { return "diff: $why" }

    $isFF = [NandRestoreUtil]::AllFF($Want)
    if (-not $isFF) { [IO.File]::WriteAllBytes($chunkFile, $Want) }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $tries = 0
    while ($true) {
        if ($tries -ge $MaxTries -or $script:RecovLeft -le 0) {
            if ($script:RecovLeft -le 0) {
                $msg = ('The piece at {0} could not be restored: the CH341A kept dropping out ({1} recovery cycles used). ' +
                        'That is a USB/power/contact problem, not the flash itself. Steady the link - short cable straight ' +
                        'into a rear USB port, no hub; clamp/press the chip - then run again with -StartMiB {2}. ' +
                        'An Administrator PowerShell lets the script reset the CH341A by itself between tries.') -f $Pos.Trim(), $MaxRecov, $script:ResumeMiB
            } else {
                $msg = ('The piece at {0} still will not verify after {1} tries even though the chip answers (last problem: {2}). ' +
                        'Run again with -StartMiB {3}; if it always fails at the same place, keep restore-nand.log.') -f $Pos.Trim(), $tries, $why, $script:ResumeMiB
            }
            throw $msg
        }
        Show-Status ('  {0}  {1} -> erasing' -f $Pos, $why) 'Yellow'
        $p = Invoke-Op 'Erase' $Addr $len
        if ($p) { $tries++; $why = 'erase: ' + (Get-ProblemText $p); continue }
        if (-not $isFF) {
            Show-Status ('  {0}  {1} -> writing' -f $Pos, $why) 'Yellow'
            $p = Invoke-Op 'Write' $Addr $len
            if ($p -eq 'REDO') { continue }
            if ($p) { $tries++; $why = 'write: ' + (Get-ProblemText $p); continue }
        }
        Show-Status ('  {0}  {1} -> reading back' -f $Pos, $why) 'Yellow'
        $check = Test-Chunk $Addr $Want
        if (-not $check) { $script:LastChunkSec = $sw.Elapsed.TotalSeconds; return 'fixed' }
        $why = 'read back: ' + $check
        $tries++
    }
}

# ------------------------------------------------------------------ main
$fs = $null
$finished = $false
try {
    Write-Host ''
    Write-Host 'restore-nand: SPI NAND restore in small verified pieces' -ForegroundColor Cyan
    Write-Host ('  image : {0}  ({1} MiB)' -f $Image, ($imgLen / 1MB))
    if ($VerifyOnly) { Write-Host '  mode  : VERIFY ONLY - nothing will be written' -ForegroundColor Yellow }
    else             { Write-Host ('  mode  : {0} KiB pieces, erase + write + read back for every piece that differs' -f $ChunkKiB) }
    Write-Host ('  log   : {0}' -f $log)

    $exeName = [IO.Path]::GetFileNameWithoutExtension($Snander)
    if (Get-Process -Name $exeName -ErrorAction SilentlyContinue) {
        throw 'Another SNANDer is running right now (detect-loop.ps1?). Close it first - two programs cannot share the CH341A.'
    }
    Add-Content -LiteralPath $log -Value ("`r`n######## {0}  restore-nand.ps1  image={1}  start={2} MiB  chunk={3} KiB  verifyOnly={4}" -f (Get-Date), $Image, $StartMiB, $ChunkKiB, [bool]$VerifyOnly)

    Show-Status '  looking for the chip...'
    $r = Invoke-Snander '-i' $firstTimeout.Id
    $p = Get-Problem $r
    if ($p -like 'FATAL:*') { throw $p.Substring(6) }
    if ($p) { Wait-Chip $p }
    $script:ChipLine = $script:LastChipLine
    Show-Status ('  chip  : {0}' -f $script:ChipLine) 'Green'
    Write-Host ''
    $m = [regex]::Match($script:ChipLine, 'Flash Size: *(\d+) *MB')
    if (-not $m.Success) { throw "Could not read the flash size from: $($script:ChipLine)" }
    if ([long]$m.Groups[1].Value * 1MB -ne $imgLen) {
        throw "The chip is $($m.Groups[1].Value) MB but the image is $($imgLen / 1MB) MiB - wrong file?"
    }

    $fs = [IO.File]::OpenRead($Image)
    $allGood = $false
    $pass = 0
    $nFixed = 0
    $diffs = New-Object System.Collections.Generic.List[string]
    while ($true) {
        $pass++
        $from = [long]0
        if ($pass -eq 1) { $from = $startChunk }
        $what = 'restore'
        if ($VerifyOnly) { $what = 'verify only' }
        elseif ($pass -gt 1) { if ($EndMiB -gt 0) { $what = 'final check of the region' } else { $what = 'final check of the whole chip' } }
        Write-Host ''
        Write-Host ('=== pass {0}: {1}, from {2} MiB to {3} MiB' -f $pass, $what, ($from * $CHUNK / 1MB), ($endChunk * $CHUNK / 1MB)) -ForegroundColor Cyan
        $passSw = [Diagnostics.Stopwatch]::StartNew()
        $nSame = 0
        $nFixed = 0
        $diffs.Clear()
        for ($c = $from; $c -lt $endChunk; $c++) {
            $addr = [long]$c * $CHUNK
            $script:ResumeMiB = [long][math]::Floor($addr / 1MB)
            $want = New-Object 'byte[]' ([int]$CHUNK)
            $fs.Position = $addr
            $got = 0
            while ($got -lt $CHUNK) {
                $k = $fs.Read($want, [int]$got, [int]($CHUNK - $got))
                if ($k -le 0) { throw 'Unexpected end of the image file' }
                $got += $k
            }
            $pos = '{0,6:N1} MiB' -f ($addr / 1MB)
            $eta = ''
            if ($c -gt $from) { $eta = ', ~{0:N0} min left' -f ($passSw.Elapsed.TotalMinutes / ($c - $from) * ($endChunk - $c)) }
            Show-Status ('  {0}  checking ({1} of {2}{3})' -f $pos, ($c - $from + 1), ($endChunk - $from), $eta)
            $res = Restore-Chunk $addr $want $pos
            if ($res -eq 'same') {
                $nSame++
            } elseif ($res -eq 'fixed') {
                $nFixed++
                Show-Status ('  {0}  0x{1:X8}  was wrong -> erased, written, read back OK ({2:N0} s)' -f $pos, $addr, $script:LastChunkSec) 'Green'
                Write-Host ''
            } else {
                $diffs.Add($pos.Trim())
                Show-Status ('  {0}  0x{1:X8}  DIFFERENT - {2}' -f $pos, $addr, $res.Substring(6)) 'Yellow'
                Write-Host ''
            }
        }
        $script:ResumeMiB = [long]($imgLen / 1MB)
        Show-Status ('  pass {0} finished in {1:hh\:mm\:ss}: {2} MiB already correct, {3} MiB rewritten, {4} MiB different' -f $pass, $passSw.Elapsed, ($nSame * $mibPerChunk), ($nFixed * $mibPerChunk), ($diffs.Count * $mibPerChunk)) 'Cyan'
        Write-Host ''
        if ($VerifyOnly) { if ($from -eq 0 -and $diffs.Count -eq 0) { $allGood = $true }; break }
        if ($from -eq 0 -and $nFixed -eq 0) { $allGood = $true; break }
        if ($OnePass -or $pass -ge $MaxPasses) { break }
    }
    $finished = $true

    Write-Host ''
    $name = Split-Path -Leaf $Image
    if ($allGood) {
        $scope = if ($EndMiB -gt 0) { "0..$EndMiB MiB" } else { 'the whole chip' }
        Write-Host ('DONE: {0} was read back and matches {1} byte for byte.' -f $scope, $name) -ForegroundColor Green
        Beep 1200 150; Beep 1600 300
    } elseif ($VerifyOnly) {
        if ($diffs.Count -gt 0) {
            Write-Host ('{0} MiB of the chip differs from {1}: {2}' -f ($diffs.Count * $mibPerChunk), $name, ($diffs -join ', ')) -ForegroundColor Yellow
        } else {
            Write-Host ('Everything from {0} MiB on matches {1} (start at 0 to check the whole chip).' -f $StartMiB, $name) -ForegroundColor Green
        }
    } elseif ($OnePass) {
        Write-Host 'Pass finished (-OnePass). Every rewritten piece was read back OK, but the whole chip was not re-checked.' -ForegroundColor Yellow
    } else {
        Write-Host ('NOT confirmed yet: pass {0} still had to rewrite {1} MiB. The contact is unreliable - make it steadier and run the script again.' -f $pass, ($nFixed * $mibPerChunk)) -ForegroundColor Yellow
        Beep 500 600
    }
} finally {
    if ($fs) { $fs.Dispose() }
    if (-not $finished) {
        Write-Host ''
        Write-Host ('Stopped at {0} MiB.' -f $script:ResumeMiB) -ForegroundColor Yellow
        Write-Host '  If SNANDer was running when it stopped (Ctrl+C), unplug and replug the CH341A first.'
        $hint = '.\restore-nand.ps1 -StartMiB {0}' -f $script:ResumeMiB
        if ($EndMiB -gt 0) { $hint += ' -EndMiB {0}' -f $EndMiB }
        if ($PSBoundParameters.ContainsKey('Image')) { $hint += (' -Image "{0}"' -f $Image) }
        if ($VerifyOnly) { $hint += ' -VerifyOnly' }
        Write-Host ('  To continue:  ' + $hint)
    }
}
