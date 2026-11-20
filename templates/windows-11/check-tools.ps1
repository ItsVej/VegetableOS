# Run in a new PowerShell as the workspace user after provisioning.
$ErrorActionPreference = 'Stop'
foreach ($tool in 'git', 'codex', 'opencode', 'pi', 't3') {
    $exe = Get-Command "$tool.exe" -CommandType Application
    & $exe.Source --version
    if ($LASTEXITCODE -ne 0) { throw "$tool did not start" }
}
'VEGETABLEOS WINDOWS TOOLS READY'
