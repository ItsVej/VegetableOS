param([switch]$InstructionsOnly)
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

# First sign-in installs the instructions immediately. The scheduled run can
# wait for downloads and retries without holding up the Windows setup disc.
if ($InstructionsOnly -or -not (Test-Path -LiteralPath (Join-Path $drive 'install-tools.ps1'))) { return }
$toolRevision = ((Get-FileHash -LiteralPath (Join-Path $drive 'tools.json') -Algorithm SHA256).Hash,
    (Get-FileHash -LiteralPath (Join-Path $drive 'install-tools.ps1') -Algorithm SHA256).Hash) -join ':'
$savedTools = Join-Path $PSScriptRoot 'applied-toolkit'
if ((Test-Path -LiteralPath $savedTools) -and (Get-Content -LiteralPath $savedTools -Raw) -eq $toolRevision) { return }
& (Join-Path $drive 'install-tools.ps1') -CurrentUser
[IO.File]::WriteAllText($savedTools, $toolRevision)
