import { useEffect, useRef, useState } from "react";
import { request } from "@/lib/api";
import { Button } from "./ui/button";

type Status = { state: string; url?: string | null; code?: string | null; reason?: string | null };
type Explanation = { title: string; body: string };

const UBUNTU_SELF_SERVE = "If it keeps failing, connect over SSH instead (below) while this is fixed.";
const WINDOWS_SELF_SERVE =
  "If it keeps failing, open the Windows desktop below and check that Windows is signed in.";

/** Turn the node's fixed failure reasons into plain owner guidance. Unknown reasons stay generic. */
export function explainT3Failure(state: string, reason?: string | null, windows = false): Explanation {
  const r = reason ?? "";
  const SELF_SERVE = windows ? WINDOWS_SELF_SERVE : UBUNTU_SELF_SERVE;
  if (r === "Windows SSH is not ready")
    return {
      title: "Windows is still setting up SSH",
      body: "Windows sets up SSH at first sign-in, which can take a few minutes. Try again shortly. If it keeps failing, see Windows SSH recovery in the Terminal tab.",
    };
  if (windows && r.startsWith("T3 up exited"))
    return {
      title: "Signed in, but T3 Connect didn’t start",
      body: "T3 runs in the background as veg, even after a restart with nobody signed in to Windows. Try again. If it keeps failing, open the Windows desktop below and sign in as veg; T3 then runs while that session stays signed in.",
    };
  if (r.includes("T3 Connect machines"))
    return {
      title: "Your T3 account has no free machines",
      body: "T3 Connect allows 3 machines per account, and all 3 are in use. In the T3 app, unlink a machine you no longer use, then try again here.",
    };
  if (r.includes("relay client"))
    return {
      title: "T3 couldn’t download its connection helper",
      body: `The download from GitHub didn’t finish. Check that this computer in your fleet is online, then try again. ${SELF_SERVE}`,
    };
  if (state === "expired" || r.includes("timed out"))
    return {
      title: "Setup took longer than 10 minutes",
      body: "If you didn’t approve the sign-in in T3 yet, try again to get a new code and approve it within 10 minutes. If you did, a download was probably slow; try again.",
    };
  if (r === "workspace must be Running")
    return {
      title: "This workspace is stopped",
      body: "Start this workspace, then try again.",
    };
  if (r === "workspace command rate limit")
    return {
      title: "Too many attempts in a row",
      body: "Wait a minute, then try again.",
    };
  if (r.startsWith("node panic"))
    return {
      title: "This machine is frosted",
      body: "Frost stopped every agent on this machine. Thaw it with your passkey under Settings, then try again.",
    };
  if (r.startsWith("Invalid T3 verification URL") || r.startsWith("Invalid T3 device code"))
    return {
      title: "T3 sent a sign-in link Canopy doesn’t recognise",
      body: `T3 may have changed how it signs in. Connect over SSH instead (below) for now; a VegetableOS update will fix this.`,
    };
  if (r === "T3 Connect must be enabled")
    return {
      title: "T3 Connect is not allowed for this workspace",
      body: "Allow T3 Connect above first, then try again.",
    };
  if (r === "workspace restore pending")
    return {
      title: "This workspace is still being restored",
      body: "Wait until the restore has finished, then try again.",
    };
  if (r.startsWith("T3 setup changed"))
    return { title: "Setup changed while T3 was installing", body: "Nothing is broken. Try again." };
  if (/^T3 (login|login service|output|error output) unavailable(:|$)/.test(r))
    return {
      title: "Canopy lost contact with the sign-in",
      body: "The machine may have restarted. Wait a minute, then try again.",
    };
  if (r.startsWith("T3 runtime download already in progress"))
    return {
      title: "T3 is still downloading",
      body: "Another setup is downloading T3 on this computer. Wait a moment, then try again.",
    };
  if (r.startsWith("T3 runtime"))
    return {
      title: "Canopy couldn’t get T3 ready",
      body: `Getting T3 onto this workspace failed. Check that this computer in your fleet is online, then try again. ${SELF_SERVE}`,
    };
  if (r.startsWith("T3 up exited"))
    return {
      title: "Signed in, but T3 Connect didn’t start",
      body: `Your T3 sign-in worked, but T3 couldn’t open its connection. Try again. ${SELF_SERVE}`,
    };
  if (r.startsWith("T3 login exited"))
    return { title: "T3 sign-in didn’t finish", body: `Try again. ${SELF_SERVE}` };
  return { title: "T3 Connect couldn’t be set up", body: `Try again. ${SELF_SERVE}` };
}

