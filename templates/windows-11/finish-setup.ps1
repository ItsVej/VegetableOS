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

try {
    $context = @(Get-Volume -FileSystemLabel VEGINSTR -ErrorAction SilentlyContinue |
        Where-Object { $_.DriveLetter -and $_.DriveType -eq 'CD-ROM' })
    if ($context.Count -eq 1) {
        $drive = '{0}:\' -f $context[0].DriveLetter
        try {
            & (Join-Path $drive 'enable-context.ps1')
        } catch {
            Write-Warning 'Could not enable instructions and skills. See the Set up tab in Canopy.'
        }
        # Earlier discs carry only owner keys; newer ones add the browser shell key.
        if ((Get-Content -LiteralPath (Join-Path $drive 'owner-keys.txt') -Raw) -or
            (Test-Path -LiteralPath (Join-Path $drive 'browser-key.txt') -PathType Leaf)) {
            $log = Join-Path $env:LOCALAPPDATA 'VegetableOS'
            New-Item -ItemType Directory -Path $log -Force | Out-Null
            $ssh = Join-Path $drive 'enable-ssh.ps1'
            Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -WindowStyle Hidden `
                -ArgumentList "-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File `"$ssh`"" `
                -RedirectStandardOutput (Join-Path $log 'ssh-setup.log') `
                -RedirectStandardError (Join-Path $log 'ssh-setup-error.log')
        }
    }
} catch {
    Write-Warning 'Could not enable Windows SSH. See the Set up tab in Canopy.'
}

if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'start-t3.ps1')) {
    try {
        $destination = Join-Path $env:ProgramFiles 'VegetableOS\Setup'
        New-Item -ItemType Directory -Path $destination -Force | Out-Null
        foreach ($file in 'start-t3.ps1', 'install-tools.ps1', 'tools.json') {
            Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $destination -Force
        }
        $shell = New-Object -ComObject WScript.Shell
        $desktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
        $shortcut = $shell.CreateShortcut((Join-Path $desktop 'Set up T3 Code.lnk'))
        $shortcut.TargetPath = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
        $launcher = Join-Path $destination 'start-t3.ps1'
        $shortcut.Arguments = "-NoLogo -NoProfile -NoExit -ExecutionPolicy RemoteSigned -File `"$launcher`""
        $shortcut.Save()
    } catch {
        Write-Warning 'Could not add the T3 Code shortcut. Use the Windows installation guide in Canopy.'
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
