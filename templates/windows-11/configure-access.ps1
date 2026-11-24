#Requires -RunAsAdministrator
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ipaddress]$GuestAddress,
    [Parameter(Mandatory)][ipaddress]$NodeAddress,
    [Parameter(Mandatory)][ValidatePattern('^[a-z][a-z0-9_-]{0,19}$')][string]$OwnerUser,
    [Parameter(Mandatory)][string]$OwnerPublicKeys,
    # Optional single Ed25519 key the node uses for the Canopy browser shell as `veg`.
    [string]$BrowserPublicKey,
    # Optional directory holding the Ed25519 host key pair the node generated and pinned.
    [string]$HostKeyDirectory
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
. (Join-Path $PSScriptRoot 'ssh-directory.ps1')
foreach ($address in $GuestAddress, $NodeAddress) {
    if ($address.AddressFamily -ne 'InterNetwork' -or [ipaddress]::IsLoopback($address) -or
        $address.Equals([ipaddress]::Any) -or $address.Equals([ipaddress]::Broadcast)) {
        throw 'The reserved guest and node addresses must be non-loopback IPv4 addresses'
    }
}
if ($GuestAddress.Equals($NodeAddress) -or -not (Get-NetIPAddress -IPAddress "$GuestAddress" -ErrorAction SilentlyContinue)) {
    throw 'The guest must already have its reserved workspace address'
}
$owner = Get-LocalUser -Name $OwnerUser
if (-not $owner.Enabled) { throw 'The owner account must be enabled' }
$keys = @(Get-Content -LiteralPath $OwnerPublicKeys | Where-Object { $_.Trim() })
$browserUser = 'veg'
$browserKey = $null
if ($BrowserPublicKey) {
    $lines = @(Get-Content -LiteralPath $BrowserPublicKey | Where-Object { $_.Trim() })
    if ($lines.Count -ne 1 -or $lines[0] -cnotmatch '^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}$') {
        throw 'Expected one browser shell Ed25519 public key without options or comment'
    }
    $browserKey = $lines[0]
    $blob = $browserKey.Split(' ')[1]
    if (@($keys | Where-Object { @($_ -split ' ')[1] -ceq $blob }).Count) {
        throw 'The browser shell key must differ from the owner keys'
    }
    if (-not (Get-LocalUser -Name $browserUser).Enabled) { throw 'The browser shell account must be enabled' }
}
if ((-not $keys.Count -and -not $browserKey) -or
    @($keys -notmatch '^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}(?: [ -~]*)?$').Count) {
    throw 'Expected owner Ed25519 public keys without authorized_keys options'
}
if (Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object Enabled -ne 'True') {
    throw 'All Windows Firewall profiles must be enabled'
}

# Block RDP on the VM adapters. SSH connects to the guest's loopback interface.
$external = @(Get-NetAdapter | Select-Object -ExpandProperty Name)
if (-not $external.Count) { throw 'No VM network adapters to protect' }
foreach ($protocol in 'TCP', 'UDP') {
    $rule = @{
        Name = "VegetableOS-RDP-External-$protocol"
        Direction = 'Inbound'
        Action = 'Block'
        Profile = 'Any'
        Enabled = 'True'
        Protocol = $protocol
        LocalPort = 3389
        InterfaceAlias = $external
    }
    if (Get-NetFirewallRule -Name $rule.Name -ErrorAction SilentlyContinue) {
        Set-NetFirewallRule @rule
    } else {
        New-NetFirewallRule @rule -DisplayName "VegetableOS block external RDP ($protocol)" | Out-Null
    }
}

