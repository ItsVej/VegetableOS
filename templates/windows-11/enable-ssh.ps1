#Requires -RunAsAdministrator
[CmdletBinding(DefaultParameterSetName = 'Manual')]
param(
    [Parameter(ParameterSetName = 'Schedule', Mandatory)][switch]$Background,
    # First sign-in passes the setup disc, which holds the host key the node pinned.
    [Parameter(ParameterSetName = 'Schedule')][string]$HostKeyDirectory,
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
    if ($HostKeyDirectory) {
        foreach ($file in 'ssh_host_ed25519_key', 'ssh_host_ed25519_key.pub') {
            $source = Join-Path $HostKeyDirectory $file
            $destination = Join-Path $destinationRoot $file
            if (Test-Path -LiteralPath $destination) { Assert-WorkspaceSshPath -Path $destination }
            $pending = Join-Path $destinationRoot ([guid]::NewGuid().ToString())
            try {
                $bytes = [IO.File]::ReadAllBytes($source)
                $stream = [IO.File]::Create($pending, 4096, [IO.FileOptions]::None, $fileAcl)
                try { $stream.Write($bytes, 0, $bytes.Length) } finally { $stream.Dispose() }
                Move-Item -LiteralPath $pending -Destination $destination -Force
            } finally {
                Remove-Item -LiteralPath $pending -Force -ErrorAction SilentlyContinue
            }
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
if (-not $ScheduledOwner) {
    & (Join-Path $PSScriptRoot 'configure-access.ps1') @access
    return
}
$stamp = Join-Path $PSScriptRoot 'configured'
if (Test-Path -LiteralPath $stamp -PathType Leaf) { return }

$hostKey = Join-Path $PSScriptRoot 'ssh_host_ed25519_key'
if (Test-Path -LiteralPath $hostKey -PathType Leaf) { $access.HostKeyDirectory = $PSScriptRoot }
Start-Transcript -LiteralPath (Join-Path $PSScriptRoot 'setup.log') -Force | Out-Null
try {
    for ($attempt = 1; $attempt -le 4; $attempt++) {
        try {
            & (Join-Path $PSScriptRoot 'configure-access.ps1') @access
            Set-Content -LiteralPath $stamp -Value 'configured' -Encoding ASCII
            # OpenSSH now holds the only copy of the private host key.
            Remove-Item -LiteralPath $hostKey, "$hostKey.pub" -Force -ErrorAction SilentlyContinue
            return
        } catch {
            if ($attempt -eq 4) { throw }
            Write-Warning $_
            Start-Sleep -Seconds 20
        }
    }
} finally {
    Stop-Transcript | Out-Null
}
