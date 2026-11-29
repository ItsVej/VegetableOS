# Run in a new PowerShell as the workspace user after provisioning.
param([switch]$PortableOnly)
$ErrorActionPreference = 'Stop'
$tools = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'tools.json') -Raw | ConvertFrom-Json
Push-Location $env:TEMP
try {
    foreach ($tool in $tools) {
        $exe = Get-Command "$($tool.name).exe" -CommandType Application
        $arguments = if ($tool.versionArgs) { $tool.versionArgs } else { '--version' }
        & $exe.Source @arguments
        if ($LASTEXITCODE -ne 0) { throw "$($tool.name) did not start" }
        foreach ($companion in $tool.companions) {
            if (-not (Test-Path -LiteralPath (Join-Path (Split-Path $exe.Source) $companion) -PathType Leaf)) {
                throw "Missing $companion beside $($tool.name)"
            }
        }
    }
    foreach ($command in 'npm.cmd', 'uvx.exe') {
        & (Get-Command $command -CommandType Application).Source --version
        if ($LASTEXITCODE -ne 0) { throw "$command did not start" }
    }
    if (-not $PortableOnly) {
        $rust = $tools | Where-Object name -eq 'rustup-init'
        $rustup = (Get-Command rustup.exe -CommandType Application).Source
        foreach ($command in 'rustc', 'cargo', 'cargo-clippy', 'rustfmt', 'rust-analyzer') {
            & $rustup run "$($rust.toolchain)-x86_64-pc-windows-msvc" $command --version
            if ($LASTEXITCODE -ne 0) { throw "$command did not start" }
        }
    }
} finally {
    Pop-Location
}
'VEGETABLEOS WINDOWS TOOLS READY'
