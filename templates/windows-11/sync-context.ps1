$ErrorActionPreference = 'Stop'
$volumes = @(Get-Volume -FileSystemLabel VEGINSTR -ErrorAction SilentlyContinue |
    Where-Object { $_.DriveLetter -and $_.DriveType -eq 'CD-ROM' })
if ($volumes.Count -ne 1) { return }
$drive = '{0}:\' -f $volumes[0].DriveLetter
$payload = Join-Path $drive 'context.json'
$revision = (Get-FileHash -LiteralPath $payload -Algorithm SHA256).Hash
$saved = Join-Path $PSScriptRoot 'applied-revision'
if (-not (Test-Path -LiteralPath $saved) -or (Get-Content -LiteralPath $saved -Raw) -ne $revision) {
    & (Join-Path $PSScriptRoot 'install-context.ps1') -Payload $payload
    [IO.File]::WriteAllText($saved, $revision)
}
