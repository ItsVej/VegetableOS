import { useRef, useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ApiError, request } from "@/lib/api";
import { Button } from "./ui/button";

export function WorkspaceDelete({
  node,
  name,
  windows = false,
}: {
  node: string;
  name: string;
  windows?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (open) input.current?.focus();
  }, [open]);
  const [failed, setFailed] = useState(false);
  function close() {
    setOpen(false);
    setTyped("");
    opener.current?.focus();
  }
  const client = useQueryClient();
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  async function prepare() {
    if (typed !== name || busy) return;
    setBusy(true);
    setMessage("");
    setFailed(false);
    try {
      await request("POST", `/owner/nodes/${encodeURIComponent(node)}/workspace-delete`, {
        workspace: name,
        ...(windows ? { windows: true } : {}),
      });
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setMessage("Review permanent deletion in Approvals and approve with your passkey.");
      close();
    } catch (error) {
      setFailed(true);
      setMessage(
        error instanceof ApiError && error.status < 500
          ? error.message
          : "Deletion could not be prepared. Check the machine and try again.",
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="workspace-delete">
      <Button
        ref={opener}
        type="button"
        variant="danger"
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
          setTyped("");
        }}
      >
        Delete {name}
      </Button>
      {open && (
        <fieldset className="delete-confirm-box mt-3 p-4 border border-danger/40 bg-danger/5 dark:bg-danger/10 rounded-lg">
          <legend className="font-semibold text-danger">Confirm permanent deletion of {name}</legend>
          <p className="my-2 text-sm text-foreground">
            {windows
              ? "Permanently deletes this Windows VM, its data disk and all snapshots. This cannot be undone."
              : "Permanently deletes this VM, its /workspace disk and all snapshots. This cannot be undone. Restore cannot bring it back. Pushed code, sent messages and spend are not affected."}
          </p>
          <label className="block my-2 text-sm font-medium">
            Type {name} to confirm{" "}
            <input
              ref={input}
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              value={typed}
              disabled={busy}
              onChange={(e) => setTyped(e.target.value)}
              autoComplete="off"
              className="mt-1 block w-full rounded border px-3 py-1.5 bg-background text-foreground"
            />
          </label>
          {typed !== name && typed.toLowerCase() === name.toLowerCase() && (
            <p className="text-danger text-sm font-medium">
              Workspace names are case-sensitive. Type {name} exactly.
            </p>
          )}
          <div className="delete-actions flex flex-wrap gap-3 mt-4">
            <Button
              type="button"
              variant="danger"
              disabled={typed !== name || busy}
              onClick={() => void prepare()}
            >
              {busy ? "Preparing…" : "Prepare permanent deletion"}
            </Button>
            <Button type="button" variant="outline" disabled={busy} onClick={close}>
              Cancel deletion
            </Button>
          </div>
        </fieldset>
      )}
      <p className="empty:m-0 empty:p-0" role="alert">
        {failed ? message : ""}
      </p>
      <p className="empty:m-0 empty:p-0" role="status">
        {!failed && message}
        {!failed && message && (
          <>
            {" "}
            <a href="/approvals">Open Approvals</a>
          </>
        )}
      </p>
    </div>
  );
}