export function T3Login({
  node,
  workspace,
  windows = false,
}: {
  node: string;
  workspace: string;
  windows?: boolean;
}) {
  const [status, setStatus] = useState<Status>({ state: "idle" });
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const revision = useRef(0);
  const waiting = status.state === "waiting" || status.state === "cancelling";
  const [copied, setCopied] = useState(false);
  const endpoint = `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(workspace)}/t3-login`;
  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      const version = revision.current;
      let again = waiting;
      try {
        const result = (await request("GET", endpoint)) as Status;
        if (active && revision.current === version) {
          setStatus(result);
          setNotice("");
        }
        again = result.state === "waiting" || result.state === "cancelling";
      } catch {
        if (active && revision.current === version) {
          setNotice("Status unavailable. Check your connection or sign in to Canopy again.");
          if (!waiting) setStatus({ state: "unavailable" });
        }
      }
      if (active && again) timer = setTimeout(() => void poll(), 1500);
    }
    void poll();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [endpoint, waiting]);
  async function act(cancel = false) {
    revision.current += 1;
    setNotice("");
    setBusy(true);
    setCopied(false);
    try {
      setStatus((await request("POST", `${endpoint}${cancel ? "/cancel" : ""}`)) as Status);
    } catch {
      setNotice(
        "T3 sign-in could not be started or cancelled. It may already be running; check the workspace and try again.",
      );
    } finally {
      setBusy(false);
    }
  }
  const failed = status.state === "failed" || status.state === "expired";
  const problem = failed ? explainT3Failure(status.state, status.reason, windows) : null;
  return (
    <div>
      {problem && (
        <div className="t3-problem" role="alert">
          <strong>{problem.title}</strong>
          <p>{problem.body}</p>
          {status.reason && (
            <details>
              <summary>Details</summary>
              <code>{status.reason}</code>
            </details>
          )}
        </div>
      )}
      <p role="status" aria-live="polite" hidden={failed}>
        {status.state === "connected"
          ? "Signed in. Canopy started T3 Connect in this workspace. The T3 app shows whether it is online now."
          : status.state === "cancelling"
            ? "Cancelling…"
            : failed
              ? ""
              : waiting
                ? status.url && status.code
                  ? "Approve in T3"
                  : "Preparing T3 Connect…"
                : "Sign in with a dedicated T3 account for the fleet. Canopy installs T3 and starts its service. This page cannot see whether an earlier sign-in is still online; check the T3 app, and sign in again to reconnect."}
      </p>
      {notice && <p role="status">{notice}</p>}
      {waiting && status.url && status.code && (
        <div>
          <a className="inline-link" href={status.url} target="_blank" rel="noopener noreferrer">
            Open sign-in page
          </a>
          <p>
            <code>{status.code}</code>{" "}
            <Button
              variant="outline"
              onClick={() => {
                void navigator.clipboard.writeText(status.code ?? "").then(
                  () => setCopied(true),
                  () => setCopied(false),
                );
              }}
            >
              {copied ? "Copied" : "Copy code"}
            </Button>
          </p>
        </div>
      )}
      {waiting ? (
        <Button
          variant="outline"
          disabled={busy || status.state === "cancelling"}
          onClick={() => void act(true)}
        >
          Cancel sign-in
        </Button>
      ) : (
        <Button disabled={busy} onClick={() => void act()}>
          {failed ? "Try again" : status.state === "connected" ? "Sign in again" : "Sign in to T3 Connect"}
        </Button>
      )}
    </div>
  );
}
