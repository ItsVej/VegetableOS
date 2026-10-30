<img src="assets/icon.svg" width="64" height="64" alt="VegetableOS">

# VegetableOS

**Give your agents a fleet of computers you own.** VegetableOS is a packaged, headless OS for your own
machines. It runs coding agents, an always-on assistant and your CI in isolated VMs. Agents never hold your
keys, and anything that widens what they may do waits for your passkey.

Status: private beta in development. See:

- [`research/council/beta-conclusion.md`](research/council/beta-conclusion.md): what the beta is
- [`plans/beta-phased-plan.md`](plans/beta-phased-plan.md): how it gets built
- [`AGENTS.md`](AGENTS.md): invariants, layout and workflow
- [Ubuntu 26.04 LTS guest template](templates/ubuntu-26.04/README.md): versioned core CLI image and offline tests

```sh
mise install && mise run install && mise run check
```

Licensed under [Apache-2.0](LICENSE). The repository stays private until beta exit (decision 20).
