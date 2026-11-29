function Publish-ToolkitDirectory([string]$Payload, [string]$Destination, [string]$Executable) {
    # Directory.Move cannot nest a second copy under a competing installer.
    try { [IO.Directory]::Move($Payload, $Destination) } catch [IO.IOException] {
        if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { throw }
    }
}

function Set-ToolkitPath([string]$Root, [string]$Scope, [string[]]$Paths, [string[]]$Installed) {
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
            ($paths + @($previous -split ';' | Where-Object {
                $_ -and $_ -notin $paths -and (-not $stale -or $_ -notmatch $stale)
            })) -join ';'
        }
        $previous = [Environment]::GetEnvironmentVariable('Path', $Scope)
        $updated = & $merge $previous
        if ($updated -ne $previous) { [Environment]::SetEnvironmentVariable('Path', $updated, $Scope) }
        $env:Path = & $merge $env:Path
    } finally {
        $lock.Dispose()
    }
}
