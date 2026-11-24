#Requires -RunAsAdministrator
$ErrorActionPreference = 'Stop'
$config = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'ssh.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$keys = Join-Path $PSScriptRoot 'owner-keys.txt'
$access = @{
    GuestAddress = $config.address
    NodeAddress = $config.gateway
    OwnerUser = $env:USERNAME
    OwnerPublicKeys = $keys
}
# Earlier discs have no browser key. The node's browser shell key signs in only as veg.
$browser = Join-Path $PSScriptRoot 'browser-key.txt'
if (Test-Path -LiteralPath $browser -PathType Leaf) {
    $access.BrowserPublicKey = $browser
} elseif (-not (Get-Content -LiteralPath $keys -Raw)) {
    throw 'Configure an Ed25519 owner public key on this node to use Windows SSH.'
}
& (Join-Path $PSScriptRoot 'configure-access.ps1') @access
