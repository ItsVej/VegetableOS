# Something writing inside a Windows workspace. It counts, and tells its serial port what it finds.
param([switch]$Run)
$ErrorActionPreference = 'Stop'
if (-not $Run) {
    # Once, at the first sign-in: from now on it starts with Windows.
    Copy-Item -LiteralPath $PSCommandPath -Destination C:\work.ps1
    & schtasks.exe /Create /SC ONSTART /RU SYSTEM /TN VegDrill /F `
        /TR 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\work.ps1 -Run' | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Task registration failed' }
    Start-ScheduledTask -TaskName VegDrill
    exit
}
$boot = 1 + [int](Get-Content C:\boots.txt -ErrorAction SilentlyContinue)
Set-Content C:\boots.txt $boot
$lines = @(Get-Content C:\work.txt -ErrorAction SilentlyContinue)
$n = $lines.Count
$intact = $true
for ($i = 0; $i -lt $n; $i++) { if ($lines[$i] -ne "$($i + 1)") { $intact = $false } }
# Windows notes every start that follows a cut instead of a shutdown.
$cut = @(Get-WinEvent -FilterHashtable @{ LogName = 'System'; Id = 41 } -ErrorAction SilentlyContinue).Count
$file = [IO.FileStream]::new('C:\work.txt', 'Append', 'Write', 'Read', 4096, 'WriteThrough')
$port = [IO.Ports.SerialPort]::new('COM1', 115200)
$port.Open()
while ($true) {
    $n++
    $bytes = [Text.Encoding]::ASCII.GetBytes("$n`r`n")
    $file.Write($bytes, 0, $bytes.Length)
    $file.Flush($true)
    $port.WriteLine("VEG_DRILL {""boot"":$boot,""lines"":$n,""intact"":$($intact.ToString().ToLower()),""cut"":$cut}")
    Start-Sleep 2
}
