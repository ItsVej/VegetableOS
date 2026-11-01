# Task tokens during panic

Panic revokes broker capabilities durably and freezes workspaces. It deliberately does not execute guest commands to delete `/run/veg-task-token`: a frozen or unresponsive guest cannot acknowledge deletion, and thawing it for cleanup would weaken containment. Any retained guest copy is unusable at the broker. Normal stop/delete removes the guest file where reachable; a later start replaces the capability over the private file channel. Host plaintext delivery records are root-private (0600) and are not credentials for model providers.

The plan wording that panic removes the guest copy should be read as capability revocation; physical deletion during panic is not guaranteed. A live containment run must verify the revoked copy is refused, even when deletion is impossible.
