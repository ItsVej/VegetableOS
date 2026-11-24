#Requires -RunAsAdministrator
$ErrorActionPreference = 'Stop'
$config = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'ssh.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$keys = Join-Path $PSScriptRoot 'owner-keys.txt'
if (-not (Get-Content -LiteralPath $keys -Raw)) { throw 'Configure an Ed25519 owner public key on this node to use Windows SSH.' }
& (Join-Path $PSScriptRoot 'configure-access.ps1') `
    -GuestAddress $config.address -NodeAddress $config.gateway -OwnerUser $env:USERNAME -OwnerPublicKeys $keys
