$ErrorActionPreference = 'Stop'
$volumes = @(Get-Volume -FileSystemLabel VEGINSTR -ErrorAction SilentlyContinue |
    Where-Object { $_.DriveLetter -and $_.DriveType -eq 'CD-ROM' })
if ($volumes.Count -ne 1) { return }
$payload = '{0}:\context.json' -f $volumes[0].DriveLetter
$revision = (Get-FileHash -LiteralPath $payload -Algorithm SHA256).Hash
$saved = Join-Path $PSScriptRoot 'applied-revision'
if ((Test-Path -LiteralPath $saved) -and (Get-Content -LiteralPath $saved -Raw) -eq $revision) { return }
& (Join-Path $PSScriptRoot 'install-context.ps1') -Payload $payload
[IO.File]::WriteAllText($saved, $revision)
