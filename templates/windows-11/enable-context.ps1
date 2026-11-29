$ErrorActionPreference = 'Stop'
$root = Join-Path $env:LOCALAPPDATA 'VegetableOS\Context'
New-Item -ItemType Directory -Path $root -Force | Out-Null
foreach ($file in 'install-context.ps1', 'sync-context.ps1') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $root -Force
}
$script = Join-Path $root 'sync-context.ps1'
$powershell = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
$consoleHost = Join-Path $env:WINDIR 'System32\conhost.exe'
$arguments = '--headless "{0}" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "{1}"' -f $powershell, $script
$user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
$action = New-ScheduledTaskAction -Execute $consoleHost -Argument $arguments
$logon = New-ScheduledTaskTrigger -AtLogOn -User $user
$repeat = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 1)
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName 'VegetableOS workspace context' -Principal $principal -Action $action -Trigger $logon, $repeat -Force | Out-Null
& (Join-Path $root 'sync-context.ps1') -InstructionsOnly
Start-ScheduledTask -TaskName 'VegetableOS workspace context' -ErrorAction SilentlyContinue
