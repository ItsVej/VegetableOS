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

# Otherwise Stop puts Windows to sleep on its disk, and it wakes up on a machine that may have been updated.
& "$env:WINDIR\System32\powercfg.exe" /hibernate off

$scheduleSsh = $null
try {
    $context = @(Get-Volume -FileSystemLabel VEGINSTR -ErrorAction SilentlyContinue |
        Where-Object { $_.DriveLetter -and $_.DriveType -eq 'CD-ROM' })
    if ($context.Count -eq 1) {
        $drive = '{0}:\' -f $context[0].DriveLetter
        try {
            & (Join-Path $drive 'enable-context.ps1') -PrepareToolkit
        } catch {
            Write-Warning 'Could not enable instructions and skills. See the Set up tab in Canopy.'
        }
        # Earlier discs carry only owner keys; newer ones add the browser shell key.
        if ((Get-Content -LiteralPath (Join-Path $drive 'owner-keys.txt') -Raw) -or
            (Test-Path -LiteralPath (Join-Path $drive 'browser-key.txt') -PathType Leaf)) {
            $scheduleSsh = Join-Path $drive 'enable-ssh.ps1'
        }
    }
} catch {
    Write-Warning 'Could not read SSH setup files. See Windows SSH recovery in Canopy.'
}

# Schedule SSH before reporting completion: the node then removes this disc,
# which carries the host key it generated and pinned for this workspace.
if ($scheduleSsh) {
    try {
        $hostKeys = @{}
        if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'ssh_host_ed25519_key') -PathType Leaf) {
            $hostKeys.HostKeyDirectory = $PSScriptRoot
        }
        & $scheduleSsh -Background @hostKeys
    } catch {
        Write-Warning 'Could not schedule Windows SSH. See Windows SSH recovery in Canopy.'
    }
}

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
