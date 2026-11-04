import { useRef, useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ApiError, request } from "@/lib/api";
export function WorkspaceDelete({ node, name }: { node: string; name: string }) {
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
      await request("POST", `/owner/nodes/${encodeURIComponent(node)}/workspace-delete`, { workspace: name });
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
      <button
        ref={opener}
        type="button"
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
          setTyped("");
        }}
      >
        Delete {name}
      </button>
      {open && (
        <fieldset>
          <legend>Confirm permanent deletion of {name}</legend>
          <p>
            Permanently deletes this VM, its /workspace disk and all snapshots. This cannot be undone. Restore
            cannot bring it back. Pushed code, sent messages and spend are not affected.
          </p>
          <label>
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
            />
          </label>
          {typed !== name && typed.toLowerCase() === name.toLowerCase() && (
            <p>Workspace names are case-sensitive. Type {name} exactly.</p>
          )}
          <button type="button" disabled={typed !== name || busy} onClick={() => void prepare()}>
            Prepare permanent deletion
          </button>
          <button type="button" disabled={busy} onClick={close}>
            Cancel deletion
          </button>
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
