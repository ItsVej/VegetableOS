# Run in a new PowerShell as the workspace user after provisioning.
param([switch]$PortableOnly)
$ErrorActionPreference = 'Stop'
$tools = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'tools.json') -Raw | ConvertFrom-Json
$roots = @((Join-Path $env:LOCALAPPDATA 'VegetableOS\Tools'), (Join-Path $env:ProgramFiles 'VegetableOS\Tools'))
Push-Location $env:TEMP
try {
    foreach ($tool in $tools) {
        if ($tool.installer -and $PortableOnly) { continue }
        $command = if ($tool.installer) { Split-Path $tool.command -Leaf } else { "$($tool.name).exe" }
        $exe = Get-Command $command -CommandType Application -TotalCount 1
        Write-Output "$($tool.name) resolves to $($exe.Source)"
        foreach ($root in $roots) {
            if ($tool.installer -or -not $exe.Source.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) { continue }
            $directory = Split-Path (Join-Path (Join-Path $root "$($tool.name)-$($tool.version)") $tool.entry)
            $expected = Join-Path $directory $command
            if ($tool.standalone -and $exe.Source -ieq (Join-Path (Join-Path $root 'bin') $command) -and
                (Test-Path -LiteralPath $expected) -and
                (Get-FileHash -LiteralPath $exe.Source).Hash -eq (Get-FileHash -LiteralPath $expected).Hash) { continue }
            if ($exe.Source -ine $expected) { throw "Older managed $command is on PATH. Update its installation or remove its old PATH entry." }
        }
        $arguments = @(if ($tool.versionArgs) { $tool.versionArgs } else { '--version' })
        & $exe.Source @arguments
        if ($LASTEXITCODE -ne 0) { throw "$($tool.name) did not start" }
        foreach ($companion in $tool.companions) {
            if (-not (Test-Path -LiteralPath (Join-Path (Split-Path $exe.Source) $companion) -PathType Leaf)) {
                throw "Missing $companion beside $($tool.name)"
            }
        }
    }
    foreach ($plugin in 'buildx', 'compose') {
        & (Get-Command docker.exe -CommandType Application -TotalCount 1).Source $plugin version
        if ($LASTEXITCODE -ne 0) { throw "Docker could not load its $plugin plugin" }
    }
    foreach ($command in 'npm.cmd', 'uvx.exe') {
        & (Get-Command $command -CommandType Application -TotalCount 1).Source --version
        if ($LASTEXITCODE -ne 0) { throw "$command did not start" }
    }
    if (-not $PortableOnly) {
        $rust = $tools | Where-Object name -eq 'rustup-init'
        $rustup = (Get-Command rustup.exe -CommandType Application -TotalCount 1).Source
        foreach ($command in 'rustc', 'cargo', 'cargo-clippy', 'rustfmt', 'rust-analyzer') {
            & $rustup run "$($rust.toolchain)-x86_64-pc-windows-msvc" $command --version
            if ($LASTEXITCODE -ne 0) { throw "$command did not start" }
        }
    }
} finally {
    Pop-Location
}
'VEGETABLEOS WINDOWS TOOLS READY'
