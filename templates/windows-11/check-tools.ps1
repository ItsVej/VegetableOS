# Run in a new PowerShell as the workspace user after provisioning.
param([switch]$PortableOnly)
$ErrorActionPreference = 'Stop'
$tools = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'tools.json') -Raw | ConvertFrom-Json
$roots = @((Join-Path $env:LOCALAPPDATA 'VegetableOS\Tools'), (Join-Path $env:ProgramFiles 'VegetableOS\Tools'))

function Assert-ToolStarts([string]$Name, [string]$Executable, [string[]]$Arguments) {
    # Some tools print startup messages to stderr. Windows PowerShell 5.1 can
    # turn those into errors when the caller captures output.
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = -1
    & $Executable @Arguments
    if ($global:LASTEXITCODE -ne 0) { throw "$Name did not start" }
}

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
        Assert-ToolStarts $tool.name $exe.Source $arguments
        foreach ($companion in $tool.companions) {
            if (-not (Test-Path -LiteralPath (Join-Path (Split-Path $exe.Source) $companion) -PathType Leaf)) {
                throw "Missing $companion beside $($tool.name)"
            }
        }
    }
    $docker = (Get-Command docker.exe -CommandType Application -TotalCount 1).Source
    foreach ($plugin in 'buildx', 'compose') { Assert-ToolStarts "docker $plugin" $docker @($plugin, 'version') }
    foreach ($command in 'npm.cmd', 'uvx.exe') {
        Assert-ToolStarts $command (Get-Command $command -CommandType Application -TotalCount 1).Source @('--version')
    }
    if (-not $PortableOnly) {
        $rust = $tools | Where-Object name -eq 'rustup-init'
        $rustup = (Get-Command rustup.exe -CommandType Application -TotalCount 1).Source
        foreach ($command in 'rustc', 'cargo', 'cargo-clippy', 'rustfmt', 'rust-analyzer') {
            Assert-ToolStarts $command $rustup @('run', "$($rust.toolchain)-x86_64-pc-windows-msvc", $command, '--version')
        }
    }
} finally {
    Pop-Location
}
'VEGETABLEOS WINDOWS TOOLS READY'
