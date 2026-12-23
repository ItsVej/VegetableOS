import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { ApiError, request } from "@/lib/api";
import { useMachines } from "@/lib/machines";
import { DesktopConnectionGuide } from "./desktop-connection-guide";
import { Icon } from "./shell";
import { Button } from "./ui/button";
import { useWorkspaceAction, WorkspaceAction } from "./workspace-action";
import { StatusPill } from "./workspace-status";

type State = "not started" | "in progress" | "done" | "unavailable";
type Step = { state: State; reason: string; approval_pending?: boolean; update_required?: boolean };
export type Setup = {
  frozen?: boolean | null;
  availability_error?: string | null;
  resource_availability?: {
    size_gib: number;
    vcpu: number;
    memory_gib: number;
    host_vcpu: number;
    host_memory_gib: number;
    total_vcpu: number;
    total_memory_gib: number;
  } | null;
  whole_machine_available?: boolean;
  whole_machine?: string | null;
  template: string;
  defaults: { size_gib: number; vcpu: number; memory_gib: number };
  capacity: { size_gib: number; vcpu: number; memory_gib: number };
  workspaces:
    | {
        name: string;
        delete_blocked_reason?: string | null;
        t3_connect?: boolean;
        whole_machine?: boolean;
        mcp_delivery?: string;
        claude_delivery?: string;
        grok_delivery?: string;
        antigravity_delivery?: string;
        muse_delivery?: string;
        state: string;
        size?: string | null;
        cpus?: string | null;
        memory?: string | null;
        template?: string | null;
        created_at?: string | null;
      }[]
    | null;
  windows_pilots?:
    | {
        name: string;
        state: string;
        cpus?: string | null;
        memory?: string | null;
        network_attached?: boolean | null;
        unattended?: boolean | null;
        context_supported?: boolean;
        delete_supported?: boolean;
      }[]
    | null;
  windows_template?: {
    id: string;
    system_disk_gib: number;
    unattended?: boolean;
    license_review?: boolean;
  } | null;
  workspace_listing?: "available" | "unavailable";
  workspace_status?: Step;
  chatgpt: Step & { managed_by_hub?: boolean };
  t3: Step;
};
function workspaceChoices(data: Partial<Setup>) {
  return [
    ...(data.workspaces ?? []).map(({ name, state }) => ({ name, state, key: name })),
    ...(data.windows_pilots ?? []).map(({ name, state }) => ({
      name,
      state,
      key: `windows:${name}`,
      kind: "windows" as const,
    })),
  ];
}
export function setupProgress(data: Partial<Setup> = {}) {
  const choices = workspaceChoices(data);
  const running = choices.some((w) => w.state === "Running");
  const chatgptState = data.chatgpt?.state;
  const done = Number(chatgptState === "done") + Number(choices.length > 0);
  const next =
    chatgptState !== "done"
      ? chatgptState === "in progress"
        ? data.chatgpt?.update_required
          ? "update ChatGPT"
          : "turn on ChatGPT"
        : "connect ChatGPT"
      : !choices.length
        ? "create a workspace"
        : "start a workspace";
  return { running, done, next, complete: Boolean(chatgptState === "done" && running) };
}
export function Checklist({
  data,
  action,
  onClose,
  active = "",
  panel,
}: {
  data: Setup;
  action: (step: string) => void;
  onClose?: () => void;
  active?: string;
  panel?: ReactNode;
}) {
  const progress = setupProgress(data);
  const count = (data.workspaces?.length ?? 0) + (data.windows_pilots?.length ?? 0);
  const steps: [string, Step, string][] = [
    [
      active === "Turn on ChatGPT" || active === "Connect ChatGPT" || active === "Update ChatGPT"
        ? active
        : data.chatgpt.state === "in progress"
          ? data.chatgpt.update_required
            ? "Update ChatGPT"
            : "Turn on ChatGPT"
          : "Connect ChatGPT",
      data.chatgpt,
      "Use your ChatGPT subscription. Your sign-in stays on this machine.",
    ],
    [
      "New workspace",
      data.workspace_status ?? { state: count ? "done" : "not started", reason: "" },
      `A private computer for one project. ${data.defaults.size_gib} GiB, grows only as you use it. You can create it before connecting ChatGPT.`,
    ],
    [
      "Start workspace",
      {
        state: progress.running ? "in progress" : count ? "not started" : "unavailable",
        reason: "Start an existing workspace.",
      },
      "Choose a workspace, then connect with T3 Code.",
    ],
    ["Open in T3 Code", data.t3, "Create a workspace first, then open it in T3 Code on your own computer."],
  ];
  const next = steps.findIndex(([, step]) => step.state !== "done");
  if (progress.complete && !active)
    return (
      <div className="setup-all-set">
        <span className="setup-summary-status">
          <Icon name="check" />
          <span>
            ChatGPT connected · {count} workspace{count === 1 ? "" : "s"} · Workspace running
          </span>
        </span>
        <div className="setup-summary-actions">
          <button type="button" onClick={() => action("New workspace")}>
            New workspace
          </button>
          <button type="button" onClick={() => action("Start workspace")}>
            Start workspace
          </button>
        </div>
      </div>
    );
  return (
    <section className="card get-started" aria-label="Setup steps">
      <div className="p-3 mb-3 border rounded text-xs bg-muted/20 space-y-1">
        <p className="font-semibold text-foreground">Connect with T3 Code</p>
        <p className="text-muted-foreground">
          Open workspaces in the app or mobile with{" "}
          <a
            href="https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md"
            target="_blank"
            rel="noreferrer"
            className="underline"
          >
            T3 Code
          </a>{" "}
          after signing in inside the workspace. SSH remains available from your computer.
        </p>
        <p className="text-muted-foreground">
          On phones: Create workspaces, monitor progress and sign approvals here, then use T3 Connect for
          interactive work.
        </p>
      </div>
      <ol>
        {steps.map(([name, step, description], index) => (
          <li key={name} className={step.state === "done" ? "setup-done" : ""}>
            {index === 3 && <p className="setup-also">Also</p>}
            <div className="setup-row">
              <span
                className={`setup-marker ${step.state === "done" ? "complete" : index === next ? "current" : ""}`}
              >
                {step.state === "done" ? <Icon name="check" /> : index < 3 ? index + 1 : ""}
              </span>
              <div className="setup-text">
                <strong>{name === "New workspace" ? "Create a workspace" : name}</strong>
                {index >= 3 && <small> Optional</small>}
                {step.state !== "done" && <p>{description}</p>}
                {step.state === "in progress" && (
                  <span className="state-pill">
                    {progress.running && index === 2 ? "Running" : "In progress"}
                  </span>
                )}
                {step.state === "unavailable" && index < 3 && <span className="state-pill">Needs setup</span>}
                {(step.state === "unavailable" ||
                  step.state === "in progress" ||
                  (index === 1 && step.state === "done")) &&
                  step.reason && <p className="muted">{step.reason}</p>}
              </div>
              {!(name === "Open in T3 Code" && step.state === "done") && (
                <button
                  id={`setup-action-${index}`}
                  aria-expanded={active === name}
                  aria-label={active === name ? `Close ${name}` : undefined}
                  aria-controls={`setup-panel-${index}`}
                  className={index === next && active !== name ? "setup-primary" : "setup-secondary"}
                  type="button"
                  onClick={() => (active === name ? onClose?.() : action(name))}
                >
                  {active === name
                    ? "Close"
                    : step.state === "done" && name !== "New workspace"
                      ? "Details"
                      : name === "New workspace"
                        ? "Create workspace"
                        : name}
                </button>
              )}
            </div>
            {active === name && (
              <div id={`setup-panel-${index}`} className="setup-panel">
                {panel}
              </div>
            )}
          </li>
        ))}
      </ol>
    </section>
  );
}
export function StartWork({
  onNext,
  machine,
  open,
  onClose,
}: {
  onNext?: (next: string) => void;
  /** Fixed target machine: the component renders a single form panel instead of the machine picker. */
  machine?: { node: string; name?: string; role?: string; model?: string };
  open?: boolean;
  onClose?: () => void;
}) {
  const client = useQueryClient();
  const [selected, setSelected] = useState("");
  const fixed = Boolean(machine);
  // The create form opens as a side panel; Escape closes it like the machine panel.
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  useEffect(() => {
    if (!fixed) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented && !document.querySelector("dialog[open]"))
        closeRef.current?.();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [fixed]);
  const [step, setStep] = useState(fixed ? "New workspace" : "");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  // null follows the default: the whole machine when it is free, otherwise a custom size.
  const [wholeChoice, setWholeChoice] = useState<boolean | null>(null);
  const [created, setCreated] = useState<{ name: string; kind: "windows" | undefined } | null>(null);
  const [preferWindows, setPreferWindows] = useState(false);
  const [allocation, setAllocation] = useState<Setup["defaults"] | null>(null);
  const machines = useMachines();
  const nodes: { node: string; name?: string; role?: string; model?: string }[] =
    fixed && machine ? [machine] : Array.isArray(machines.data) ? machines.data : [];
  const status = useQueries({
    queries: nodes.map((n) => ({
      queryKey: ["start-work", n.node],
      queryFn: () =>
        request("GET", `/owner/nodes/${encodeURIComponent(n.node)}/start-work`) as Promise<Setup>,
      retry: false,
      refetchInterval: (query: { state: { data?: Setup | undefined } }) =>
        query.state.data?.workspace_status?.state === "in progress" ? 5000 : 30000,
    })),
  });
  const approvals = useQuery({
    queryKey: ["approvals"],
    queryFn: () =>
      request("GET", "/owner/approvals") as Promise<
        { node: string; canonical: { operation: { kind: string } } }[]
      >,
    retry: false,
    refetchInterval: 30000,
  });
  const index = Math.max(
    0,
    nodes.findIndex((n) => (selected ? n.node === selected : n.role === "hub")),
  );
  const node = nodes[index]?.node;
  const raw = status[index]?.data;
  const pending =
    Array.isArray(approvals.data) &&
    approvals.data.some((a) => a.node === node && a.canonical?.operation?.kind === "model-route");
  const data =
    raw && pending && raw.chatgpt.state === "in progress"
      ? { ...raw, chatgpt: { ...raw.chatgpt, reason: "Waiting for your approval", approval_pending: true } }
      : raw;
  const wholeAvailable = Boolean(
    data?.resource_availability && data.whole_machine_available && data.workspaces?.length === 0,
  );
  const windows = preferWindows ? data?.windows_template : null;
  const choices = data ? workspaceChoices(data) : [];
  const wholeMachine = !windows && (wholeChoice ?? wholeAvailable);
  const defaults =
    data && windows
      ? {
          ...data.defaults,
          size_gib: Math.min(
            data.defaults.size_gib,
            Math.max(0, data.capacity.size_gib - windows.system_disk_gib),
          ),
        }
      : data?.defaults;
  const setWholeMachine = setWholeChoice;
  const returnFocus = useRef<HTMLElement | null>(null);
  const returnFocusLabel = useRef("");
  const panelHeading = useRef<HTMLHeadingElement>(null);
  const nameInputRef = useRef<HTMLInputElement>(null);
  // Boolean: run the focus effect when the panel first appears, not on every 30s refetch.
  const hasData = Boolean(data);
  // biome-ignore lint/correctness/useExhaustiveDependencies: focus must also fire when the panel first renders after setup data arrives
  useEffect(() => {
    if (step) {
      if (fixed && step === "New workspace") {
        nameInputRef.current?.focus();
      } else {
        panelHeading.current?.focus();
      }
    } else if (returnFocus.current?.isConnected) returnFocus.current.focus();
    else if (returnFocusLabel.current)
      [...document.querySelectorAll<HTMLButtonElement>("#start-work button")]
        .find((button) => button.textContent?.trim() === returnFocusLabel.current)
        ?.focus();
  }, [step, hasData, fixed]);
  useEffect(() => {
    if (data) onNext?.(setupProgress(data).complete ? "" : setupProgress(data).next);
  }, [data, onNext]);
  const openPanel = (s: string) => {
    returnFocus.current = document.activeElement as HTMLElement;
    returnFocusLabel.current = returnFocus.current.textContent?.trim() ?? "";
    setStep(s);
    setWholeMachine(null);
    setAllocation(null);
    setPreferWindows(false);
    setMessage("");
    setCreated(null);
  };
  async function submit(form: HTMLFormElement) {
    if (!data || !node || busy) return;
    if (step === "New workspace" && preferWindows && !windows) {
      setMessage("The private Windows image is no longer available on this machine.");
      return;
    }
    const fields = new FormData(form);
    if (step === "New workspace" && windows?.license_review && !fields.has("windows_license_reviewed")) {
      setMessage("Review and accept the Windows license terms before creating this workspace.");
      return;
    }
    setBusy(true);
    setMessage("");
    try {
      if (step === "New workspace") {
        const name = String(fields.get("name") ?? "");
        const result = (await request("POST", `/owner/nodes/${encodeURIComponent(node)}/workspaces`, {
          name: fields.get("name"),
          template: fields.get("template"),
          size_gib: Number(fields.get("size_gib") ?? defaults?.size_gib),
          vcpu: Number(fields.get("vcpu") ?? data.defaults.vcpu),
          memory_gib: Number(fields.get("memory_gib") ?? data.defaults.memory_gib),
          t3_connect: fields.has("t3_connect"),
          whole_machine: wholeMachine,
          ...(windows?.license_review ? { windows_license_reviewed: true } : {}),
        })) as { operation?: unknown; workspace?: string } | null;
        if (result && typeof result === "object" && "operation" in result) {
          // Older machines still ask for a creation passkey.
          await client.invalidateQueries({ queryKey: ["approvals"] });
          setMessage("Ready for your approval. The workspace stays off until you start it.");
        } else {
          await client.invalidateQueries({ queryKey: ["start-work"] });
          setCreated({ name: result?.workspace ?? name, kind: windows ? "windows" : undefined });
          setMessage("Created");
        }
      } else {
        const choice = choices.find(({ key }) => key === fields.get("workspace"));
        if (!choice) return;
        await request(
          "POST",
          `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(choice.name)}/start${"kind" in choice ? "?kind=windows" : ""}`,
        );
        setMessage("Workspace started. Connect with T3 Code to assign work.");
        await client.invalidateQueries({ queryKey: ["start-work"] });
      }
    } catch (error) {
      if (step === "New workspace") void client.invalidateQueries({ queryKey: ["start-work"] });
      setMessage(
        error instanceof ApiError && step === "New workspace"
          ? error.message
          : `${nodes[index]?.name ?? "This machine"} could not do this. Check the machine and try again.`,
      );
    } finally {
      setBusy(false);
    }
  }
  const panel =
    step && data?.defaults ? (
      <section className="get-started" aria-label={step}>
        <div className="section-heading">
          <h3 ref={panelHeading} tabIndex={-1}>
            {step === "Connect ChatGPT"
              ? "Sign in to ChatGPT"
              : step === "New workspace"
                ? fixed
                  ? `New workspace on ${nodes[index]?.name ?? node}`
                  : "Workspace details"
                : step}
          </h3>
          {fixed && (
            <Button
              type="button"
              variant="ghost"
              size="xs"
              className="panel-close"
              aria-label="Close"
              onClick={() => {
                onClose?.();
              }}
            >
              <Icon name="close" />
            </Button>
          )}
        </div>
        {step === "New workspace" && created && node ? (
          <CreatedWorkspace
            node={node}
            name={created.name}
            kind={created.kind}
            state={
              (created.kind ? data.windows_pilots : data.workspaces)?.find((row) => row.name === created.name)
                ?.state ?? "Stopped"
            }
          />
        ) : step === "New workspace" && message.startsWith("Ready") ? (
          <div role="status">
            <p>{message}</p>
            <a className="setup-primary" href="/approvals">
              Review in Approvals
            </a>
          </div>
        ) : step === "New workspace" ? (
          <form
            key={node}
            className="workspace-create"
            onSubmit={(e) => {
              e.preventDefault();
              void submit(e.currentTarget);
            }}
          >
            {!fixed && (
              <p className="workspace-machine">
                Creating on <strong>{nodes[index]?.name || node}</strong>
                {nodes[index]?.role === "hub" ? " · Hub" : ""}
                {nodes[index]?.model ? ` · ${nodes[index].model}` : ""}
              </p>
            )}
            {(data.workspace_status?.state === "unavailable" ||
              data.workspace_status?.state === "in progress") && (
              <p role={data.workspace_status.state === "in progress" ? "status" : "alert"}>
                {data.workspace_status.reason}
              </p>
            )}
            {data.windows_template && (
              <label>
                Operating system
                <select
                  value={windows ? "windows" : "ubuntu"}
                  onChange={(event) => {
                    setPreferWindows(event.currentTarget.value === "windows");
                    setAllocation(null);
                  }}
                >
                  <option value="ubuntu">Ubuntu</option>
                  <option value="windows">Windows 11 Pro</option>
                </select>
              </label>
            )}
            <label>
              Workspace name
              <input
                ref={nameInputRef}
                placeholder="shop"
                name="name"
                required
                aria-describedby="workspace-name-help"
                pattern={windows ? "[a-z]([a-z0-9\\-]{0,34}[a-z0-9])?" : "[a-z]([a-z0-9\\-]{0,38}[a-z0-9])?"}
                maxLength={windows ? 36 : 40}
              />
            </label>
            <small id="workspace-name-help">
              1–{windows ? 36 : 40} characters. Start with a lowercase letter; use lowercase letters, numbers
              and dashes. End with a letter or number.
            </small>
            {!windows && (
              <fieldset className="workspace-modes">
                <legend>How much of this machine?</legend>
                <label className="workspace-mode" data-selected={wholeMachine}>
                  <input
                    type="radio"
                    name="sizing"
                    checked={wholeMachine}
                    disabled={!wholeAvailable}
                    aria-describedby="single-workspace-help"
                    onChange={() => setWholeMachine(true)}
                  />
                  <span>
                    <strong>Whole machine (recommended)</strong>
                    <small>All available CPU, memory and workspace storage, after host reserves.</small>
                  </span>
                </label>
                <label className="workspace-mode" data-selected={!wholeMachine}>
                  <input
                    type="radio"
                    name="sizing"
                    checked={!wholeMachine}
                    onChange={() => setWholeMachine(false)}
                  />
                  <span>
                    <strong>Custom size</strong>
                    <small>Choose limits and leave room for other workspaces.</small>
                  </span>
                </label>
                <p id="single-workspace-help" className="help">
                  {!data.resource_availability
                    ? "Whole machine needs resource availability from the machine. Update the node or check its capacity, then reopen this form."
                    : wholeAvailable
                      ? "Whole machine needs an empty machine. Sizes stay fixed; delete this workspace before creating another."
                      : data.whole_machine
                        ? `This machine is reserved for ${data.whole_machine}. Delete it before creating another workspace.`
                        : "Whole machine is unavailable because this machine already has workspaces, including stopped ones. Custom size is selected instead."}
                </p>
              </fieldset>
            )}
            <fieldset className="workspace-resources">
              <legend>{wholeMachine ? "Whole machine allocation" : "Resource limits"}</legend>
              <p className="help">
                {data.resource_availability
                  ? `Available after host reserves (${data.resource_availability.host_vcpu} vCPU and ${data.resource_availability.host_memory_gib} GiB memory) and existing VM allocations, including stopped VMs. Storage keeps safety headroom.`
                  : "Per-workspace upper bounds reported by this machine. Available capacity and host reserves are checked when preparing approval."}
              </p>
              <button
                type="button"
                disabled={busy || status[index]?.isFetching}
                onClick={() => {
                  void status[index]?.refetch();
                }}
              >
                Refresh availability
              </button>
              {status[index]?.isError && (
                <p role="alert">
                  Could not refresh availability. These figures may be outdated. Check the connection and
                  retry Refresh availability.
                </p>
              )}
              {data.availability_error && (
                <p role="alert">{data.availability_error} Capacity is unavailable until this is resolved.</p>
              )}
              <p className="resource-legend">
                <span aria-hidden="true" /> Green: this workspace · Light: remaining capacity
              </p>
              {!data.availability_error && (
                <div className="workspace-resource-grid">
                  {(
                    [
                      ["vcpu", "CPU", "vCPU", 64],
                      ["memory_gib", "Memory", "GiB", 256],
                      ["size_gib", "Workspace disk", "GiB", 1024],
                    ] as const
                  ).map(([key, label, unit, ceiling]) => {
                    const available = Math.max(
                      0,
                      (data.resource_availability?.[key] ?? data.capacity[key]) -
                        (key === "size_gib" ? (windows?.system_disk_gib ?? 0) : 0),
                    );
                    const minimum = { vcpu: windows ? 2 : 1, memory_gib: windows ? 4 : 2, size_gib: 1 }[key];
                    const limit = wholeMachine ? available : Math.min(available, ceiling);
                    const amount = wholeMachine ? available : (allocation ?? defaults ?? data.defaults)[key];
                    return (
                      <div className="workspace-resource" key={key}>
                        <label htmlFor={`workspace-${key}`}>
                          {label} ({unit})
                        </label>
                        <div className="resource-quantity">
                          <strong>{amount || 0}</strong>
                          <span>
                            / {available} {unit} {data.resource_availability ? "available" : "upper bound"}
                          </span>
                        </div>
                        <meter
                          aria-label={`${label} allocation`}
                          min={0}
                          max={Math.max(1, available)}
                          value={Math.max(0, Math.min(amount || 0, available))}
                        />
                        <small>
                          {Math.max(0, available - (amount || 0))} {unit} left after allocation
                        </small>
                        <input
                          id={`workspace-${key}`}
                          aria-describedby={`workspace-${key}-help`}
                          type="number"
                          disabled={wholeMachine}
                          name={key}
                          min={minimum}
                          max={limit}
                          value={amount || ""}
                          required
                          onChange={(e) =>
                            setAllocation({
                              ...(allocation ?? defaults ?? data.defaults),
                              [key]: e.target.valueAsNumber,
                            })
                          }
                        />
                        <small id={`workspace-${key}-help`}>
                          {wholeMachine ? "Fixed at creation" : `Choose ${minimum}–${limit} ${unit}`}
                        </small>
                      </div>
                    );
                  })}
                </div>
              )}
              <details>
                <summary>Resource details</summary>
                <p className="help">
                  vCPUs are logical processors. These are fixed limits, not live usage. Disk capacity is
                  consumed as you write; snapshots share the storage pool. A separate{" "}
                  {windows?.system_disk_gib ?? 15} GiB system disk is included.
                </p>
                {!wholeMachine && (
                  <p className="help">
                    Custom size is capped at 64 vCPU, 256 GiB memory and 1,024 GiB workspace disk per
                    workspace, or less if the machine has less available.
                  </p>
                )}
              </details>
              <input type="hidden" name="template" value={windows?.id ?? data.template} />
              <details>
                <summary>System version</summary>
                <p>{windows ? "Windows 11 Pro" : data.template}</p>
              </details>
            </fieldset>
            {windows?.license_review && (
              <div>
                <label className="workspace-check">
                  <input type="checkbox" name="windows_license_reviewed" required />
                  <strong>I accept the Windows license terms for this workspace</strong>
                </label>
                <p className="help">
                  <a href="https://www.microsoft.com/useterms" target="_blank" rel="noreferrer">
                    Review Microsoft’s license terms
                  </a>{" "}
                  for your Windows 11 Pro media. Windows will go straight to the desktop on first boot.
                </p>
              </div>
            )}
            {!windows && (
              <div>
                <label className="workspace-check">
                  <input
                    type="checkbox"
                    name="t3_connect"
                    defaultChecked
                    aria-describedby="workspace-t3-help"
                  />
                  <strong>Allow T3 Connect (recommended)</strong>
                </label>
                <p id="workspace-t3-help" className="help">
                  Open this workspace from T3 Code and T3 mobile with your T3 account. Use a dedicated T3
                  account for the fleet. Uncheck to connect over SSH only.
                </p>
              </div>
            )}
            <p className="help">
              {windows
                ? windows.unattended
                  ? "Windows configures networking and opens the desktop on first boot."
                  : "Open the Incus console to finish Windows setup."
                : "Internet, local network and SSH to your other workspaces are on by default. Change them later in the workspace’s Network tab."}
            </p>
            <p className="help">
              Capacity is checked again on the machine. The workspace is created stopped.
            </p>
            {(data.defaults.size_gib < 1 || data.defaults.vcpu < 1 || data.defaults.memory_gib < 1) && (
              <p role="alert">
                Capacity is unavailable or insufficient. Check this machine’s storage and VM allocations, then
                reopen this form to retry.
              </p>
            )}
            <button
              className="setup-primary"
              disabled={
                busy ||
                (preferWindows && !windows) ||
                (wholeMachine && !data.whole_machine_available) ||
                Boolean(data.whole_machine) ||
                Boolean(data.availability_error) ||
                status[index]?.isError ||
                data.defaults.size_gib < 1 ||
                data.defaults.vcpu < 1 ||
                data.defaults.memory_gib < 1 ||
                (Boolean(windows) &&
                  ((defaults?.size_gib ?? 0) < 1 ||
                    data.defaults.vcpu < 2 ||
                    data.defaults.memory_gib < 4)) ||
                (!windows &&
                  (data.workspace_status?.state === "unavailable" ||
                    data.workspace_status?.state === "in progress"))
              }
              type="submit"
            >
              {busy ? "Creating…" : "Create workspace"}
            </button>
          </form>
        ) : step === "Start workspace" ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void submit(e.currentTarget);
            }}
          >
            <label>
              Workspace
              <select name="workspace" required>
                {choices.map((w) => (
                  <option key={w.key} value={w.key}>
                    {w.name}
                    {"kind" in w ? " (Windows)" : ""}
                  </option>
                ))}
              </select>
            </label>
            <button type="submit" disabled={busy || !choices.length}>
              Start workspace
            </button>
          </form>
        ) : (
          <>
            {(step === "Connect ChatGPT" || step === "Turn on ChatGPT" || step === "Update ChatGPT") &&
              node &&
              (data.chatgpt.managed_by_hub ? (
                <div>
                  <p>{data.chatgpt.reason}</p>
                  <p>
                    Manage shared provider accounts in Canopy’s Models page. No sign-in is needed on this
                    machine.
                  </p>
                </div>
              ) : (
                <ChatGPT
                  key={`${node}-${step}`}
                  node={node}
                  done={data.chatgpt.state === "done"}
                  signedIn={data.chatgpt.state === "in progress"}
                  pending={data.chatgpt.approval_pending ?? false}
                  updateRequired={data.chatgpt.update_required ?? false}
                  autoStart
                />
              ))}
            {step === "Open in T3 Code" &&
              (choices.length ? (
                <>
                  {node && (
                    <ul className="workspace-start-list" aria-label="Workspaces for T3 Code">
                      {choices.map((workspace) => (
                        <li key={workspace.key}>
                          <span>
                            {workspace.name}: {workspace.state || "Unknown state"}
                          </span>
                          {workspace.state !== "Running" && (
                            <span> Start it before connecting with T3 Code.</span>
                          )}
                          {"kind" in workspace ? (
                            <>
                              <WorkspaceAction
                                node={node}
                                name={workspace.name}
                                state={workspace.state}
                                kind="windows"
                              />
                              <a
                                href={`/workspaces/${encodeURIComponent(node)}/${encodeURIComponent(workspace.name)}/setup?kind=windows#connect`}
                              >
                                Set up T3 Code on {workspace.name}
                              </a>
                            </>
                          ) : (
                            <WorkspaceAction node={node} name={workspace.name} state={workspace.state} />
                          )}
                        </li>
                      ))}
                    </ul>
                  )}
                  {data.workspaces?.[0]?.name && (
                    <DesktopConnectionGuide
                      workspaceName={data.workspaces[0].name}
                      node={node}
                      enabled={Boolean(data.workspaces[0].t3_connect)}
                    />
                  )}
                </>
              ) : (
                <p>Create a workspace first.</p>
              ))}
          </>
        )}
        {message && !message.startsWith("Ready") && !created && (
          <p role={step === "New workspace" ? "alert" : "status"}>{message}</p>
        )}
      </section>
    ) : null;
  const machineChoice =
    nodes.length > 1 ? (
      <label className="machine-choice">
        Machine
        <select
          value={node ?? ""}
          onChange={(e) => {
            setSelected(e.target.value);
            setStep("");
          }}
        >
          {nodes.map((n) => (
            <option key={n.node} value={n.node}>
              {n.name || n.node}
            </option>
          ))}
        </select>
      </label>
    ) : null;
  if (fixed && !open) return null;
  return (
    <div id={fixed ? `create-${node}` : "start-work"} className={fixed ? "machine-create-panel" : ""}>
      {!fixed && data?.whole_machine && (
        <p role="status" className="whole-machine-notice">
          <Icon name="alert" />
          <span>
            Workspace {data.whole_machine} takes this whole machine. Delete it before creating another
            workspace. If its creation was interrupted, inspect partial state on the node.
          </span>
        </p>
      )}
      {!fixed && (
        <>
          {machineChoice}
          <div className="section-heading">
            <h2>Start work</h2>
          </div>
          {!(data && setupProgress(data).complete) && (
            <p className="muted">
              {data
                ? `${setupProgress(data).done} of 3 steps done${nodes.length > 1 ? ` · Steps for ${nodes[index]?.name}` : ""}`
                : "Checking setup…"}
            </p>
          )}
        </>
      )}
      {!data?.defaults ? (
        <p role="status" className="setup-status-note">
          {machines.isPending || status[index]?.isPending
            ? "Checking setup…"
            : "Setup unavailable. Reconnect to the hub or provision a workspace pool on this machine."}
          {fixed && (
            <Button type="button" variant="ghost" size="xs" onClick={() => onClose?.()}>
              Close
            </Button>
          )}
        </p>
      ) : fixed ? (
        panel
      ) : (
        <Checklist data={data} action={openPanel} onClose={() => setStep("")} active={step} panel={panel} />
      )}
    </div>
  );
}

