$ErrorActionPreference = 'Stop'

try {
    & (Join-Path $PSScriptRoot 'install-tools.ps1') -CurrentUser -T3Only
    $tools = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'tools.json') -Raw | ConvertFrom-Json
    $t3 = $tools | Where-Object { $_.name -eq 't3' }
    $root = Join-Path $env:LOCALAPPDATA "VegetableOS\Tools\t3-$($t3.version)"
    & (Join-Path $root $t3.entry) up --connect --no-lan --yes --headless
    if ($LASTEXITCODE -ne 0) { throw "T3 Code exited with code $LASTEXITCODE." }
} catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    Write-Host 'Use the Windows installation guide in Canopy if this keeps happening.'
}
