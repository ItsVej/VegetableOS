[CmdletBinding()]
param([string]$AssetsDirectory, [switch]$CurrentUser, [switch]$T3Only)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
. (Join-Path $PSScriptRoot 'tool-path.ps1')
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
        if ((Test-Path -LiteralPath $destination) -and -not (Test-Path -LiteralPath $executable -PathType Leaf)) {
            throw "Incomplete installation at $destination"
        }
        $stage = Join-Path $root ([guid]::NewGuid().ToString())
        New-Item -ItemType Directory -Path $stage | Out-Null
        try {
            $asset = [uri]::UnescapeDataString([IO.Path]::GetFileName(([uri]$tool.url).AbsolutePath))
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
            Publish-ToolkitDirectory $payload $destination $executable
        } finally {
            Remove-Item -LiteralPath $stage -Recurse -Force
        }
    }
    $executable
}

function Publish-Executable([string]$Source, [string]$Destination) {
    $changed = -not (Test-Path -LiteralPath $Destination) -or
        (Get-FileHash -LiteralPath $Source).Hash -ne (Get-FileHash -LiteralPath $Destination).Hash
    if (-not $changed) { return }
    New-Item -ItemType Directory -Path (Split-Path $Destination) -Force | Out-Null
    $temporary = "$Destination.$([guid]::NewGuid()).tmp"
    try {
        [IO.File]::Copy($Source, $temporary)
        if ([IO.File]::Exists($Destination)) {
            [IO.File]::Replace($temporary, $Destination, [NullString]::Value)
        } else {
            [IO.File]::Move($temporary, $Destination)
        }
    } finally {
        Remove-Item -LiteralPath $temporary -ErrorAction SilentlyContinue
    }
}

function Install-DockerPlugin($tool, [string]$source) {
    $config = if (-not $CurrentUser) { Join-Path $env:ProgramFiles 'Docker' }
        elseif ($env:DOCKER_CONFIG) { $env:DOCKER_CONFIG }
        else { Join-Path $env:USERPROFILE '.docker' }
    $plugins = Join-Path $config 'cli-plugins'
    $target = Join-Path $plugins "$($tool.name).exe"
    $record = Join-Path $root "$($tool.name).sha256"
    if (Test-Path -LiteralPath $target) {
        $current = (Get-FileHash -LiteralPath $target).Hash
        if ($current -ine $tool.sha256 -and (-not (Test-Path -LiteralPath $record) -or
            $current -ine (Get-Content -LiteralPath $record -Raw))) {
            Write-Warning "Keeping the existing Docker plugin at $target"
            return
        }
    }
    Publish-Executable $source $target
    [IO.File]::WriteAllText($record, $tool.sha256)
}

function Test-VendorTool($tool, [string]$Executable) {
    if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { return $false }
    if ($tool.name -ne 'muse') { return $true }

    # Muse writes its shim before the launcher finishes installing the binary.
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = -1
    & $Executable --version 2>$null | Out-Null
    $global:LASTEXITCODE -eq 0
}

function Install-VendorTool($tool) {
    $executable = [Environment]::ExpandEnvironmentVariables($tool.command)
    $override = $null
    if ($tool.directoryOverride) {
        $override = [Environment]::GetEnvironmentVariable($tool.directoryOverride)
        if ($override) { $executable = Join-Path $override (Split-Path $executable -Leaf) }
    }
    $existing = Get-Command (Split-Path $executable -Leaf) -CommandType Application -TotalCount 1 -ErrorAction SilentlyContinue
    if ($existing -and (Test-VendorTool $tool $existing.Source)) { return (Split-Path $existing.Source) }
    $directory = Split-Path $executable
    if (Test-VendorTool $tool $executable) { return $directory }

    $script = Join-Path $root "$($tool.name)-$([guid]::NewGuid()).ps1"
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $previous = $env:MUSE_NO_MODIFY_PATH
    try {
        # The vendor owns installation and updates inside this workspace account.
        $env:MUSE_NO_MODIFY_PATH = '1'
        Invoke-WebRequest -UseBasicParsing -Uri $tool.installer -OutFile $script -TimeoutSec 90
        if ($tool.name -eq 'grok') {
            # Grok leaves User PATH alone when its install directory is already present.
            if ($override) { $directory = $override }
            Set-ToolkitPath $root $scope @($directory) @()
        }
        $vendorArguments = @()
        if ($tool.name -eq 'agy') { $vendorArguments = @('--skip-path', '--skip-aliases') }
        & $powershell -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $script @vendorArguments | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "Vendor installer failed for $($tool.name)" }
        if (-not (Test-VendorTool $tool $executable)) { throw "Vendor installer did not publish $($tool.name)" }
    } finally {
        $env:MUSE_NO_MODIFY_PATH = $previous
        Remove-Item -LiteralPath $script -ErrorAction SilentlyContinue
    }
    $directory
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
    $installed = @()
    $paths = @(foreach ($tool in $tools | Where-Object { -not $_.installer }) {
        try {
            $exe = Install-Tool $tool
            if ($tool.dockerPlugin) { Install-DockerPlugin $tool $exe }
            $directory = Split-Path $exe
            if ($tool.standalone) {
                $directory = Join-Path $root 'bin'
                Publish-Executable $exe (Join-Path $directory "$($tool.name).exe")
            }
            $directory
            $installed += $tool.name
            if ($tool.toolchain -and $CurrentUser -and -not $AssetsDirectory) {
                Install-RustToolchain $tool $directory
            }
        } catch {
            $failed += $tool.name
            Write-Warning "$($tool.name): $($_.Exception.Message)"
        }
    })
    Set-ToolkitPath $root $scope $paths $installed
    if ($CurrentUser -and -not $AssetsDirectory) {
        $vendorPaths = @(foreach ($tool in $tools | Where-Object { $_.installer }) {
            try { Install-VendorTool $tool } catch {
                $failed += $tool.name
                Write-Warning "$($tool.name): $($_.Exception.Message)"
            }
        })
        Set-ToolkitPath $root $scope ($paths + $vendorPaths) $installed
    }
    if ($failed.Count) { throw "Could not install Windows tools: $($failed -join ', ')" }
} finally {
    $lock.Dispose()
}
'VEGETABLEOS WINDOWS TOOLS INSTALLED'
