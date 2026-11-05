import { useEffect, useRef, useState } from "react";
import { request } from "@/lib/api";
import { Button } from "./ui/button";

type Status = { state: string; url?: string | null; code?: string | null };
export function T3Login({ node, workspace }: { node: string; workspace: string }) {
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
  return (
    <div>
      <p role="status" aria-live="polite">
        {status.state === "connected"
          ? "Connected"
          : status.state === "cancelling"
            ? "Cancelling…"
            : failed
              ? "T3 sign-in failed or timed out. Check that the workspace is running and installation access has not expired, then try again."
              : waiting
                ? status.url && status.code
                  ? "Approve in T3"
                  : "Preparing T3 Connect…"
                : "Sign in with a dedicated T3 account for the fleet. Canopy installs T3 and starts its persistent service for you."}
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
          {failed ? "Try again" : status.state === "connected" ? "Reconnect" : "Set up T3 Connect"}
        </Button>
      )}
    </div>
  );
}
