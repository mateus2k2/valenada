# detect-loop.ps1 - run SNANDer -i every second, highlight when the chip is detected.
# Stop with Ctrl+C.
$exe = Join-Path $PSScriptRoot 'SNANDer.exe'
Write-Host "Watching for NAND every 1s - press the socket, watch for GREEN. Ctrl+C to stop." -ForegroundColor Cyan
$n = 0
while ($true) {
    $n++
    $flat = (& $exe -i 2>&1 | Out-String)
    $ts   = (Get-Date).ToString('HH:mm:ss')

    # Is the CH341 itself still on the USB bus?
    if ($flat -notmatch 'Found programmer device') {
        Write-Host "[$ts] #$n  PROGRAMMER NOT FOUND - CH341 dropped off USB (short / power). Unplug & check wiring." -ForegroundColor Red
        Start-Sleep -Seconds 1
        continue
    }

    # Pull the id bytes. mfr_id (NAND path) or 'spi device id' first byte (NOR path).
    $detected = $false
    $idtext   = ''
    if ($flat -match 'mfr_id = 0x([0-9a-fA-F]{2})') {
        $idtext = "mfr_id=0x$($matches[1])"
        if ($matches[1].ToLower() -ne 'ff') { $detected = $true }
    }
    if ($flat -match 'spi device id:\s*([0-9a-fA-F]{2})') {
        if ($matches[1].ToLower() -ne 'ff') { $detected = $true }
    }

    if ($detected) {
        Write-Host ""
        Write-Host "[$ts] #$n  *** CHIP DETECTED! hold still ***" -ForegroundColor Green
        Write-Host $flat -ForegroundColor Green
        [console]::beep(1200,250)
    } else {
        Write-Host "[$ts] #$n  searching... (all 0xFF - no contact yet) $idtext" -ForegroundColor DarkGray
    }
    Start-Sleep -Seconds 1
}
