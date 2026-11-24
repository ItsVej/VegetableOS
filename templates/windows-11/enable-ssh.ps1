#Requires -RunAsAdministrator
$ErrorActionPreference = 'Stop'
$config = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'ssh.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$keys = Join-Path $PSScriptRoot 'owner-keys.txt'
if (-not (Get-Content -LiteralPath $keys -Raw)) { throw 'No owner SSH public keys are configured on this node.' }
& (Join-Path $PSScriptRoot 'configure-access.ps1') `
    -GuestAddress $config.address -NodeAddress $config.gateway -OwnerUser $env:USERNAME -OwnerPublicKeys $keys
