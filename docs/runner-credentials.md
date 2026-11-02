# Runner registration capability

The host delivers a single-job JIT runner registration config into the guest.
The runner writes `.runner`, `.credentials` and `.credentials_rsaparams`; the job
can read this registration capability until VM destruction destroys its disk.
It cannot authorize host operations. Host GitHub App/PAT credentials stay on
the host. The separate job token is contents-read and PR-comment/review-only,
with no OIDC or persisted Git credentials. Row 17 currently names only that
job token; naming the JIT registration capability needs founder confirmation.