export type LoginState = {
  provider?: string;
  state: "idle" | "waiting" | "verified" | "failed" | "expired";
  url?: string;
  code?: string;
  expires_in?: number;
  expires_at?: number;
};
function CreatedWorkspace({
  node,
  name,
  kind,
  state,
}: {
  node: string;
  name: string;
  kind: "windows" | undefined;
  state: string;
}) {
  const action = useWorkspaceAction(node, name, state, kind);
  const starting = state === "Starting" || (action.busy && !action.message);
  const startable = state === "Stopped" && (action.failed || !action.message);
  return (
    <div className="workspace-created">
      <div className="workspace-created-heading">
        <h4>{name}</h4>
        <StatusPill state={state} busy={starting} busyLabel="Starting…" />
      </div>
      <p role={action.failed ? "alert" : "status"}>
        {action.message ||
          (starting
            ? "Starting the workspace. You can open it while it starts."
            : state === "Stopped"
              ? "Workspace created and ready to start."
              : "Workspace created. Open it to continue.")}
      </p>
      <div className="workspace-created-actions">
        <Button asChild>
          <a
            href={`/workspaces/${encodeURIComponent(node)}/${encodeURIComponent(name)}/setup${kind ? "?kind=windows" : ""}`}
          >
            Open {name}
          </a>
        </Button>
        {kind && (startable || starting) && (
          <Button
            type="button"
            variant="outline"
            aria-label={starting ? `Starting workspace ${name}` : `Start workspace ${name}`}
            aria-busy={starting}
            disabled={starting}
            onClick={() => void action.run()}
          >
            {starting ? "Starting…" : "Start"}
          </Button>
        )}
      </div>
    </div>
  );
}

