# Called by Windows at the first sign-in of the generated local account.
$ErrorActionPreference = 'Stop'
$setup = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'network.json') -Raw | ConvertFrom-Json
$winlogon = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
New-ItemProperty -Path $winlogon -Name AutoLogonCount -PropertyType DWord -Value 0 -Force | Out-Null
Set-ItemProperty -Path $winlogon -Name AutoAdminLogon -Value '0'
Remove-ItemProperty -Path $winlogon -Name DefaultPassword -ErrorAction SilentlyContinue
Remove-ItemProperty -Path 'HKLM:\SYSTEM\Setup' -Name UnattendFile -ErrorAction SilentlyContinue
$cached = Join-Path $env:WINDIR 'Panther\unattend.xml'
if (Test-Path -LiteralPath $cached) { Remove-Item -LiteralPath $cached -Force }

# Incus captures COM1 output. The marker is scoped to this VM's UUID and
# signals that the node may remove the disc carrying its answer file.
$port = [System.IO.Ports.SerialPort]::new('COM1', 115200)
try {
    $port.Open()
    $port.WriteLine('')
    $port.WriteLine("VEGETABLEOS_SETUP_COMPLETE:$($setup.id)")
} finally {
    $port.Dispose()
}
