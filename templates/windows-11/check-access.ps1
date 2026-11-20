# Run in an elevated PowerShell on a disposable Windows workspace.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$GuestAddress, [switch]$FirewallOnly)
$ErrorActionPreference = 'Stop'

if (Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object Enabled -ne 'True') {
    throw 'All Windows Firewall profiles must be enabled'
}
$adapters = @(Get-NetAdapter | Select-Object -ExpandProperty Name)
foreach ($protocol in 'TCP', 'UDP') {
    $rule = Get-NetFirewallRule -PolicyStore ActiveStore -Name "VegetableOS-RDP-External-$protocol"
    $port = $rule | Get-NetFirewallPortFilter
    $interfaces = $rule | Get-NetFirewallInterfaceFilter
    if ($rule.Enabled -ne 'True' -or $rule.Direction -ne 'Inbound' -or $rule.Action -ne 'Block' -or
        $port.Protocol -ne $protocol -or $port.LocalPort -ne '3389' -or
        (Compare-Object $adapters $interfaces.InterfaceAlias)) {
        throw "Expected an external $protocol RDP block"
    }
}
if ($FirewallOnly) { return }
$rdp = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server'
$listener = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp'
if ($rdp.fDenyTSConnections -ne 0 -or $listener.UserAuthentication -ne 1 -or $listener.PortNumber -ne 3389) {
    throw 'Remote Desktop must be enabled with Network Level Authentication on port 3389'
}
if (-not (Get-NetTCPConnection -State Listen -LocalAddress $GuestAddress -LocalPort 22 -ErrorAction SilentlyContinue)) {
    throw 'OpenSSH is not listening on the reserved workspace address'
}
if (-not (Test-NetConnection 127.0.0.1 -Port 3389 -InformationLevel Quiet)) {
    throw 'The guest loopback RDP listener is unreachable'
}
'VEGETABLEOS WINDOWS ACCESS READY'