export function LoginView({
  login,
  done,
  busy,
  act,
}: {
  login: LoginState;
  done: boolean;
  busy: boolean;
  act: (action: "start" | "cancel" | "enable") => void;
}) {
  const [copied, setCopied] = useState("");
  const copyTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(copyTimer.current), []);
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const remaining = Math.max(
    0,
    Math.ceil((login.expires_at ?? now / 1000 + (login.expires_in ?? 0)) - now / 1000),
  );
  if (login.state === "waiting" && login.provider && login.provider !== "codex")
    return (
      <div className="login-state">
        <p>Another provider sign-in is in progress. Cancel it to choose a provider.</p>
        <button type="button" disabled={busy} onClick={() => act("cancel")}>
          Cancel sign-in
        </button>
      </div>
    );
  if (done) return <p>Connected. Canopy does not check whether your subscription is active.</p>;
  return (
    <div className="login-state">
      {login.state === "waiting" ? (
        <>
          <p>Sign in, then approve it with your passkey so agents can use it.</p>
          {login.code && login.url === "https://auth.openai.com/codex/device" ? (
            <>
              <a className="setup-primary" href={login.url} target="_blank" rel="noreferrer">
                1. Open ChatGPT sign-in
              </a>
              <p>2. Enter this code</p>
              <div className="device-code">
                <code>{login.code}</code>
                <button
                  type="button"
                  onClick={() =>
                    void navigator.clipboard.writeText(login.code ?? "").then(
                      () => {
                        setCopied("Copied");
                        if (copyTimer.current) clearTimeout(copyTimer.current);
                        copyTimer.current = setTimeout(() => setCopied(""), 2000);
                      },
                      () => {
                        if (copyTimer.current) clearTimeout(copyTimer.current);
                        setCopied("Copy failed. Select the code instead.");
                      },
                    )
                  }
                >
                  {copied === "Copied" ? "Copied" : "Copy"}
                </button>
              </div>
              <p className="muted" role="status">
                {copied}
              </p>
              <p role="timer">
                Code valid for {Math.floor(remaining / 60)}:{String(remaining % 60).padStart(2, "0")}
              </p>
              <p>3. Come back here. Canopy notices when you are signed in.</p>
            </>
          ) : (
            <p>Requesting your sign-in code…</p>
          )}
          <button type="button" disabled={busy} onClick={() => act("cancel")}>
            Cancel sign-in
          </button>
        </>
      ) : login.state === "verified" ? (
        <>
          <p>
            Sign-in verified. Review the settings and approve with your passkey to let agents use ChatGPT.
          </p>
          <button type="button" disabled={busy} onClick={() => act("enable")}>
            Review ChatGPT settings
          </button>
        </>
      ) : (
        <>
          <p>
            {login.state === "failed"
              ? "Sign-in failed. Try again."
              : login.state === "expired"
                ? "Your sign-in code expired. Start again."
                : "Sign in to ChatGPT to continue."}
          </p>
          <button className="model-primary" type="button" disabled={busy} onClick={() => act("start")}>
            Connect ChatGPT
          </button>
        </>
      )}
    </div>
  );
}
export function ChatGPT({
  node,
  done,
  routeActive = false,
  routeKnown = true,
  signedIn = false,
  updateRequired = false,
  pending = false,
  autoStart = false,
  onLoginBusyChange,
  onVerified,
  requireCodexLogin = false,
}: {
  node: string;
  done: boolean;
  routeActive?: boolean;
  routeKnown?: boolean;
  signedIn?: boolean;
  updateRequired?: boolean;
  pending?: boolean;
  autoStart?: boolean;
  onLoginBusyChange?: (busy: boolean) => void;
  onVerified?: () => void;
  requireCodexLogin?: boolean;
}) {
  // Keep device codes in component memory only, outside query caches and persistence.
  const [login, setLogin] = useState<LoginState>({ state: "idle" });
  const generation = useRef(0);
  const actionPending = useRef(false);
  const codexAttempt = useRef(false);
  const updateLogin = useCallback(
    (value: LoginState) => {
      // Terminal hub responses omit the provider. Only trust a Codex attempt
      // started here or a resumed, explicitly identified Codex device flow.
      if (
        value.state === "waiting" &&
        (value.provider === "codex" || value.url === "https://auth.openai.com/codex/device")
      )
        codexAttempt.current = true;
      if (requireCodexLogin && value.state === "verified" && !codexAttempt.current) {
        setLogin({ state: "idle" });
        return;
      }
      if (["idle", "failed", "expired"].includes(value.state)) codexAttempt.current = false;
      setLogin(
        value.state === "waiting" && value.expires_at !== undefined && value.expires_at <= Date.now() / 1000
          ? { state: "expired" }
          : value,
      );
    },
    [requireCodexLogin],
  );
  useEffect(() => {
    if (login.state !== "waiting" || !login.code) return;
    const delay =
      login.expires_at === undefined ? (login.expires_in ?? 0) * 1000 : login.expires_at * 1000 - Date.now();
    const timer = setTimeout(() => setLogin({ state: "expired" }), Math.max(0, delay));
    return () => clearTimeout(timer);
  }, [login]);
  const verifiedCallback = useRef(onVerified);
  verifiedCallback.current = onVerified;
  useEffect(() => {
    if (login.state === "verified") verifiedCallback.current?.();
  }, [login.state]);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    onLoginBusyChange?.(busy || login.state === "waiting");
  }, [busy, login.state, onLoginBusyChange]);
  useEffect(() => () => onLoginBusyChange?.(false), [onLoginBusyChange]);
  const [message, setMessage] = useState("");
  const [pollMessage, setPollMessage] = useState("");
  const [signInAgain, setSignInAgain] = useState(false);
  const statusRef = useRef<HTMLDivElement>(null);
  const focusStatus = useRef(false);
  const approvalReady = pending || message.startsWith("Open Approvals");
  useEffect(() => {
    if (focusStatus.current) {
      statusRef.current?.focus();
      focusStatus.current = false;
    }
  });
  const client = useQueryClient();
  const path = `/owner/nodes/${encodeURIComponent(node)}`;
  const act = useCallback(
    async (action: "start" | "cancel" | "enable") => {
      generation.current += 1;
      actionPending.current = true;
      if (action !== "cancel") setLogin({ state: "idle" });
      setBusy(true);
      setMessage("");
      setPollMessage("");
      if (action === "start") codexAttempt.current = true;
      try {
        if (action === "enable") {
          await request("POST", `${path}/model-route`);
          await client.invalidateQueries({ queryKey: ["approvals"] });
          focusStatus.current = true;
          setMessage("Open Approvals to review and approve ChatGPT settings with your passkey.");
        } else
          updateLogin(
            (await request(
              "POST",
              `${path}/model-login${action === "cancel" ? "/cancel" : ""}`,
            )) as LoginState,
          );
      } catch (error) {
        if (action === "start") codexAttempt.current = false;
        if (action !== "cancel") setLogin({ state: "idle" });
        setMessage(
          action === "enable"
            ? error instanceof ApiError && error.status === 409
              ? "ChatGPT could not be turned on. Sign in again and try again."
              : error instanceof ApiError && (error.status === 401 || error.status === 403)
                ? "ChatGPT could not be turned on. Check your owner session and try again."
                : "ChatGPT could not be turned on. Try again."
            : "Sign-in unavailable. Check your owner session and try again.",
        );
      } finally {
        actionPending.current = false;
        setBusy(false);
      }
    },
    [path, client, updateLogin],
  );
  useEffect(() => {
    if (done || (signedIn && !signInAgain)) {
      setPollMessage("");
      return;
    }
    let live = true;
    const poll = async () => {
      if (actionPending.current) return;
      try {
        const version = generation.current;
        const value = (await request("GET", `${path}/model-login`)) as LoginState;
        if (live && version === generation.current) {
          updateLogin(value);
          setPollMessage("");
        }
      } catch {
        if (live) {
          setPollMessage(
            "Sign-in status could not be refreshed. We’ll retry automatically. If this continues, check your owner session.",
          );
        }
      }
    };
    const version = generation.current;
    if (autoStart && !actionPending.current)
      void request("GET", `${path}/model-login`)
        .then((value) => {
          if (!live || actionPending.current || version !== generation.current) return;
          const state = value as LoginState;
          if (state.state === "idle" || state.state === "failed" || state.state === "expired")
            void act("start");
          else updateLogin(state);
        })
        .catch(() => {
          if (live) setMessage("Sign-in unavailable. Check your owner session and try again.");
        });
    else void poll();
    const timer = setInterval(() => void poll(), 2000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [path, done, signedIn, signInAgain, updateLogin, autoStart, act]);

  return (
    <>
      <div ref={statusRef} role="status" tabIndex={-1}>
        {message && <p>{message}</p>}
        {pollMessage && <p>{pollMessage}</p>}
        {!done && signInAgain && !message && <p>Sign in to ChatGPT to continue.</p>}
        {!done && signedIn && !signInAgain && (
          <p>
            {approvalReady
              ? "Waiting for your approval"
              : updateRequired
                ? "Review the route update and approve with your passkey."
                : !routeKnown
                  ? "Signed in. Model route status is unknown."
                  : routeActive
                    ? "Signed in. Model route is on."
                    : "Signed in. Turn it on with your passkey."}
          </p>
        )}
      </div>
      {!done && approvalReady && <a href="/approvals">Review in Approvals</a>}
      {done ? (
        <LoginView login={login} done busy={busy} act={(action) => void act(action)} />
      ) : signedIn && !signInAgain ? (
        <>
          {!approvalReady && routeKnown && !routeActive && (
            <button
              className="model-primary"
              type="button"
              disabled={busy}
              onClick={() => void act("enable")}
            >
              {updateRequired ? "Update ChatGPT" : "Turn on ChatGPT"}
            </button>
          )}
          <button
            type="button"
            disabled={busy}
            onClick={() => {
              focusStatus.current = true;
              void act("start");
              setSignInAgain(true);
            }}
          >
            Sign in again
          </button>
        </>
      ) : !approvalReady || signInAgain ? (
        <LoginView login={login} done={done} busy={busy} act={(action) => void act(action)} />
      ) : null}
    </>
  );
}
