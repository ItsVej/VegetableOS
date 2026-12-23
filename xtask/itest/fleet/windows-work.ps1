# Something writing inside a Windows workspace. It counts, and tells its serial port what it finds.
param([switch]$Run)
$ErrorActionPreference = 'Stop'
if (-not $Run) {
    # Once, while Windows sets itself up. A service starts before anyone signs in; this one only
    # starts the work and ends, which is all that Windows lets a script do as a service.
    New-Service -Name VegDrill -StartupType Automatic -BinaryPathName ("$env:WINDIR\System32\cmd.exe /c start /b " +
        'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\work.ps1 -Run') | Out-Null
    exit
}
# Windows needs the serial port to say that its setup is over. Then the machine takes the setup disc away.
do { Start-Sleep 15 } while ([IO.DriveInfo]::GetDrives() | Where-Object { $_.IsReady -and $_.VolumeLabel -eq 'VEGSETUP' })
$file = [IO.FileStream]::new('C:\work.txt', 'Append', 'Write', 'ReadWrite', 4096, 'WriteThrough')
# A stop puts Windows to sleep on its disk unless something keeps it from that, and this may then go on
# where it was. So look at everything each time.
while ($true) {
    $lines = @(Get-Content C:\work.txt)
    $n = $lines.Count
    $intact = $true
    for ($i = 0; $i -lt $n; $i++) { if ($lines[$i] -ne "$($i + 1)") { $intact = $false } }
    # Windows notes every start that follows a cut instead of a shutdown.
    try { $cut = @(Get-WinEvent -FilterHashtable @{ LogName = 'System'; Id = 41 }).Count } catch {
        if ($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*') { Start-Sleep 2; continue }
        $cut = 0
    }
    $boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToString('s')
    $n++
    $bytes = [Text.Encoding]::ASCII.GetBytes("$n`r`n")
    $file.Write($bytes, 0, $bytes.Length)
    $file.Flush($true)
    try {
        $port = [IO.Ports.SerialPort]::new('COM1', 115200)
        $port.Open()
        $port.WriteLine("VEG_DRILL {""boot"":""$boot"",""lines"":$n,""intact"":$($intact.ToString().ToLower()),""cut"":$cut}")
    } catch { } finally { $port.Dispose() }
    Start-Sleep 2
}
