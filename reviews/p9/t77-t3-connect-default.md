# #VOBP9T77: T3 Connect by default

Branch: `vob/p9/t77-t3-connect-default`, based on `873c2643`.
Host: `db-xps-02`; worktree: `/home/lode/.t3/worktrees/vegetableos/t3-3b596e86`.

Creation binds the Connect flag and network/provisioning policy into the canonical
passkey operation. Only after consuming it does the node create a stopped VM and
write the root-owned grant. First start installs the network and guest settings.
Existing workspaces retain their state; no data migration. Old pending creation
approvals must be prepared again. The UI defaults on; the API requires an explicit boolean, and false opts out.
Set up leads with T3 Connect and the existing guided owner login, with SSH secondary.
Decision 68 explicitly accepts the decision 58 egress/account risks at creation.

```mermaid
sequenceDiagram
    Owner->>Canopy: Create workspace (Connect checked or unchecked)
    Canopy->>Node: Prepare canonical creation operation
    Node-->>Owner: Flag and policy bound into operation digest
    Owner->>Node: Passkey assertion
    Node->>Node: Verify and consume assertion
    Node->>Node: Create stopped VM
    opt Connect selected
        Node->>Node: Write scoped grant
    end
    Owner->>Canopy: Start and Set up
    Owner->>Workspace: T3 account login and t3 up --connect
```

## Validation

`CARGO_INCREMENTAL=0 mise run install` passed once, followed by
`CARGO_INCREMENTAL=0 mise run check`: PASS (168.40 seconds, final corrected code) on db-xps-02 in the
original worktree. No SUN_LEN failure or short-path copy was needed. The first
gate attempt caught an optional-property type mismatch, fixed before the first passing
run. Round-1 corrections also exposed an unprivileged test-writer fixture issue;
the final gate passes with an injected test writer and unchanged production path checks. Final full log: `/tmp/vob-t77-gate-final.log`. No image builds, remote execution or live
T3 session. Bench verification remains with the parent.

Round 1 (`ac3e5edf`): changes requested (1 Medium, 3 Low). Fixed stale-grant
name reuse before admission, added real grant-write/opt-out/stopped tests, updated
the effects audit and required flag in the API schema and generated client.
Round 2 (`39985ecd5c107ae2c07fb307b9e142000db31e50`): **CLEAN REVIEW**,
no Low-or-higher findings. Final amendment changes only review/plan evidence.
Raw outputs:
`/home/lode/.t3/vob-review-archive/VOBP9T77.opus.txt` and
`/home/lode/.t3/vob-review-archive/VOBP9T77.round2.opus.txt`.
Two nonblocking nits: the hub hides the safe stale-state detail behind its generic
prepare error; the approval UI conservatively warns about Connect for older
operations missing the flag, which the node rejects. No invariant conflicts or
founder questions remain. No pushes, PRs, images or remote jobs were created.

 Runtime orchestration requires the cross-provider T3
`delegate_task` path instead of the standalone Claude CLI. The reviewer reads
`git show HEAD`, repository guidance, the common brief and code-review skill,
and applies Rust/TypeScript/security review without changing repository files.
