$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
try {
    New-Item -ItemType Directory -Path (Join-Path $root '.codex') -Force | Out-Null
    $instructions = Join-Path $root '.codex/AGENTS.md'
    [IO.File]::WriteAllText($instructions, "My existing instructions.`n")
    $payload = Join-Path $root 'context.json'
    $context = @{
        agents = 'Keep changes small.'
        skills = @(@{ name = 'demo'; files = @{ 'SKILL.md' = 'Example skill'; 'refs/example.md' = 'Example' } })
    }
    $context | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $payload -Encoding UTF8
    & (Join-Path $PSScriptRoot 'install-context.ps1') -Payload $payload -ProfileDirectory $root
    $data = [IO.File]::ReadAllText($instructions)
    if ($data -notmatch 'Keep changes small' -or $data -notmatch 'My existing instructions') {
        throw 'Managed and existing instructions should both be present.'
    }
    $managed = Join-Path $root '.agents/skills/fleet-demo'
    if ((Get-Content (Join-Path $managed 'refs/example.md') -Raw) -ne 'Example') {
        throw 'Skill references should be installed.'
    }
    $local = Join-Path $root '.agents/skills/fleet-local'
    New-Item -ItemType Directory -Path $local | Out-Null
    $context.agents = 'Updated instructions.'
    $context.skills = @()
    $context | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $payload -Encoding UTF8
    & (Join-Path $PSScriptRoot 'install-context.ps1') -Payload $payload -ProfileDirectory $root
    $data = [IO.File]::ReadAllText($instructions)
    if ($data -notmatch 'Updated instructions' -or $data -notmatch 'My existing instructions' -or $data -match 'Keep changes small') {
        throw 'Updates should replace only the managed block.'
    }
    if ((Test-Path -LiteralPath $managed) -or -not (Test-Path -LiteralPath $local)) {
        throw 'Removal should affect only managed skills.'
    }
    $context.skills = @(@{ name = 'demo'; files = @{ 'SKILL.md' = 'Example'; '../unsafe.md' = 'Unsafe' } })
    $context | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $payload -Encoding UTF8
    $refused = $false
    try { & (Join-Path $PSScriptRoot 'install-context.ps1') -Payload $payload -ProfileDirectory $root }
    catch { $refused = $_.Exception.Message -match 'Unsafe skill path' }
    if (-not $refused) { throw 'Skill file traversal should be refused.' }
    'Windows context checks passed'
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
