import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { ApiError, api } from "@/lib/api";
import { useMachines } from "@/lib/machines";
import { Button } from "./ui/button";

const listed = (names: string[]) =>
  names.length < 2 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
/**
 * What the hub says when a frost did not reach every machine: one row per machine, with its
 * result or the reason it gave none. Anything else is not a report.
 */
export function frostReport(error: unknown, nameOf: (node: string) => string): string | undefined {
  if (!(error instanceof ApiError) || error.status !== 503) return undefined;
  let rows: unknown;
  try {
    rows = JSON.parse(error.message);
  } catch {
    return undefined;
  }
  if (
    !Array.isArray(rows) ||
    !rows.length ||
    !rows.every((row) => row && typeof row.node === "string" && ("result" in row || "error" in row))
  )
    return undefined;
  const names = (of: { node: string }[]) => listed(of.map((row) => nameOf(row.node)));
  const frosted = rows.filter((row) => "result" in row);
  const missed = rows.filter((row) => !("result" in row));
  // A machine that is offline frosts when it is asked again. One that answered and still did not
  // confirm may have agents running: that is for now, not for later. It calls itself frosted
  // before it has stopped anything, so its Frosted labels are no proof either.
  const offline = missed.filter((row) => row.error === "node is offline");
  const unsure = missed.filter((row) => row.error !== "node is offline");
  return [
    frosted.length ? `Frosted ${names(frosted)}.` : "No machine confirmed the frost.",
    unsure.length &&
      `${names(unsure)} did not confirm that everything stopped. Agents may still be running there, even if ${unsure.length > 1 ? "they show" : "it shows"} Frosted. Frost ${unsure.length > 1 ? "them" : "it"} again now.`,
    offline.length &&
      `${names(offline)} did not confirm: ${offline.length > 1 ? "they are" : "it is"} offline. Frost ${offline.length > 1 ? "them" : "it"} again when ${offline.length > 1 ? "they answer" : "it answers"}.`,
  ]
    .filter(Boolean)
    .join(" ");
}

/** Frost for the whole garden, the same from the sidebar, the top bar and Safety. */
export function FrostEverything({ compact = false }: { compact?: boolean }) {
  const client = useQueryClient();
  const machines = useMachines();
  return (
    <Panic
      compact={compact}
      nameOf={(node) => machines.data?.find((machine) => machine.node === node)?.name || node}
      run={() => api.post("/owner/panic")}
      onSettled={() => void client.invalidateQueries({ queryKey: ["start-work"] })}
    />
  );
}

// Native dialog avoids Radix's injected scroll-lock styles under style-src 'self'.
export function Panic({
  node,
  run,
  compact = false,
  machineName,
  nameOf = (id) => id,
  onSettled,
}: {
  node?: string;
  run: () => Promise<unknown>;
  compact?: boolean;
  machineName?: string;
  nameOf?: (node: string) => string;
  onSettled?: () => void;
}) {
  const [message, setMessage] = useState("");
  // The Frosted labels carry the state from then on; a failure stays until the owner has read it.
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!message || failed) return;
    const timer = setTimeout(() => setMessage(""), 10_000);
    return () => clearTimeout(timer);
  }, [message, failed]);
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
        <p className="muted">
          After thawing, stop and start each workspace so its agents can use your models again.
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
                await run();
                setFailed(false);
                setMessage(
                  node
                    ? `Frost sent. ${machineName ?? node} shows Frosted once it confirms.`
                    : "Frost sent. Each machine shows Frosted once it confirms.",
                );
              } catch (e) {
                setFailed(true);
                setMessage(
                  frostReport(e, nameOf) ??
                    (node
                      ? `Canopy could not confirm that ${machineName ?? node} is frosted. Check that machine.`
                      : "Canopy could not confirm the frost. Check every machine."),
                );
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
      <p role={failed && !busy ? "alert" : "status"} ref={status} tabIndex={-1}>
        {busy ? "Applying frost…" : message}
        {failed && !busy && message && (
          <>
            {" "}
            <Button
              variant="ghost"
              size="xs"
              onClick={() => {
                setFailed(false);
                setMessage("");
              }}
            >
              Dismiss
            </Button>
          </>
        )}
      </p>
    </div>
  );
}