if (-not (Get-Service sshd -ErrorAction SilentlyContinue)) {
    Add-WindowsCapability -Online -Name 'OpenSSH.Server~~~~0.0.1.0' | Out-Null
}
$sshdCommand = (Get-CimInstance Win32_Service -Filter "Name='sshd'").PathName
$sshd = $sshdCommand.Trim('"')
if (-not (Test-Path -LiteralPath $sshd -PathType Leaf)) { throw 'Cannot find the Windows OpenSSH service executable' }
$sshDir = Join-Path $env:ProgramData 'ssh'
if (-not (Test-Path -LiteralPath $sshDir)) {
    $acl = New-Object Security.AccessControl.DirectorySecurity
    $acl.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;AU)')
    [IO.Directory]::CreateDirectory($sshDir, $acl) | Out-Null
}
Assert-WorkspaceSshPath -Path $sshDir -Directory
if ($HostKeyDirectory) {
    $hostKeyName = 'ssh_host_ed25519_key'
    $hostPublic = @(Get-Content -LiteralPath (Join-Path $HostKeyDirectory "$hostKeyName.pub") | Where-Object { $_.Trim() })
    if ($hostPublic.Count -ne 1 -or $hostPublic[0] -cnotmatch '^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}$') {
        throw 'Expected one Ed25519 host public key without options or comment'
    }
    # sshd runs as SYSTEM and accepts only a private key that SYSTEM and Administrators control.
    $hostAcl = New-Object Security.AccessControl.FileSecurity
    $hostAcl.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)')
    foreach ($file in $hostKeyName, "$hostKeyName.pub") {
        $target = Join-Path $sshDir $file
        if (Test-Path -LiteralPath $target) {
            Assert-WorkspaceSshPath -Path $target
            Remove-Item -LiteralPath $target -Force
        }
        $bytes = [IO.File]::ReadAllBytes((Join-Path $HostKeyDirectory $file))
        $stream = [IO.File]::Create($target, 4096, [IO.FileOptions]::None, $hostAcl)
        try { $stream.Write($bytes, 0, $bytes.Length) } finally { $stream.Dispose() }
    }
}
& (Join-Path (Split-Path $sshd) 'ssh-keygen.exe') -A
if ($LASTEXITCODE -ne 0) { throw 'Cannot provision SSH host keys' }
foreach ($key in Get-ChildItem -LiteralPath $sshDir -Filter 'ssh_host_*_key' -Force) {
    if ($key.PSIsContainer -or ($key.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected Windows OpenSSH host key path'
    }
    # ssh-keygen grants its caller access. sshd runs as SYSTEM and rejects those keys.
    $acl = New-Object Security.AccessControl.FileSecurity
    $acl.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)')
    [IO.File]::SetAccessControl($key.FullName, $acl)
}

