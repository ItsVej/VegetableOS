# Contributing to VegetableOS

For a bug report, include the VegetableOS revision or release, the affected
component, steps to reproduce, and the expected and observed behaviour. Remove
credentials, private hostnames and personal information from logs and screenshots
before sharing them.

Use the Rust toolchain and dependencies pinned by the repository. With Rustup,
mise and pnpm available, run:

```sh
mise install
mise run install
mise run check
```

The full gate covers formatting, lint, type checks, tests, builds, dependency
licences and advisories, Markdown links and script tests. For changes to the OS
image or installer, use the [development bench](docs/dev-bench.md). For changes
to guest provisioning, see the [Ubuntu template](templates/ubuntu-26.04/README.md).

Open a focused pull request against `master`. Describe the behaviour that
changed and how you verified it. Keep new dependencies compatible with
[Apache-2.0](LICENSE) and the [dependency policy](deny.toml). The
[agent and contributor guide](AGENTS.md) records the project's architecture
and invariants.
