function Publish-ToolkitDirectory([string]$Payload, [string]$Destination, [string]$Executable) {
    # Directory.Move cannot nest a second copy under a competing installer.
    try { [IO.Directory]::Move($Payload, $Destination) } catch [IO.IOException] {
        if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { throw }
    }
}

function Get-VendorToolDirectory($Tool) {
    if ($Tool.directoryOverride) {
        $override = [Environment]::GetEnvironmentVariable($Tool.directoryOverride)
        if ($override) { return $override }
    }
    Split-Path ([Environment]::ExpandEnvironmentVariables($Tool.command))
}

function Get-ToolkitCargoBin {
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    Join-Path $cargo 'bin'
}

function Get-ToolkitDirectories([string]$Root, $Tools) {
    foreach ($tool in $Tools) {
        if ($tool.installer) { Get-VendorToolDirectory $tool }
        elseif ($tool.standalone) { Join-Path $Root 'bin' }
        else {
            $destination = Join-Path $Root "$($tool.name)-$($tool.version)"
            Split-Path (Join-Path $destination $tool.entry)
        }
        if ($tool.toolchain) { Get-ToolkitCargoBin }
    }
}

function Set-ToolkitPath([string]$Root, [string]$Scope, [string[]]$Paths, [string[]]$Installed, [switch]$Append) {
    $lock = $null
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while (-not $lock) {
        try { $lock = [IO.File]::Open((Join-Path $Root 'path.lock'), 'OpenOrCreate', 'ReadWrite', 'None') }
        catch [IO.IOException] {
            if ([DateTime]::UtcNow -ge $deadline) { throw }
            Start-Sleep -Milliseconds 100
        }
    }
    try {
        $paths = @($Paths | Select-Object -Unique)
        $prefixes = @($Installed | ForEach-Object { [regex]::Escape((Join-Path $Root "$_-")) })
        $stale = if ($prefixes.Count) { '^(?:' + ($prefixes -join '|') + ')[0-9]' }
        $merge = {
            param($previous)
            $kept = @($previous -split ';' | Where-Object {
                $_ -and $_ -notin $paths -and (-not $stale -or $_ -notmatch $stale)
            })
            if ($Append) { ($kept + $paths) -join ';' }
            else { ($paths + $kept) -join ';' }
        }
        $previous = [Environment]::GetEnvironmentVariable('Path', $Scope)
        $updated = & $merge $previous
        if ($updated -ne $previous) { [Environment]::SetEnvironmentVariable('Path', $updated, $Scope) }
        $env:Path = & $merge $env:Path
    } finally {
        $lock.Dispose()
    }
}

function Move-LegacyToolkitPath {
    $legacyRoot = Join-Path $env:ProgramFiles 'VegetableOS\Tools'
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine') -split ';'
    $legacy = @($machine | Where-Object {
        $_ -ieq $legacyRoot -or $_.StartsWith("$legacyRoot\", [StringComparison]::OrdinalIgnoreCase)
    })
    if (-not $legacy.Count) { return }

    # Keep legacy binaries available until the user toolkit publishes its paths.
    $root = Join-Path $env:LOCALAPPDATA 'VegetableOS\Tools'
    New-Item -ItemType Directory -Path $root -Force | Out-Null
    Set-ToolkitPath $root 'User' $legacy @() -Append
    $kept = @($machine | Where-Object { $_ -notin $legacy }) -join ';'
    [Environment]::SetEnvironmentVariable('Path', $kept, 'Machine')
}