$config = Join-Path $sshDir 'sshd_config'
$next = Join-Path $sshDir ([guid]::NewGuid().ToString())
$nextKeys = Join-Path $sshDir ([guid]::NewGuid().ToString())
$keyFile = Join-Path $sshDir 'vegetableos_owner_keys'
$nextBrowser = Join-Path $sshDir ([guid]::NewGuid().ToString())
$browserFile = Join-Path $sshDir 'vegetableos_browser_keys'
$oldConfig = if (Test-Path -LiteralPath $config) {
    Assert-WorkspaceSshPath -Path $config
    [IO.File]::ReadAllBytes($config)
}
$oldKeys = if (Test-Path -LiteralPath $keyFile) {
    Assert-WorkspaceSshPath -Path $keyFile
    [IO.File]::ReadAllBytes($keyFile)
}
$oldBrowser = if (Test-Path -LiteralPath $browserFile) {
    Assert-WorkspaceSshPath -Path $browserFile
    [IO.File]::ReadAllBytes($browserFile)
}
try {
    if ($keys.Count) { $keys | Set-Content -Encoding ASCII -LiteralPath $nextKeys }
    else { [IO.File]::WriteAllText($nextKeys, '') }
    & icacls.exe $nextKeys /setowner '*S-1-5-32-544'
    if ($LASTEXITCODE -ne 0) { throw 'Cannot set the owner SSH key file owner' }
    & icacls.exe $nextKeys /inheritance:r /grant:r '*S-1-5-18:F' '*S-1-5-32-544:F'
    if ($LASTEXITCODE -ne 0) { throw 'Cannot secure the owner SSH key file' }
    $keyPath = $keyFile.Replace('\', '/')
    $allowUsers = @(if ($keys.Count) { $OwnerUser })
    $browserPolicy = ''
    if ($browserKey) {
        # restrict denies forwarding, agent, X11 and user rc; pty allows the terminal.
        "restrict,pty $browserKey" | Set-Content -Encoding ASCII -LiteralPath $nextBrowser
        & icacls.exe $nextBrowser /setowner '*S-1-5-32-544'
        if ($LASTEXITCODE -ne 0) { throw 'Cannot set the browser SSH key file owner' }
        & icacls.exe $nextBrowser /inheritance:r /grant:r '*S-1-5-18:F' '*S-1-5-32-544:F'
        if ($LASTEXITCODE -ne 0) { throw 'Cannot secure the browser SSH key file' }
        if ($allowUsers -notcontains $browserUser) { $allowUsers += $browserUser }
        # Owner keys keep their account. The browser key only ever signs in as veg.
        $browserKeyFiles = @(if ($keys.Count -and $OwnerUser -eq $browserUser) { "`"$keyPath`"" }) +
            "`"$($browserFile.Replace('\', '/'))`""
        $browserPolicy = "`nMatch User $browserUser`n    AuthorizedKeysFile $($browserKeyFiles -join ' ')"
    }
    $sshdConfig = @"
ListenAddress $GuestAddress
AllowUsers $($allowUsers -join ' ')
AuthorizedKeysFile "$keyPath"
AuthenticationMethods publickey
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
AllowTcpForwarding local
PermitOpen 127.0.0.1:3389
AllowAgentForwarding no
GatewayPorts no
PermitTunnel no
X11Forwarding no
Subsystem sftp sftp-server.exe
"@
    $sshdConfig + $browserPolicy | Set-Content -Encoding ASCII -LiteralPath $next
    & $sshd -t -f $next
    if ($LASTEXITCODE -ne 0) { throw 'Invalid Windows OpenSSH configuration' }
    & icacls.exe $next /setowner '*S-1-5-32-544'
    if ($LASTEXITCODE -ne 0) { throw 'Cannot set the SSH configuration file owner' }
    Move-Item -LiteralPath $nextKeys -Destination $keyFile -Force
    if ($browserKey) { Move-Item -LiteralPath $nextBrowser -Destination $browserFile -Force }
    elseif ($null -ne $oldBrowser) { Remove-Item -LiteralPath $browserFile -Force }
    Move-Item -LiteralPath $next -Destination $config -Force

    $rule = @{
        Name = 'VegetableOS-Owner-SSH'
        Direction = 'Inbound'
        Action = 'Allow'
        Profile = 'Any'
        Enabled = 'True'
        Protocol = 'TCP'
        LocalAddress = "$GuestAddress"
        LocalPort = 22
        RemoteAddress = "$NodeAddress"
    }
    if (Get-NetFirewallRule -Name $rule.Name -ErrorAction SilentlyContinue) {
        Set-NetFirewallRule @rule
    } else {
        New-NetFirewallRule @rule -DisplayName 'VegetableOS owner SSH from node' | Out-Null
    }
    Disable-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -ErrorAction SilentlyContinue
    & sc.exe config sshd start= delayed-auto
    if ($LASTEXITCODE -ne 0) { throw 'Cannot configure delayed Windows OpenSSH startup' }
    & sc.exe failure sshd reset= 86400 actions= restart/5000/restart/5000/restart/5000
    if ($LASTEXITCODE -ne 0) { throw 'Cannot configure Windows OpenSSH restart recovery' }
    & sc.exe failureflag sshd 1
    if ($LASTEXITCODE -ne 0) { throw 'Cannot enable Windows OpenSSH restart recovery' }
    Restart-Service sshd
} catch {
    if ($null -ne $oldConfig) { [IO.File]::WriteAllBytes($config, $oldConfig) }
    else { Remove-Item -LiteralPath $config -Force -ErrorAction SilentlyContinue }
    if ($null -ne $oldKeys) { [IO.File]::WriteAllBytes($keyFile, $oldKeys) }
    else { Remove-Item -LiteralPath $keyFile -Force -ErrorAction SilentlyContinue }
    if ($null -ne $oldBrowser) { [IO.File]::WriteAllBytes($browserFile, $oldBrowser) }
    else { Remove-Item -LiteralPath $browserFile -Force -ErrorAction SilentlyContinue }
    if ($null -ne $oldConfig) { Restart-Service sshd -ErrorAction SilentlyContinue }
    throw
} finally {
    Remove-Item -LiteralPath $next, $nextKeys, $nextBrowser -ErrorAction SilentlyContinue
}

$remoteUsers = Get-LocalGroup -SID 'S-1-5-32-555'
if ((Get-LocalGroupMember -SID $remoteUsers.SID).SID.Value -notcontains $owner.SID.Value) {
    Add-LocalGroupMember -SID $remoteUsers.SID -Member $owner
}
$terminal = 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server'
$listener = Join-Path $terminal 'WinStations\RDP-Tcp'
if ((Get-ItemPropertyValue $listener PortNumber) -ne 3389) { throw 'The workspace RDP listener must use port 3389' }
& (Join-Path $PSScriptRoot 'check-access.ps1') -GuestAddress "$GuestAddress" -FirewallOnly
Set-ItemProperty $listener UserAuthentication 1
Set-ItemProperty $terminal fDenyTSConnections 0
Set-Service TermService -StartupType Automatic
Start-Service TermService
& (Join-Path $PSScriptRoot 'check-access.ps1') -GuestAddress "$GuestAddress"
Get-Content -LiteralPath (Join-Path $sshDir 'ssh_host_ed25519_key.pub')
