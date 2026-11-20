# Windows provisioning review

PR [#137](https://github.com/ItsVej/VegetableOS/pull/137) on `t3/windows-11-template-council`. The pre-merge review covered the original Windows change `f987019` and the hardening commit `062a702c5c0fffd79e2e94fcacb2d866e0017a9c`.

The requesting-code-review workflow ran two read-only T3 delegations to Claude Opus 5.5 at high effort. The first reviewed the Windows scripts, firmware, plan, and project constraints. The second compared the hardening commit against the original change and master, focusing on the first review's findings.

| Finding | Resolution |
| --- | --- |
| The SSH config directory could inherit write access for non-administrators. | Create the directory with a protected ACL or reject a weak existing directory. Validate the file ownership and ACLs and stage new config and keys inside the protected directory. |
| SSH could start before the reserved address was ready. | Configure delayed start and service restart recovery. Pinned SSH worked after a cold boot without console sign-in. |
| The manual pilot has a narrower access scope and different updater ownership from managed Ubuntu. | The plan and README record owner-only access, RDP-only SSH forwarding, and the elevated installer for pinned tools. |
| The Windows package manifest omitted licence declarations. | Declare each upstream tool's licence and fetch all packages into the owner's VM. |

On the disposable Windows VM, the ACL smoke check rejected an added non-administrator write grant. Access provisioning and pinned SSH passed. Network Level Authentication through pinned SSH passed again after a cold boot, and the direct guest TCP port was blocked. The host firmware conversion and boot check passed in the cached Fedora image. The local gate passed before the SSH changes. A later gate run hit a transient lock-test failure in unchanged code, and the exact test passed when rerun by itself.

The follow-up review returned **CLEAN REVIEW**.
