$ErrorActionPreference = 'Stop'
$volumes = @(Get-Volume -FileSystemLabel VEGINSTR -ErrorAction SilentlyContinue |
    Where-Object { $_.DriveLetter -and $_.DriveType -eq 'CD-ROM' })
if ($volumes.Count -ne 1) { return }
$drive = '{0}:\' -f $volumes[0].DriveLetter
if (-not (Test-Path -LiteralPath (Join-Path $drive 'install-tools.ps1'))) { return }
$revision = @(foreach ($file in 'tools.json', 'install-tools.ps1', 'tool-path.ps1') {
    (Get-FileHash -LiteralPath (Join-Path $drive $file) -Algorithm SHA256).Hash
}) -join ':'
$saved = Join-Path $PSScriptRoot 'applied-toolkit'
if ((Test-Path -LiteralPath $saved) -and (Get-Content -LiteralPath $saved -Raw) -eq $revision) { return }
& (Join-Path $drive 'install-tools.ps1') -CurrentUser
[IO.File]::WriteAllText($saved, $revision)
