#Requires -RunAsAdministrator
[CmdletBinding()]
param([string]$AssetsDirectory)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$tools = Get-Content (Join-Path $PSScriptRoot 'tools.json') -Raw | ConvertFrom-Json
$root = Join-Path $env:ProgramFiles 'VegetableOS\Tools'
New-Item -ItemType Directory -Path $root -Force | Out-Null

$paths = foreach ($tool in $tools) {
    $destination = Join-Path $root "$($tool.name)-$($tool.version)"
    $executable = Join-Path (Split-Path (Join-Path $destination $tool.entry)) "$($tool.name).exe"
    if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
        if (Test-Path -LiteralPath $destination) { throw "Incomplete installation at $destination" }
        $stage = Join-Path $root ([guid]::NewGuid().ToString())
        New-Item -ItemType Directory -Path $stage | Out-Null
        try {
            $asset = Split-Path $tool.url -Leaf
            $archive = Join-Path $stage $asset
            if ($AssetsDirectory) {
                Copy-Item -LiteralPath (Join-Path $AssetsDirectory $asset) -Destination $archive
            } else {
                Invoke-WebRequest -UseBasicParsing -Uri $tool.url -OutFile $archive
            }
            if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $tool.sha256) {
                throw "SHA-256 mismatch for $asset"
            }

            $payload = Join-Path $stage 'payload'
            New-Item -ItemType Directory -Path $payload | Out-Null
            & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $payload
            if ($LASTEXITCODE -ne 0) { throw "Could not extract $asset" }

            $entry = Join-Path $payload $tool.entry
            if (-not (Test-Path -LiteralPath $entry -PathType Leaf)) { throw "Missing $($tool.entry) in $asset" }
            $command = "$($tool.name).exe"
            if ((Split-Path $entry -Leaf) -ne $command) {
                Rename-Item -LiteralPath $entry -NewName $command
            }
            Move-Item -LiteralPath $payload -Destination $destination
        } finally {
            Remove-Item -LiteralPath $stage -Recurse -Force
        }
    }
    Split-Path $executable
}
$machinePath = [Environment]::GetEnvironmentVariable('Path', 'Machine')
$updatedPath = (@($paths) + @($machinePath -split ';' | Where-Object { $_ -and $_ -notin $paths })) -join ';'
if ($updatedPath -ne $machinePath) {
    [Environment]::SetEnvironmentVariable('Path', $updatedPath, 'Machine')
}
foreach ($path in $paths) {
    Write-Output "Installed Windows tools from $path"
}
'VEGETABLEOS WINDOWS TOOLS INSTALLED'
