#Requires -RunAsAdministrator
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ipaddress]$GuestAddress,
    [Parameter(Mandatory)][ipaddress]$NodeAddress,
    [Parameter(Mandatory)][ValidatePattern('^[a-z][a-z0-9_-]{0,19}$')][string]$OwnerUser,
    [Parameter(Mandatory)][string]$OwnerPublicKeys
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
if (-not $keys.Count -or @($keys -notmatch '^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}(?: [ -~]*)?$').Count) {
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
$oldConfig = if (Test-Path -LiteralPath $config) {
    Assert-WorkspaceSshPath -Path $config
    [IO.File]::ReadAllBytes($config)
}
$oldKeys = if (Test-Path -LiteralPath $keyFile) {
    Assert-WorkspaceSshPath -Path $keyFile
    [IO.File]::ReadAllBytes($keyFile)
}
try {
    $keys | Set-Content -Encoding ASCII -LiteralPath $nextKeys
    & icacls.exe $nextKeys /setowner '*S-1-5-32-544'
    if ($LASTEXITCODE -ne 0) { throw 'Cannot set the owner SSH key file owner' }
    & icacls.exe $nextKeys /inheritance:r /grant:r '*S-1-5-18:F' '*S-1-5-32-544:F'
    if ($LASTEXITCODE -ne 0) { throw 'Cannot secure the owner SSH key file' }
    $keyPath = $keyFile.Replace('\', '/')
    @"
ListenAddress $GuestAddress
AllowUsers $OwnerUser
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
"@ | Set-Content -Encoding ASCII -LiteralPath $next
    & $sshd -t -f $next
    if ($LASTEXITCODE -ne 0) { throw 'Invalid Windows OpenSSH configuration' }
    & icacls.exe $next /setowner '*S-1-5-32-544'
    if ($LASTEXITCODE -ne 0) { throw 'Cannot set the SSH configuration file owner' }
    Move-Item -LiteralPath $nextKeys -Destination $keyFile -Force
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
    if ($null -ne $oldConfig) { Restart-Service sshd -ErrorAction SilentlyContinue }
    throw
} finally {
    Remove-Item -LiteralPath $next, $nextKeys -ErrorAction SilentlyContinue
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
