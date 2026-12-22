import { useId, useRef, useState } from "react";
import { Button } from "./ui/button";

// Native dialog avoids Radix's injected scroll-lock styles under style-src 'self'.
export function Panic({
  node,
  run,
  compact = false,
  machineName,
  onSettled,
}: {
  node?: string;
  run: () => Promise<unknown>;
  compact?: boolean;
  machineName?: string;
  onSettled?: () => void;
}) {
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const status = useRef<HTMLParagraphElement>(null);
  const title = useId();
  const description = useId();
  const scope = node ? `machine ${machineName || node}` : "everything";
  function close() {
    dialog.current?.close();
    trigger.current?.focus();
  }
  return (
    <div>
      <Button
        // The icon alone needs a name; the full button is named by the words it shows.
        aria-label={compact ? "Frost everything" : undefined}
        className={compact ? "panic-icon" : "panic-entry"}
        ref={trigger}
        variant="destructive"
        disabled={busy}
        onClick={() => dialog.current?.showModal()}
      >
        <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 2v20M3.34 7l17.32 10M3.34 17 20.66 7M9 4l3 3 3-3M9 20l3-3 3 3" />
        </svg>
        {!compact && (
          <span>
            Frost {machineName || node || "everything"}{" "}
            <small>
              {node ? `Stops every agent on ${machineName || node}` : "Stops every agent at once"}
            </small>
          </span>
        )}
      </Button>
      <dialog
        ref={dialog}
        role="alertdialog"
        onKeyDown={(event) => {
          if (event.key !== "Tab") return;
          const controls = Array.from(
            event.currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)"),
          );
          const first = controls[0];
          const last = controls.at(-1);
          if (event.shiftKey && document.activeElement === first) {
            event.preventDefault();
            last?.focus();
          } else if (!event.shiftKey && document.activeElement === last) {
            event.preventDefault();
            first?.focus();
          }
        }}
        aria-labelledby={title}
        aria-describedby={description}
        onCancel={close}
      >
        <div className="panic-hero">
          <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 2v20M3.34 7l17.32 10M3.34 17 20.66 7M9 4l3 3 3-3M9 20l3-3 3 3" />
          </svg>
        </div>
        <h3 id={title}>Frost {scope}?</h3>
        <p id={description}>Frost stops every agent immediately. Thawing needs your passkey.</p>
        <p className="muted">There is no automatic rollback. Thaw does not restore revoked tokens.</p>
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
                await run();
                setMessage(
                  node
                    ? `Frost requested. Check ${machineName ?? node} before assuming its work has stopped.`
                    : "Frost requested. Check each machine before assuming work has stopped.",
                );
              } catch (e) {
                setMessage(`Containment may be incomplete. Inspect every machine: ${String(e)}`);
              } finally {
                onSettled?.();
                setBusy(false);
              }
            }}
          >
            Frost {machineName || node || "everything"}
          </Button>
        </div>
      </dialog>
      <p role="status" ref={status} tabIndex={-1}>
        {busy ? "Applying frost…" : message}
      </p>
    </div>
  );
}
