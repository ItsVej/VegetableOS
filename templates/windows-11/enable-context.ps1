$ErrorActionPreference = 'Stop'
$root = Join-Path $env:LOCALAPPDATA 'VegetableOS\Context'
New-Item -ItemType Directory -Path $root -Force | Out-Null
foreach ($file in 'install-context.ps1', 'sync-context.ps1', 'sync-toolkit.ps1') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $root -Force
}
$script = Join-Path $root 'sync-context.ps1'
$powershell = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
$consoleHost = Join-Path $env:WINDIR 'System32\conhost.exe'
$arguments = '--headless "{0}" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "{1}"' -f $powershell, $script
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$user = $identity.Name
$session = [Security.Principal.WindowsPrincipal]::new($identity)
if ($session.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    # First sign-in is elevated. Let the new user toolkit take precedence on PATH.
    try {
        . (Join-Path $PSScriptRoot 'tool-path.ps1')
        Move-LegacyToolkitPath
    } catch {
        Write-Warning 'Could not move the legacy toolkit PATH. See Install tools in the Windows setup guide.'
    }
}
$action = New-ScheduledTaskAction -Execute $consoleHost -Argument $arguments
$logon = New-ScheduledTaskTrigger -AtLogOn -User $user
$repeat = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 1)
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName 'VegetableOS workspace context' -Principal $principal -Action $action -Trigger $logon, $repeat -Force | Out-Null

# Downloads and vendor installers have their own task so instructions can sync while they run.
$toolkit = Join-Path $root 'sync-toolkit.ps1'
$arguments = '--headless "{0}" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "{1}"' -f $powershell, $toolkit
$action = New-ScheduledTaskAction -Execute $consoleHost -Argument $arguments
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Minutes 30) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'VegetableOS workspace toolkit' -Principal $principal -Action $action -Trigger $logon, $repeat -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName 'VegetableOS workspace toolkit' -ErrorAction SilentlyContinue
& $script
