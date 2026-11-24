#Requires -RunAsAdministrator
[CmdletBinding(DefaultParameterSetName = 'Manual')]
param(
    [Parameter(ParameterSetName = 'Schedule', Mandatory)][switch]$Background,
    [Parameter(ParameterSetName = 'Worker', Mandatory)][ValidatePattern('^[a-z][a-z0-9_-]{0,19}$')][string]$ScheduledOwner
)
$ErrorActionPreference = 'Stop'
$config = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'ssh.json') -Raw -Encoding UTF8 | ConvertFrom-Json
if ($Background) {
    $owner = $env:USERNAME.ToLowerInvariant()
    if ($owner -cnotmatch '^[a-z][a-z0-9_-]{0,19}$') { throw 'Invalid Windows SSH owner' }
    $destinationRoot = Join-Path $env:ProgramFiles 'VegetableOS-SSH'
    . (Join-Path $PSScriptRoot 'ssh-directory.ps1')
    if (-not (Test-Path -LiteralPath $destinationRoot)) {
        $acl = New-Object Security.AccessControl.DirectorySecurity
        $acl.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)')
        [IO.Directory]::CreateDirectory($destinationRoot, $acl) | Out-Null
    }
    Assert-WorkspaceSshPath -Path $destinationRoot -Directory
    $fileAcl = New-Object Security.AccessControl.FileSecurity
    $fileAcl.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)')
    foreach ($file in 'enable-ssh.ps1', 'configure-access.ps1', 'check-access.ps1', 'ssh-directory.ps1',
            'ssh.json', 'owner-keys.txt', 'browser-key.txt') {
        $source = Join-Path $PSScriptRoot $file
        $destination = Join-Path $destinationRoot $file
        if (Test-Path -LiteralPath $destination) { Assert-WorkspaceSshPath -Path $destination }
        if (Test-Path -LiteralPath $source -PathType Leaf) {
            $pending = Join-Path $destinationRoot ([guid]::NewGuid().ToString())
            try {
                $bytes = [IO.File]::ReadAllBytes($source)
                $stream = [IO.File]::Create($pending, 4096, [IO.FileOptions]::None, $fileAcl)
                try { $stream.Write($bytes, 0, $bytes.Length) } finally { $stream.Dispose() }
                Move-Item -LiteralPath $pending -Destination $destination -Force
            } finally {
                Remove-Item -LiteralPath $pending -Force -ErrorAction SilentlyContinue
            }
        } elseif ($file -eq 'browser-key.txt') {
            Remove-Item -LiteralPath $destination -Force -ErrorAction SilentlyContinue
        } else {
            throw "Windows SSH setup file missing: $file"
        }
    }
    Remove-Item -LiteralPath (Join-Path $destinationRoot 'configured') -Force -ErrorAction SilentlyContinue
    $script = Join-Path $destinationRoot 'enable-ssh.ps1'
    $action = New-ScheduledTaskAction -Execute (Join-Path $PSHOME 'powershell.exe') -Argument (
        "-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File `"$script`" -ScheduledOwner $owner"
    )
    $settings = New-ScheduledTaskSettingsSet -RestartCount 6 -RestartInterval (New-TimeSpan -Minutes 1) `
        -ExecutionTimeLimit (New-TimeSpan -Minutes 20) -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName 'VegetableOS Windows SSH' -Action $action -Settings $settings `
        -Trigger (New-ScheduledTaskTrigger -AtStartup) -User 'NT AUTHORITY\SYSTEM' -RunLevel Highest -Force |
        Out-Null
    Start-ScheduledTask -TaskName 'VegetableOS Windows SSH'
    return
}
$keys = Join-Path $PSScriptRoot 'owner-keys.txt'
$access = @{
    GuestAddress = $config.address
    NodeAddress = $config.gateway
    OwnerUser = if ($ScheduledOwner) { $ScheduledOwner } else { $env:USERNAME }
    OwnerPublicKeys = $keys
}
# Earlier discs have no browser key. The node's browser shell key signs in only as veg.
$browser = Join-Path $PSScriptRoot 'browser-key.txt'
if (Test-Path -LiteralPath $browser -PathType Leaf) {
    $access.BrowserPublicKey = $browser
} elseif (-not (Get-Content -LiteralPath $keys -Raw)) {
    throw 'Configure an Ed25519 owner public key on this node to use Windows SSH.'
}
$stamp = Join-Path $PSScriptRoot 'configured'
if (-not $ScheduledOwner -or -not (Test-Path -LiteralPath $stamp -PathType Leaf)) {
    & (Join-Path $PSScriptRoot 'configure-access.ps1') @access
    if ($ScheduledOwner) { Set-Content -LiteralPath $stamp -Value 'configured' -Encoding ASCII }
}

if ($config.id -cmatch '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$') {
    $public = Get-Content -LiteralPath (Join-Path $env:ProgramData 'ssh\ssh_host_ed25519_key.pub') -TotalCount 1
    $match = [regex]::Match([string]$public, '^(ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43})(?: [ -~]*)?$')
    if (-not $match.Success) {
        throw 'Invalid Windows SSH host public key'
    }
    $key = $match.Groups[1].Value
    # Send only the public key over this VM's console, outside the guest network.
    $port = [System.IO.Ports.SerialPort]::new('COM1', 115200)
    $port.WriteTimeout = 2000
    try {
        $port.Open()
        $port.WriteLine('')
        $port.WriteLine("VEGETABLEOS_SSH_HOST_KEY:$($config.id):$key")
    } finally {
        $port.Dispose()
    }
}
