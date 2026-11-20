function Assert-WorkspaceSshPath {
    param([string]$Path, [switch]$Directory)

    $item = Get-Item -LiteralPath $Path -Force
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.PSIsContainer -ne $Directory.IsPresent) {
        throw "Unexpected SSH path type at $Path"
    }
    $acl = Get-Acl -LiteralPath $Path
    $administrativeSids = 'S-1-5-18', 'S-1-5-32-544'
    if ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -notin $administrativeSids) {
        throw "SSH path must be owned by SYSTEM or Administrators at $Path"
    }
    if ($Directory -and -not $acl.AreAccessRulesProtected) {
        throw "SSH directory must have a protected ACL at $Path"
    }
    $read = [Security.AccessControl.FileSystemRights]::ReadAndExecute -bor [Security.AccessControl.FileSystemRights]::Synchronize
    foreach ($rule in $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])) {
        if ($rule.AccessControlType -eq 'Allow' -and $rule.IdentityReference.Value -notin $administrativeSids -and
            ($rule.FileSystemRights -band (-bnot $read))) {
            throw "SSH path grants write access outside SYSTEM and Administrators at $Path"
        }
    }
}
