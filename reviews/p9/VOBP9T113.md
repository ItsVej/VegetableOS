# VOBP9T113 — Shared workspace Git SSH identity

PR [#114](https://github.com/ItsVej/VegetableOS/pull/114), verify the created number before merge.
Base is merged T112 `e0b059a436d76a3c2d63f34a1c8fbedc40a7a962`. Founder request: one VegetableOS SSH key to register with Git services,
installed automatically in every workspace. Decision 75 records the explicit
shared guest-credential exception and exact default GitHub route.

One hub-owned Ed25519 key is generated atomically at runtime. Its public half
is exposed on the authenticated owner Settings page. The private half is served
only to an enrolled node whose mTLS identity matches the node route; nodes keep
a root-only offline cache and provision guests using stdin. The typed key pair has
no Debug implementation and zeroizes its own fields on drop; transient serialized
or HTTP-body copies do not have that guarantee. No key is baked into templates,
images or source; owner routes return only the public key. Personal guest keys
and SSH config are preserved.

The guest uses an ordinary OpenSSH IdentityFile. GitHub maps to ssh.github.com
port 443 through the existing CONNECT proxy, with the Ed25519 host key obtained
from GitHub's HTTPS meta endpoint and verified against its published fingerprint.
The exact SSH host is available by default, as requested; no port-22, private-IP,
host-administration or general-internet permission is added. Other Git providers
still require an endpoint permitted by existing network settings.

Key permissions come from the Git service. A read-only deploy key allows cloning;
an account SSH key may also allow pushes. Direct SSH does not use the publisher's
branch approval rules. All guests share the identity and can read its private
half. Restores cannot revoke that key or undo external Git operations.

Tests cover persistent key generation and unsafe files, private-route principal
binding, guest private-file modes and symlink refusal, personal configuration
preservation, default exact-host egress and normal workspace provisioning order.
Evidence is retained on db-xps-02 under `/home/lode/.cache/vob-t113`.

Deployment and real GitHub registration are pending. The owner must add the
public key at the Git service before authenticated cloning can succeed.


Initial independent Opus review (task ending
`d7b264c5-6553-4ded-82c8-7feb906e1daa`, model claude-opus-5-5, high effort,
code-review Standards/Spec criteria and ponytail full) was NOT CLEAN. It found
S1: privileged writes could follow a concurrently swapped guest home directory;
P1: optional SSH setup failure could stop a running VM; and G1: stale generated
OpenAPI failed the gate. All three are fixed before deployment. The real race
regression failed with a private file written into the substituted directory;
descriptor-relative O_NOFOLLOW writes now leave that directory untouched. The
installer looks up ubuntu using pwd and chmods only pinned descriptors. Startup
now warns on SSH failure and continues; cold and running starts are covered.
The failure regression previously attempted token revocation/stopping; it now
passes without doing either. OpenAPI, its 503 response and generated TS types
are refreshed together. Failed check1–check5 logs retain build-context, effects
audit, button-type lint and stale generated-contract failures; final gate pending.

Nonblocking review notes: removed the duplicated decision-75 sentence and
clarified its no-passkey default in invariant 3; kept the standard personal SSH
identity-file defaults alongside the managed identity; documented revocation and
operator rotation; clarified that zeroization covers typed fields rather than
all transient serialization copies; documented reuse of the certificate/path
binding on the private node route. The repository already uses ordinary links
in workspace Settings, so that small navigation-polish suggestion was declined.
A new independent security recheck and final gate are pending.


Final evidence: `mise run check` passed, exit 0 in 120.45 s at source tree
`58b74ad372b83f9f704124265269c8577f4f16d7` (`check-final3.log`), including
329 UI and 115 script tests. The direct guest tests pass 3/3 and guard tests
12/12. The generated API spec and TS contracts were checked separately before
the complete rerun. Earlier logs retain each interrupted or failed run; none
is used as passing evidence. `check6.log` passed before the security fix and is
not the final source gate.

Security recheck invocation: T3 `delegate_task`, title `T113 Opus security
recheck`, role `review`, mode `wait`, target `claudeAgent`, model
`claude-opus-5-5`, options `{effort: "high"}`, code-review Standards and Spec
criteria plus ponytail full. Read-only, no children or remote access. Task ends
`cd8f5397-6229-4094-a664-997b664816ed`; reviewed staged tree
`44d4813522682be352543380d94a8b16db2cdc9a`.

The recheck explicitly confirmed S1 and P1 fixed, with no security/spec blockers.
It remained NOT CLEAN only because G1 had reappeared in push request-schema
construction during the one-line clippy cleanup. Its requested resolution was
to restore the original `schema` reference in `push_paths` and pass the full
gate. That exact one-line restoration (plus formatting) is the entire delta
from the reviewed tree to final source tree above. The checked-in correct push
schemas were preserved. A focused generated-contract test, TS API check and
complete gate all pass after that fix. No SSH or authorization code changed
after the security recheck. This record preserves the conditional nature of
that review rather than claiming an unconditional clean raw output.

Final verdict: **CLEAN REVIEW**, with all Opus findings resolved and its remaining
one-line/gate conditions independently verified by the parent. The matching-node
private-key success path will be exercised by the live authenticated rollout;
negative principal binding is covered by tests. The shared public identity may
be correlated by contacted SSH servers, as expected for a shared key.
