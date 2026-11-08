# Agent toolkit (founder list, 2026-10-27)

This is the founder's required toolkit for **agent workspaces**. It installs into the Ubuntu 26.04 workspace
**template**, not the host image. The host stays slim, with only the operator kit (decision 32). Each
entry is one of three kinds:

- **install:** preinstalled at a pinned version, recorded in `tools.json`, smoke-tested with `--version`.
- **library:** the preferred project-local dependency. It is listed in the workspace `AGENTS.md`, not
  installed system-wide.
- **conditional:** installed, but `AGENTS.md` keeps the founder's "use when" note.

The template is built in phase 2 tasks #VOBP2T2–#VOBP2T5.

On Ubuntu 26.04 the unprefixed coreutils are uutils (Ubuntu's default, founder decision 2026-10-29), and GNU coreutils is installed as gnu* commands.

**Workspace context.** Every tool runs inside a guest VM and is installed **without credentials**. No model,
GitHub, SSH, cloud or production credential is ever provisioned (invariant 2). The guest reaches only the
broker and the allowlisting egress proxy, never the LAN, other VMs or fleet hosts (invariant 4). Anything
that needs a credential or new network reach goes through the tenant MCP (`request_egress`,
`request_publish`, `ask_owner`). The reasons below describe use inside that envelope.

| Package | Reason | Kind | Template task |
| --- | --- | --- | --- |
| GNU coreutils | Standard file operations, text utilities, checksums, and command timeouts. | install | T2 |
| GNU findutils | Complex file discovery and bounded parallel execution with `xargs`. | install | T2 |
| GNU grep | Compatibility with existing scripts and build systems. | install | T2 |
| GNU sed | Standard stream editing for scripts. | install | T2 |
| GNU awk | Field-oriented text processing without another runtime. | install | T2 |
| Bash | Reliable execution of existing Linux scripts. | install | T2 |
| util-linux | Linux utilities, including file locks and process resource limits. | install | T2 |
| procps-ng | Process and memory inspection with `ps`, `pgrep`, and related commands. | install | T2 |
| file | Identify file formats before processing them. | install | T2 |
| man-db | Local command documentation for agents and operators. | install | T2 |
| CA certificates | Trusted TLS connections for downloads, APIs, and package managers. | install | T2 |
| ripgrep | Default fast text search across repositories. | install | T2 |
| fd | Default fast file and directory discovery. | install | T2 |
| ast-grep | Syntax-aware code search and structural rewriting. | install | T2 |
| jq | Query, construct, and transform JSON. | install | T2 |
| yq (Mike Farah) | Read and update YAML in Ansible and infrastructure configuration. | install | T2 |
| Git | Version control, isolated worktrees, patches, and change inspection. | install | T2 |
| GitHub CLI (`gh`) | Use `git push` and `gh pr create` directly for owner-requested repository work with the authorized GitHub account. `request_publish` is only for the separate host-managed publisher; its pending requests do not block direct GitHub operations. | install | T2 |
| curl | Default HTTP client for APIs and downloads. | install | T2 |
| OpenSSH | Client tooling for repositories and scripts that expect it. No keys are provisioned and no host is directly reachable. | install | T2 |
| rsync | Efficient local copies of repositories, artifacts, and results. | install | T2 |
| SQLite | Embedded application state, task results, and FTS5 text indexes. | install | T2 |
| GNU Make | Run existing repository build and task entrypoints. | install | T2 |
| tar | Package files and artifacts into standard archives. | install | T2 |
| zstd | Default compression for workspace artifacts and caches. | install | T2 |
| gzip | Compatibility with widely distributed compressed files. | install | T2 |
| unzip | Extract ZIP-distributed tools and assets. | install | T2 |
| strace | Investigate failing or hanging Linux commands. | install | T2 |
| systemd | Supervise jobs, collect logs, and apply resource controls. | install | T2 |
| Fish | The founder's interactive shell for attached sessions. | install | T2 |
| Starship | The same prompt as the host's operator kit. | install | T2 |
| Atuin | Searchable local shell history (sync disabled). | install | T2 |
| fzf | Interactive fuzzy selection for operators. | install | T2 |
| zoxide | Fast navigation between frequently used directories. | install | T2 |
| bat | Readable source viewing during human inspection. | install | T2 |
| eza | Readable directory listings during human inspection. | install | T2 |
| tmux | Persistent terminal sessions for remote work. | install | T2 |
| btop | Interactive resource monitor inside the workspace. | install | T2 |
| DuckDB | Default analytical engine for CSV, JSON, and Parquet investigations. | install | T2 |
| hyperfine | Measure command and build performance before adopting optimizations. | install | T2 |
| watchexec | Rerun bounded development commands when files change. | install | T2 |
| uv / uvx | Python environments, dependencies, runtimes, and isolated CLI tools. | install | T3 |
| mise | Project-pinned tool versions and tasks (`mise.toml`). | install | T3 |
| Volta | Projects that pin Node through Volta in `package.json`. | install | T3 |
| Node.js | Runtime for JavaScript and TypeScript tooling. | install | T3 |
| pnpm | Default dependency manager for pnpm-based projects. | install | T3 |
| Bun | Available for projects that explicitly use Bun. | install | T3 |
| Ruff | Python linting and formatting where the project selects it. | install | T3 |
| rustup | Install and select project-required Rust toolchains. | install | T3 |
| Cargo | Rust dependency management, builds, and tests; managed through rustup. | install | T3 |
| Clippy | Rust linting; install as a toolchain component. | install | T3 |
| rustfmt | Rust formatting; install as a toolchain component. | install | T3 |
| rust-analyzer | Language intelligence for Rust development. | install | T3 |
| .NET SDK | Build and test .NET projects. | install | T3 |
| sccache | Cache repeated Rust/native compilations when measurements show value. | conditional | T3 |
| Docker Engine | Container execution inside the VM only. | install | T4 |
| Docker Compose | Run repository-defined development services together. | install | T4 |
| Docker Buildx | Build container images inside the VM. | install | T4 |
| Ansible | Lint and test repository-defined playbooks against local targets only. | install | T4 |
| OpenTofu | Preferred infrastructure-as-code tool for new projects. | install | T4 |
| Terraform | Existing projects that require Terraform. BUSL-1.1: installed as a binary, never linked or redistributed in our source; founder exception under decision 33. | install | T4 |
| kubectl | Kubernetes client for in-VM clusters and manifest work; no kubeconfig is provisioned. | install | T4 |
| Helm | Render charts and manage Kubernetes releases. | install | T4 |
| kubeconform | Validate Kubernetes manifests against selected schemas. | install | T4 |
| Gitleaks | Detect candidate secrets in repositories. | install | T4 |
| Trivy | Scan container images and supported dependencies. | install | T4 |
| SOPS | Add if a project adopts encrypted configuration in Git; no decryption keys are provisioned. | conditional | T4 |
| age | Encryption backend for that optional SOPS workflow. | conditional | T4 |
| Playwright | Default browser automation and browser-testing library. | install | T5 |
| Headless Brave | Sandbox-enforced Chromium engine for global and project-local Playwright, with managed policies disabling optional services and telemetry. | install | T5 |
| Poppler utilities | Extract PDF text and metadata, and render PDF pages. | install | T5 |
| Pandoc | Convert documents between supported formats when needed. | install | T5 |
| Tesseract | OCR engine for scanned documents and images. | install | T5 |
| OCRmyPDF | Add searchable text to scanned PDFs using Tesseract. | install | T5 |
| libvips | Selected image-processing engine and application library. | install | T5 |
| FFmpeg / ffprobe | Transform media and inspect audio/video metadata. | install | T5 |
| LibreOffice headless | Add when office-file rendering or conversion requires it. | conditional | T5 |
| llama.cpp | Local CPU inference inside the workspace when a project needs it. | install | T5 |
| Pydantic | Project-local Python validation for tool inputs and outputs. | library | (AGENTS.md) |
| HTTPX | Project-local Python HTTP client. | library | (AGENTS.md) |
| orjson | Add only for a measured Python JSON serialization bottleneck. | library | (AGENTS.md) |
| Serde | Serialization framework for Rust applications. | library | (AGENTS.md) |
| serde_json | JSON encoding and decoding within the Serde stack. | library | (AGENTS.md) |
| regex | Default regex library for Rust agent tools. | library | (AGENTS.md) |
| ignore | Gitignore-aware repository traversal in Rust tools. | library | (AGENTS.md) |
| reqwest | Default HTTP client library for Rust applications. | library | (AGENTS.md) |
| Tokio | Add when a Rust application needs asynchronous I/O. | library | (AGENTS.md) |
| Rayon | Add when a Rust application benefits from CPU parallelism. | library | (AGENTS.md) |
