# Hosted release build follow-up (#VOBP7T5)

Reviewed against master `5df11226` on db-xps-02. The private GHCR pin was set
to the owner-signed beta.7 image, which carries the 3.6.2 template expected by
the source. The repository defaults to read-only job tokens and PR approval
by Actions is disabled.

Independent Claude Opus 5.5 review at high effort found issues with the image
wait, bootstrap, storage, signing handoff, runner disk checks, and template
pin documentation. The follow-up review returned **clean, no blockers** after
those changes. Workflow policy tests and ShellCheck passed. The Rust URL
dependency was updated to the fixed version for RUSTSEC-2026-0592 so the
dependency gate passes.

The hosted runner's peak disk use, elapsed build and upload time, Actions
artifact budget, and GHCR package access for the built-in job token still
require a live run. No release tag was created for this configuration change.

## Ubuntu 26.04 follow-up

Both release workflows use GitHub's Ubuntu 26.04 runner and exact action
version tags. The Rust and JavaScript validators read the same per-job list
of allowed version tags. GitHub issues the only credential used by the jobs,
the built-in job token. Both workflows were disabled in GitHub.

The follow-up review found that GitHub removes the Docker APT source when
building its runner image. The release preflight now restores the official
signed source if the bundled Docker needs an upgrade. The reviewer confirmed
that both pinned packages are available for Ubuntu 26.04. A disposable Ubuntu
26.04 container upgraded the Docker client and engine from 29.4.2 to 29.9.3.
Hosted execution and the package access grant still require confirmation.
