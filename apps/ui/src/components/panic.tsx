import { useId, useRef, useState } from "react";
import { Button } from "./ui/button";

// Native dialog avoids Radix's injected scroll-lock styles under style-src 'self'.
export function Panic({ node, run }: { node?: string; run: () => Promise<unknown> }) {
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const status = useRef<HTMLParagraphElement>(null);
  const title = useId();
  const description = useId();
  const scope = node ? `bed ${node}` : "the entire garden";
  function close() {
    dialog.current?.close();
    trigger.current?.focus();
  }
  return (
    <div>
      <Button ref={trigger} variant="destructive" disabled={busy} onClick={() => dialog.current?.showModal()}>
        Frost {node || "entire garden"}
      </Button>
      <dialog
        ref={dialog}
        role="alertdialog"
        aria-labelledby={title}
        aria-describedby={description}
        onCancel={close}
      >
        <h3 id={title}>Frost {scope}?</h3>
        <p id={description}>
          Frost freezes workspaces, drops egress and revokes tokens. This is a one-way containment action,
          with no automatic rollback. Thaw requires a fresh passkey approval and does not restore revoked
          tokens.
        </p>
        <div className="actions">
          {/* Native dialog focuses the first enabled control on opening. */}
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            onClick={async () => {
              dialog.current?.close();
              setBusy(true);
              status.current?.focus();
              try {
                const result = await run();
                setMessage(`Hub containment report (untrusted): ${JSON.stringify(result)}`);
              } catch (e) {
                setMessage(`Containment may be incomplete. Inspect every bed: ${String(e)}`);
              } finally {
                setBusy(false);
              }
            }}
          >
            Confirm frost
          </Button>
        </div>
      </dialog>
      <p role="status" ref={status} tabIndex={-1}>
        {busy ? "Applying frost…" : message}
      </p>
    </div>
  );
}
