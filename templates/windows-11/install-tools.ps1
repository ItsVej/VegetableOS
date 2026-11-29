[CmdletBinding()]
param([string]$AssetsDirectory, [switch]$CurrentUser, [switch]$T3Only)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$tools = Get-Content (Join-Path $PSScriptRoot 'tools.json') -Raw | ConvertFrom-Json
if ($T3Only) { $tools = $tools | Where-Object { $_.name -in 'git', 't3' } }
if ($CurrentUser) {
    $root = Join-Path $env:LOCALAPPDATA 'VegetableOS\Tools'
    $scope = 'User'
} else {
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Run as administrator for a machine-wide installation.'
    }
    $root = Join-Path $env:ProgramFiles 'VegetableOS\Tools'
    $scope = 'Machine'
}
New-Item -ItemType Directory -Path $root -Force | Out-Null

function Install-Tool($tool) {
    $destination = Join-Path $root "$($tool.name)-$($tool.version)"
    $executable = Join-Path (Split-Path (Join-Path $destination $tool.entry)) "$($tool.name).exe"
    if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
        if (Test-Path -LiteralPath $destination) { throw "Incomplete installation at $destination" }
        $stage = Join-Path $root ([guid]::NewGuid().ToString())
        New-Item -ItemType Directory -Path $stage | Out-Null
        try {
            $asset = [IO.Path]::GetFileName(([uri]$tool.url).AbsolutePath)
            $download = Join-Path $stage $asset
            if ($AssetsDirectory) {
                Copy-Item -LiteralPath (Join-Path $AssetsDirectory $asset) -Destination $download
            } else {
                Invoke-WebRequest -UseBasicParsing -Uri $tool.url -OutFile $download -TimeoutSec 300
            }
            if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ine $tool.sha256) {
                throw "SHA-256 mismatch for $asset"
            }

            $payload = Join-Path $stage 'payload'
            New-Item -ItemType Directory -Path $payload | Out-Null
            if ($asset.EndsWith('.exe', [StringComparison]::OrdinalIgnoreCase)) {
                Move-Item -LiteralPath $download -Destination (Join-Path $payload $tool.entry)
            } else {
                & (Join-Path $env:SystemRoot 'System32\tar.exe') -xf $download -C $payload
                if ($LASTEXITCODE -ne 0) { throw "Could not extract $asset" }
            }

            $entry = Join-Path $payload $tool.entry
            if (-not (Test-Path -LiteralPath $entry -PathType Leaf)) { throw "Missing $($tool.entry) in $asset" }
            $command = "$($tool.name).exe"
            if ((Split-Path $entry -Leaf) -ne $command) {
                Rename-Item -LiteralPath $entry -NewName $command
            }
            foreach ($companion in $tool.companions) {
                if (-not (Test-Path -LiteralPath (Join-Path (Split-Path $entry) $companion) -PathType Leaf)) {
                    throw "Missing $companion in $asset"
                }
            }
            # PowerShell otherwise picks these ahead of npm.cmd and npx.cmd.
            if ($tool.name -eq 'node') {
                foreach ($script in 'npm.ps1', 'npx.ps1') {
                    $wrapper = Join-Path (Split-Path $entry) $script
                    if (Test-Path -LiteralPath $wrapper -PathType Leaf) { Remove-Item -LiteralPath $wrapper }
                }
            }
            Move-Item -LiteralPath $payload -Destination $destination
        } finally {
            Remove-Item -LiteralPath $stage -Recurse -Force
        }
    }
    Split-Path $executable
}

function Install-RustToolchain($tool, [string]$directory) {
    # Rustup's proxies and rustup settings belong to the account using Rust.
    # Windows PowerShell 5.1 can promote native stderr to terminating errors.
    $ErrorActionPreference = 'Continue'
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $bin = Join-Path $cargo 'bin'
    $rustup = Join-Path $bin 'rustup.exe'
    if (-not (Test-Path -LiteralPath $rustup -PathType Leaf)) {
        # Build Tools are a separate Microsoft component. Provisioning Rust is non-interactive.
        $previous = $env:RUSTUP_INIT_SKIP_MSVC_CHECK
        try {
            $env:RUSTUP_INIT_SKIP_MSVC_CHECK = 'yes'
            & (Join-Path $directory 'rustup-init.exe') -y --default-toolchain none --no-modify-path --profile minimal | Out-Null
            if ($LASTEXITCODE -ne 0) { throw 'Could not set up rustup' }
        } finally {
            $env:RUSTUP_INIT_SKIP_MSVC_CHECK = $previous
        }
    }
    $target = "$($tool.toolchain)-x86_64-pc-windows-msvc"
    & $rustup toolchain install $target --profile minimal --no-self-update -c clippy,rustfmt,rust-analyzer | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not install Rust $target" }
    & $rustup default 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) {
        & $rustup default $target | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Could not select Rust $target" }
    }
    $bin
}

# Avoid racing the scheduled installer when the owner runs the same script.
$lock = [IO.File]::Open((Join-Path $root 'install.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
try {
    $failed = @()
    $paths = @(foreach ($tool in $tools) {
        try {
            $directory = Install-Tool $tool
            $directory
            if ($tool.toolchain -and $CurrentUser -and -not $AssetsDirectory) {
                Install-RustToolchain $tool $directory
            }
        } catch {
            $failed += $tool.name
            Write-Warning "$($tool.name): $($_.Exception.Message)"
        }
    })
    $previousPath = [Environment]::GetEnvironmentVariable('Path', $scope)
    $updatedPath = ($paths + @($previousPath -split ';' | Where-Object { $_ -and $_ -notin $paths })) -join ';'
    if ($updatedPath -ne $previousPath) {
        [Environment]::SetEnvironmentVariable('Path', $updatedPath, $scope)
    }
    $env:Path = ($paths + @($env:Path -split ';' | Where-Object { $_ -and $_ -notin $paths })) -join ';'
    if ($failed.Count) { throw "Could not install Windows tools: $($failed -join ', ')" }
} finally {
    $lock.Dispose()
}
'VEGETABLEOS WINDOWS TOOLS INSTALLED'
