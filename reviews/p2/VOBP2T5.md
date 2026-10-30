# Review record: #VOBP2T5 (browser, documents, media and local AI tools in the workspace template)

- **Branch:** `vob/p2/t5-browser-docs-media`, stacked on #VOBP2T4 (PR #20). The commit was kept local and amended until
  clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T5; …)` line);
  skills: `code-review`, `security-review`; focus: sandboxing of Chromium, sizes, licences.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench; the round-2 and round-3 launcher fixes by
  the parent (Claude Opus).
- **Decisions for this task:**
  - Chromium keeps its sandbox. Ubuntu's global restriction on unprivileged user namespaces stays on; two AppArmor
    profiles attach to the exact pinned browser binaries.
  - The sandbox is enforced below Playwright, so it holds for any Playwright copy, including a project's own.
  - LibreOffice headless is included because its compressed delta (102.4 MiB) is under the 450 MiB ceiling.
  - As in #VOBP2T4, the template is built on the owner's machines and never distributed as a built image.

## What it does

Template 2.3.0 adds the T5 tier of `plans/agent-toolkit.md`: Playwright 1.60.0 with Chromium 148.0.7778.96 (revision
1223) and its headless shell under a shared `PLAYWRIGHT_BROWSERS_PATH`, Poppler, Pandoc, Tesseract with English data,
OCRmyPDF, libvips, FFmpeg/ffprobe, LibreOffice headless (Writer, Calc, Impress without GUI) and llama.cpp (CPU only, no
models, its packaged service masked). The inventory grows to 93 offline-checked tools and the notices list the new
standalone-tool licences (Ghostscript AGPL; Poppler and Pandoc GPL; FFmpeg GPL/LGPL; libvips LGPL; LibreOffice and
OCRmyPDF MPL; Chromium BSD plus bundled notices).

**Sandbox enforcement.** Root-owned launchers sit at both paths Playwright launches. They strip the switches that disable
sandbox layers or move children into the browser process (`no-sandbox`, `disable-namespace-sandbox`,
`disable-seccomp-filter-sandbox`, `disable-setuid-sandbox`, `disable-gpu-sandbox`, `single-process`, `in-process-gpu`,
`no-zygote`), matched as Chromium parses them on Linux (after trimming ASCII whitespace, with a `--` or `-` prefix and
any `=value`), then exec the unmodified `.real` binaries. Code that runs a
`.real` binary directly with `--no-sandbox` bypasses this; the VM remains the boundary.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T5.round1.opus.txt) | NOT CLEAN (1 medium, 3 low) | Chromium sandboxed only when the template's global Playwright launched it, not a project's own copy; negative control for one engine only; a modified Playwright file without a notice; hard-coded Node path |
| Opus 2 | [`round2`](VOBP2T5.round2.opus.txt) | NOT CLEAN (1 low, 1 nit) | single-dash switches (`-no-sandbox`) passed the launcher filter; this record cited temporary paths |
| Opus 3 | [`round3`](VOBP2T5.round3.opus.txt) | NOT CLEAN (1 low, 2 nits) | whitespace-padded switches (`' --no-sandbox'`) passed the filter; README listed only `--` forms; this record cited a superseded size |
| Opus 4 | [`round4`](VOBP2T5.round4.opus.txt) | **CLEAN REVIEW** | none |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker for all privileged and QEMU work, at `ed1e424`.
`cargo-deny` ran `--offline` against the cached advisory database there. `mise run check` and `mise run deny` also pass on
the workstation with a fresh advisory database, including at the final commit.

- `cargo xtask template` twice with identical `tools.json`, notices and package lists.
- `cargo xtask itest template` passes with the guest offline: 93 tools; Playwright renders a local page with both engines
  from the global package and from an independent project-local `playwright@1.60.0`, with default arguments and with
  every disabling switch; as root, renderers are in extra user and PID namespaces under seccomp, and the browser,
  zygote and renderer run the `.real` paths under the exact AppArmor labels; installed Playwright files match the pinned
  tarballs byte for byte; OCRmyPDF, Pandoc, `vips`, FFmpeg/ffprobe and LibreOffice conversions work; no credentials.
- **Red checks:** running each `.real` binary directly with `--no-sandbox` renders the page and then fails the unchanged
  namespace assertion, for both engines.
- **Round-2 and round-3 fixes (parent):** the launcher filter now also strips single-dash and whitespace-padded
  switches. The template unit tests run the generated launcher; each extended test fails against the previous launcher
  and passes with the fix. The VM suite was not rerun for these filter-only changes.
- **Size:** the review-fix builds at `ed1e424` are 3.632 GiB and 3.503 GiB (+0.947 and +0.818 GiB over #VOBP2T4; fresh
  qcow2 bytes vary) on the same 12 GiB virtual disk. LibreOffice adds 102.4 MiB compressed.

## Final verdict

**CLEAN REVIEW** (Opus round 4).

## Follow-ups

- Chromium debug switches that change how children launch (`--renderer-cmd-prefix`, `--utility-cmd-prefix`,
  `--gpu-launcher`, `--browser-subprocess-path`) are outside the launcher's guarantee; filtering them is a possible later
  hardening task.

- A project pinning a Playwright version other than 1.60.0 finds no browser and cannot download one; it needs a template
  update or an admitted, pinned browser build.
