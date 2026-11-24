[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Payload,
    [string]$ProfileDirectory = $env:USERPROFILE
)

# Run as the signed-in workspace user. Only this profile is modified.
$ErrorActionPreference = 'Stop'
$context = Get-Content -LiteralPath $Payload -Raw -Encoding UTF8 | ConvertFrom-Json
$begin = '<!-- VegetableOS managed instructions begin -->'
$end = '<!-- VegetableOS managed instructions end -->'
$marker = '.vegetableos-managed'

function Assert-PlainItem([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'A reparse point blocks managed context installation.'
    }
}

function Open-ContextDirectory([string]$Base, [string]$Relative) {
    $path = $Base
    foreach ($segment in $Relative.Split('/')) {
        $path = Join-Path $path $segment
        Assert-PlainItem $path
        if (-not (Test-Path -LiteralPath $path -PathType Container)) {
            [IO.Directory]::CreateDirectory($path) | Out-Null
        }
    }
    $path
}

function Remove-ManagedSkill([string]$Path) {
    Assert-PlainItem $Path
    foreach ($child in Get-ChildItem -LiteralPath $Path -Force) {
        Assert-PlainItem $child.FullName
        if ($child.PSIsContainer) { Remove-ManagedSkill $child.FullName }
        else { Remove-Item -LiteralPath $child.FullName -Force }
    }
    Remove-Item -LiteralPath $Path
}

Assert-PlainItem $ProfileDirectory
$agents = [string]$context.agents
if ($agents.Contains($begin) -or $agents.Contains($end)) {
    throw 'Instructions contain a reserved VegetableOS marker.'
}
$skillNames = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($skill in $context.skills) {
    if ($skill.name -notmatch '^[a-zA-Z0-9_-][a-zA-Z0-9_.-]{0,63}$' -or
        $skill.name.EndsWith('.') -or -not $skillNames.Add($skill.name)) {
        throw 'Unsafe or duplicate Windows skill name.'
    }
    $files = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($file in $skill.files.PSObject.Properties) {
        if (-not $files.Add($file.Name)) { throw 'Duplicate Windows skill path.' }
        foreach ($segment in $file.Name.Split('/')) {
            if ($segment -notmatch '^[a-zA-Z0-9_. -]+$' -or $segment -match '^[ .]+$|[ .]$' -or
                $segment -match '^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\.|$)' -or $segment -eq $marker) {
                throw 'Unsafe skill path for Windows.'
            }
        }
    }
}

foreach ($target in '.codex/AGENTS.md', '.claude/CLAUDE.md', '.config/opencode/AGENTS.md', '.pi/agent/AGENTS.md') {
    $separator = $target.LastIndexOf('/')
    $folder = Open-ContextDirectory $ProfileDirectory ($target.Substring(0, $separator))
    $path = Join-Path $folder ($target.Substring($separator + 1))
    Assert-PlainItem $path
    $exists = Test-Path -LiteralPath $path
    $original = if ($exists) { [IO.File]::ReadAllText($path) } else { '' }
    $pattern = '(?ms)^' + [regex]::Escape($begin) + '\r?\n.*?^' + [regex]::Escape($end) + '(?:\r?\n){0,2}'
    $personal = [regex]::Replace($original, $pattern, '')
    if ($personal.Contains($begin) -or $personal.Contains($end)) {
        throw 'Could not identify the managed instructions block.'
    }
    $updated = if ($agents.Trim()) { "$begin`n$agents`n$end`n`n$personal" } else { $personal }
    if ($updated -ne $original) {
        $temp = Join-Path $folder ([guid]::NewGuid().ToString())
        $backup = "$temp.backup"
        try {
            [IO.File]::WriteAllText($temp, $updated)
            if ($exists) { [IO.File]::Replace($temp, $path, $backup) }
            else { [IO.File]::Move($temp, $path) }
        } finally {
            Remove-Item -LiteralPath $temp, $backup -Force -ErrorAction SilentlyContinue
        }
    }
}

# Codex, OpenCode and Pi share the Agent Skills directory. Claude uses its own.
foreach ($target in '.agents/skills', '.claude/skills') {
    $folder = Open-ContextDirectory $ProfileDirectory $target
    foreach ($skill in $context.skills) {
        $path = Join-Path $folder "fleet-$($skill.name)"
        Assert-PlainItem $path
        if ((Test-Path -LiteralPath $path) -and -not (Test-Path -LiteralPath (Join-Path $path $marker) -PathType Leaf)) {
            continue
        }
        $stage = Join-Path $folder ('.vegetableos-' + [guid]::NewGuid().ToString())
        [IO.Directory]::CreateDirectory($stage) | Out-Null
        try {
            foreach ($file in $skill.files.PSObject.Properties) {
                $separator = $file.Name.LastIndexOf('/')
                $destination = $stage
                if ($separator -ge 0) {
                    $destination = Open-ContextDirectory $stage ($file.Name.Substring(0, $separator))
                }
                [IO.File]::WriteAllText((Join-Path $destination ($file.Name.Substring($separator + 1))), [string]$file.Value)
            }
            [IO.File]::WriteAllText((Join-Path $stage $marker), '')
            if (Test-Path -LiteralPath $path) { Remove-ManagedSkill $path }
            [IO.Directory]::Move($stage, $path)
        } finally {
            if (Test-Path -LiteralPath $stage) { Remove-ManagedSkill $stage }
        }
    }
    foreach ($old in Get-ChildItem -LiteralPath $folder -Directory -Filter 'fleet-*') {
        if (-not $skillNames.Contains($old.Name.Substring(6)) -and
            ($old.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0 -and
            (Test-Path -LiteralPath (Join-Path $old.FullName $marker) -PathType Leaf)) {
            Remove-ManagedSkill $old.FullName
        }
    }
}
