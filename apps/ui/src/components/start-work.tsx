import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { ApiError, request } from "@/lib/api";
import { useMachines } from "@/lib/machines";
import { TEMPLATE_NAME_RULE, validateTemplateName } from "@/lib/template-name";
import { AssistantSetupAction } from "./assistant-setup";
import { GitHubConnect } from "./github-connect";
import { Icon } from "./shell";
import { useMachineNames } from "./vegetables";
import { WorkspaceAction } from "./workspace-action";
import { DesktopConnectionGuide } from "./desktop-connection-guide";

type State = "not started" | "in progress" | "done" | "unavailable";
type Step = { state: State; reason: string; approval_pending?: boolean; update_required?: boolean };
export type Setup = {
  orphan_repository_bindings?: { name: string; state: string; repository?: string; reason?: string }[];
  template: string;
  defaults: { size_gib: number; vcpu: number; memory_gib: number };
  capacity: { size_gib: number; vcpu: number; memory_gib: number };
  workspaces:
    | {
        name: string;
        delete_blocked_reason?: string | null;
        repository_binding?: { state: string; repository?: string; reason?: string };
        t3_connect?: boolean;
        mcp_delivery?: string;
        state: string;
        size?: string | null;
        cpus?: string | null;
        memory?: string | null;
        template?: string | null;
        created_at?: string | null;
      }[]
    | null;
  workspace_listing?: "available" | "unavailable";
  templates: Record<string, { workspace: string }>;
  workspace_status?: Step;
  chatgpt: Step;
  github: Step & {
    connection?: string;
    install_url?: string;
    installations?: { id: number; repositories: { name: string; default_branch: string }[] }[];
  };
  t3: Step;
};
export function setupProgress(data: Partial<Setup> = {}) {
  const templates = data.templates ?? {};
  const running = Boolean(
    data.workspaces?.some(
      (w) => w.state === "Running" && Object.values(templates).some((t) => t.workspace === w.name),
    ),
  );
  const chatgptState = data.chatgpt?.state;
  const done = Number(chatgptState === "done") + Number((data.workspaces?.length ?? 0) > 0);
  const next =
    chatgptState !== "done"
      ? chatgptState === "in progress"
        ? data.chatgpt?.update_required
          ? "update ChatGPT"
          : "turn on ChatGPT"
        : "connect ChatGPT"
      : !(data.workspaces?.length ?? 0)
        ? "create a workspace"
        : "start a task";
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
      data.workspace_status ?? { state: (data.workspaces?.length ?? 0) ? "done" : "not started", reason: "" },
      `A private computer for one project. ${data.defaults.size_gib} GiB, grows only as you use it. You can create it before connecting ChatGPT.`,
    ],
    [
      "Start a task",
      {
        state: progress.running
          ? "in progress"
          : Object.keys(data.templates).length
            ? "not started"
            : "unavailable",
        reason: "Tasks run from the templates you saved in Settings.",
      },
      "Requires ChatGPT connected, a workspace, and a saved task template.",
    ],
    ["Open in T3 Code", data.t3, "Create a workspace first, then open it in T3 Code on your own computer."],
    ["Connect GitHub", data.github, "Let agents open pull requests on repositories you choose."],
  ];
  const next = steps.findIndex(([, step]) => step.state !== "done");
  if (progress.complete && !active)
    return (
      <div className="setup-all-set">
        <span className="setup-summary-status">
          <Icon name="check" />
          <span>
            ChatGPT connected · {data.workspaces?.length ?? 0} workspace
            {(data.workspaces?.length ?? 0) === 1 ? "" : "s"} · Task running · GitHub{" "}
            {data.github.state === "done" ? "connected" : "not set up"}
          </span>
        </span>
        <div className="setup-summary-actions">
          <button type="button" onClick={() => action("New workspace")}>
            New workspace
          </button>
          <button type="button" onClick={() => action("Start a task")}>
            Start a task
          </button>
        </div>
      </div>
    );
  return (
    <section className="card get-started" aria-label="Setup steps">
      <div className="p-3 mb-3 border rounded text-xs bg-muted/20 space-y-1">
        <p className="font-semibold text-foreground">
          Supported desktop client required for interactive work
        </p>
        <p className="text-muted-foreground">
          Connecting to workspaces requires a supported desktop client (such as{" "}
          <a
            href="https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md"
            target="_blank"
            rel="noreferrer"
            className="underline"
          >
            T3 Code
          </a>{" "}
          or terminal SSH) on your preparation computer before editing code or running interactive tasks.
        </p>
        <p className="text-muted-foreground">
          On phones: You can create workspaces, monitor progress, and sign approvals here; switch to your
          preparation computer with your desktop client to connect to workspaces.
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
                        : name === "Start a task" && !Object.keys(data.templates).length
                          ? "Set up template"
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
  compact = false,
  onNext,
}: {
  compact?: boolean;
  onNext?: (next: string) => void;
}) {
  const client = useQueryClient();
  const [selected, setSelected] = useState("");
  const [step, setStep] = useState(
    ["github_callback", "github_installed"].some((key) => new URLSearchParams(location.search).has(key))
      ? "Connect GitHub"
      : "",
  );
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const machines = useMachines();
  const nodes = Array.isArray(machines.data) ? machines.data : [];
  const status = useQueries({
    queries: nodes.map((n) => ({
      queryKey: ["start-work", n.node],
      queryFn: () =>
        request("GET", `/owner/nodes/${encodeURIComponent(n.node)}/start-work`) as Promise<Setup>,
      retry: false,
      refetchInterval: 30000,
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
  const machineName = useMachineNames();
  const node = nodes[index]?.node;
  const raw = status[index]?.data;
  const pending =
    Array.isArray(approvals.data) &&
    approvals.data.some((a) => a.node === node && a.canonical?.operation?.kind === "model-route");
  const data =
    raw && pending && raw.chatgpt.state === "in progress"
      ? { ...raw, chatgpt: { ...raw.chatgpt, reason: "Waiting for your approval", approval_pending: true } }
      : raw;
  const returnFocus = useRef<HTMLElement | null>(null);
  const returnFocusLabel = useRef("");
  const panelHeading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (step) panelHeading.current?.focus();
    else if (returnFocus.current?.isConnected) returnFocus.current.focus();
    else if (returnFocusLabel.current)
      [...document.querySelectorAll<HTMLButtonElement>("#start-work button")]
        .find((button) => button.textContent?.trim() === returnFocusLabel.current)
        ?.focus();
  }, [step]);
  useEffect(() => {
    if (data) onNext?.(setupProgress(data).complete ? "" : setupProgress(data).next);
  }, [data, onNext]);
  const open = (s: string) => {
    returnFocus.current = document.activeElement as HTMLElement;
    returnFocusLabel.current = returnFocus.current.textContent?.trim() ?? "";
    setStep(s);
    setMessage("");
  };
  const [templateName, setTemplateName] = useState("");
  const [templateNameTouched, setTemplateNameTouched] = useState(false);
  const templateNameValidation = validateTemplateName(templateName);
  const templateNameError =
    (templateNameTouched || templateName.length > 0) && !templateNameValidation.valid
      ? templateNameValidation.error
      : null;
  const [templateWs, setTemplateWs] = useState("");
  const [templateNode, setTemplateNode] = useState("");
  const [templateSuccess, setTemplateSuccess] = useState(false);

  const selectedTemplateNode = templateNode || (nodes.length === 1 ? (nodes[0]?.node ?? "") : "");
  const selectedNodeStatus = status.find((_, i) => nodes[i]?.node === selectedTemplateNode)?.data;
  const availableWorkspaces = selectedNodeStatus?.workspaces?.map((w) => w.name) ?? [];

  async function submitTemplate() {
    const targetNode = selectedTemplateNode;
    if (!targetNode || busy) return;
    setBusy(true);
    setMessage("");
    try {
      const validation = validateTemplateName(templateName);
      if (!validation.valid) {
        throw new Error(validation.error || TEMPLATE_NAME_RULE);
      }
      const canonicalName = templateName;
      const canonicalWs = (
        templateWs || (availableWorkspaces.length === 1 ? (availableWorkspaces[0] ?? "") : "")
      ).trim();
      if (!canonicalWs || !availableWorkspaces.includes(canonicalWs)) {
        throw new Error("Please select an existing workspace on this machine.");
      }
      await request(
        "POST",
        `/owner/nodes/${encodeURIComponent(targetNode)}/templates/${encodeURIComponent(canonicalName)}`,
        { workspace: canonicalWs },
      );
      await client.invalidateQueries({ queryKey: ["approvals"] });
      await client.invalidateQueries({ queryKey: ["start-work"] });
      setTemplateSuccess(true);
      setMessage(
        `Template change prepared for "${canonicalName}". Review in Approvals and sign with your passkey.`,
      );
    } catch (error) {
      setMessage(
        error instanceof ApiError
          ? error.message
          : error instanceof Error
            ? error.message
            : `${nodes[index]?.name ?? "This machine"} could not do this. Check the machine and try again.`,
      );
    } finally {
      setBusy(false);
    }
  }

  async function submit(form: HTMLFormElement) {
    if (!data || !node || busy) return;
    setBusy(true);
    setMessage("");
    const fields = new FormData(form);
    try {
      if (step === "New workspace") {
        await request("POST", `/owner/nodes/${encodeURIComponent(node)}/workspaces`, {
          name: fields.get("name"),
          template: fields.get("template"),
          size_gib: Number(fields.get("size_gib")),
          vcpu: Number(fields.get("vcpu")),
          memory_gib: Number(fields.get("memory_gib")),
        });
        await client.invalidateQueries({ queryKey: ["approvals"] });
        setMessage("Ready for your approval. The workspace stays off until you start it.");
      } else {
        await request(
          "POST",
          `/owner/nodes/${encodeURIComponent(node)}/templates/${encodeURIComponent(String(fields.get("template")))}/start`,
        );
        setMessage(
          "Workspace VM powered on under template limits. Connect with your supported client to assign work.",
        );
        await client.invalidateQueries({ queryKey: ["start-work"] });
      }
    } catch (error) {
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
    step && data ? (
      <section className="get-started" aria-label={step}>
        <div className="section-heading">
          <h3 ref={panelHeading} tabIndex={-1}>
            {step === "Connect ChatGPT"
              ? "Sign in to ChatGPT"
              : step === "New workspace"
                ? "Workspace details"
                : step}
          </h3>
          {compact && (
            <button
              type="button"
              onClick={() => {
                setStep("");
                returnFocus.current?.focus();
              }}
            >
              Close
            </button>
          )}
        </div>
        {step === "New workspace" && message.startsWith("Ready") ? (
          <div role="status">
            <p>{message}</p>
            <a className="setup-primary" href="/approvals">
              Review in Approvals
            </a>
          </div>
        ) : step === "New workspace" ? (
          <form
            key={node}
            onSubmit={(e) => {
              e.preventDefault();
              void submit(e.currentTarget);
            }}
          >
            {data.workspace_status?.state === "unavailable" && (
              <p role="status">{data.workspace_status.reason}</p>
            )}
            <label>
              Workspace name
              <input
                placeholder="shop"
                name="name"
                required
                pattern="[a-z]([a-z0-9-]{0,38}[a-z0-9])?"
                maxLength={40}
              />
            </label>
            <small>lowercase letters, numbers and dashes</small>
            <details>
              <summary>Size and template</summary>
              <label>
                Template version
                <span>{data.template}</span>
                <input type="hidden" name="template" value={data.template} />
              </label>
              {(
                [
                  ["size_gib", "Workspace disk (GiB)"],
                  ["vcpu", "CPU cores"],
                  ["memory_gib", "Memory (GiB)"],
                ] as const
              ).map(([key, label]) => (
                <label key={key}>
                  {label}
                  <input
                    type="number"
                    name={key}
                    min={1}
                    max={data.capacity[key]}
                    defaultValue={data.defaults[key]}
                    required
                  />
                </label>
              ))}
            </details>
            <p>
              Disk space is used only as you fill it. You approve the workspace with your passkey before it is
              created.
            </p>
            <button
              className="setup-primary"
              disabled={busy || data.defaults.size_gib < 1 || data.workspace_status?.state === "unavailable"}
              type="submit"
            >
              {busy ? "Preparing…" : "Create workspace"}
            </button>
          </form>
        ) : step === "Start a task" ? (
          templateSuccess ? (
            <div role="status">
              <p>{message}</p>
              <div className="action-row">
                <a className="setup-primary" href="/approvals">
                  Review in Approvals
                </a>
                <button
                  type="button"
                  className="setup-secondary"
                  onClick={() => {
                    setTemplateSuccess(false);
                    setTemplateName("");
                  }}
                >
                  Create another template
                </button>
              </div>
            </div>
          ) : !Object.keys(data.templates).length ? (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void submitTemplate();
              }}
            >
              <p>
                Tasks run inside an existing workspace VM under your approved template. To start your first
                task, create a template below:
              </p>
              {message && <p role="alert">{message}</p>}
              <label htmlFor="start-task-node">Machine</label>
              <select
                id="start-task-node"
                value={selectedTemplateNode}
                onChange={(e) => {
                  setTemplateNode(e.target.value);
                  setTemplateWs("");
                }}
                disabled={busy}
                required
              >
                {machines.isPending && <option value="">Loading machines…</option>}
                {machines.isError && <option value="">Failed to load machines</option>}
                {nodes.length === 0 && <option value="">No machines available</option>}
                {nodes.length > 1 && <option value="">Select a machine</option>}
                {nodes.map((n) => (
                  <option key={n.node} value={n.node}>
                    {machineName(n.node)} ({n.node})
                  </option>
                ))}
              </select>

              <label htmlFor="start-task-workspace">Workspace</label>
              <select
                id="start-task-workspace"
                value={templateWs || (availableWorkspaces.length === 1 ? (availableWorkspaces[0] ?? "") : "")}
                onChange={(e) => setTemplateWs(e.target.value)}
                disabled={busy || !availableWorkspaces.length}
                required
              >
                {availableWorkspaces.length === 0 ? (
                  <option value="">No workspaces found on this machine</option>
                ) : (
                  <>
                    {availableWorkspaces.length > 1 && <option value="">Select an existing workspace</option>}
                    {availableWorkspaces.map((w) => (
                      <option key={w} value={w}>
                        {w}
                      </option>
                    ))}
                  </>
                )}
              </select>

              <label htmlFor="start-task-template-name">Template name</label>
              <input
                id="start-task-template-name"
                placeholder="e.g. coding"
                value={templateName}
                maxLength={40}
                required
                disabled={busy}
                aria-describedby={`start-task-template-rule${templateNameError ? " start-task-template-error" : ""}`}
                aria-invalid={Boolean(templateNameError)}
                onBlur={() => setTemplateNameTouched(true)}
                onChange={(e) => {
                  setTemplateName(e.target.value);
                  setTemplateNameTouched(true);
                }}
              />
              <small id="start-task-template-rule">{TEMPLATE_NAME_RULE}</small>
              {templateNameError && (
                <p
                  id="start-task-template-error"
                  role="alert"
                  className="text-xs text-destructive mt-1 font-medium"
                >
                  {templateNameError}
                </p>
              )}

              <p className="muted">
                Starting a task powers on the chosen workspace VM under this template. You give work to the
                assistant inside that workspace using a supported client (such as T3 Code or your connected
                client). It does not launch arbitrary commands or unapproved code.
              </p>

              <button
                className="setup-primary"
                type="submit"
                disabled={
                  busy ||
                  !selectedTemplateNode ||
                  !templateNameValidation.valid ||
                  !(templateWs || (availableWorkspaces.length === 1 ? (availableWorkspaces[0] ?? "") : "")) ||
                  !availableWorkspaces.includes(
                    templateWs || (availableWorkspaces.length === 1 ? (availableWorkspaces[0] ?? "") : ""),
                  )
                }
              >
                {busy ? "Preparing…" : "Prepare task template"}
              </button>
              {(!selectedTemplateNode ||
                !templateNameValidation.valid ||
                !availableWorkspaces.includes(
                  templateWs || (availableWorkspaces.length === 1 ? (availableWorkspaces[0] ?? "") : ""),
                )) && (
                <p className="text-xs text-muted-foreground mt-1" role="status">
                  {!selectedTemplateNode
                    ? "Select a machine first."
                    : !templateName
                      ? "Enter a template name to prepare a template change."
                      : !templateNameValidation.valid
                        ? `Cannot prepare: ${templateNameValidation.error}`
                        : !availableWorkspaces.includes(
                              templateWs ||
                                (availableWorkspaces.length === 1 ? (availableWorkspaces[0] ?? "") : ""),
                            )
                          ? "Select an existing workspace on this machine."
                          : null}
                </p>
              )}
            </form>
          ) : (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void submit(e.currentTarget);
              }}
            >
              <label htmlFor="select-task-template">
                Task
                <select id="select-task-template" name="template" required disabled={busy}>
                  {Object.entries(data.templates).map(([name, t]) => (
                    <option key={name} value={name}>
                      {name} (workspace {t.workspace})
                    </option>
                  ))}
                </select>
              </label>
              <p className="muted">
                Starting a task powers on the chosen workspace VM under this template. You give work to the
                assistant inside that workspace using a supported client (such as T3 Code or your connected
                client). Starting a task powers the VM; it does not complete tasks on its own.
              </p>
              {message && <p role="status">{message}</p>}
              <button className="setup-primary" type="submit" disabled={busy}>
                {busy ? "Starting…" : "Start a task"}
              </button>
              <a href="/settings#templates">Manage templates</a>
            </form>
          )
        ) : (
          <>
            {(step === "Connect ChatGPT" || step === "Turn on ChatGPT" || step === "Update ChatGPT") &&
              node && (
                <ChatGPT
                  key={`${node}-${step}`}
                  node={node}
                  done={data.chatgpt.state === "done"}
                  signedIn={data.chatgpt.state === "in progress"}
                  pending={data.chatgpt.approval_pending ?? false}
                  updateRequired={data.chatgpt.update_required ?? false}
                  autoStart
                />
              )}
            {step === "Connect GitHub" && node && <GitHubConnect node={node} status={data.github} />}
            {step === "Open in T3 Code" &&
              ((data.workspaces?.length ?? 0) ? (
                <>
                  {node && (
                    <ul className="workspace-start-list" aria-label="Workspaces for T3 Code">
                      {data.workspaces?.map((workspace) => (
                        <li key={workspace.name}>
                          <span>
                            {workspace.name}: {workspace.state || "Unknown state"}
                          </span>
                          {workspace.state !== "Running" && (
                            <span> Start it before connecting with T3 Code.</span>
                          )}
                          <WorkspaceAction node={node} name={workspace.name} state={workspace.state} />
                        </li>
                      ))}
                    </ul>
                  )}
                  {data.workspaces?.[0]?.name && (
                    <DesktopConnectionGuide workspaceName={data.workspaces[0].name} />
                  )}
                </>
              ) : (
                <p>Create a workspace first.</p>
              ))}
          </>
        )}
        {!compact && data?.chatgpt.state === "done" && (
          <div className="card assistant-setup-card mt-4 pt-3 border-t">
            <h3>Also: Set up the Assistant</h3>
            <AssistantSetupAction />
          </div>
        )}
        {message && !message.startsWith("Ready") && <p role="status">{message}</p>}
      </section>
    ) : null;
  return (
    <div id="start-work">
      {compact && (
        <div className="section-heading">
          <button type="button" onClick={() => open("New workspace")}>
            New workspace
          </button>
          {data && !Object.keys(data.templates).length ? (
            <a href="/settings">Set up in Settings</a>
          ) : (
            <button type="button" onClick={() => open("Start a task")}>
              Start a task
            </button>
          )}
        </div>
      )}
      {!compact && (
        <>
          <div className="section-heading">
            <h2>Start work</h2>
            {nodes.length > 1 && (
              <label className="machine-choice">
                Machine{" "}
                <select
                  value={node ?? ""}
                  onChange={(e) => {
                    setSelected(e.target.value);
                    setStep("");
                  }}
                >
                  {nodes.map((n) => (
                    <option key={n.node} value={n.node}>
                      {n.name}
                    </option>
                  ))}
                </select>
              </label>
            )}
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
        <p role="status">
          {machines.isPending || status[index]?.isPending
            ? "Checking setup…"
            : "Setup unavailable. Reconnect to the hub or provision a workspace pool on this machine."}
        </p>
      ) : (
        <>
          {compact ? (
            panel
          ) : (
            <Checklist data={data} action={open} onClose={() => setStep("")} active={step} panel={panel} />
          )}
        </>
      )}
    </div>
  );
}

export type LoginState = {
  state: "idle" | "waiting" | "verified" | "failed" | "expired";
  url?: string;
  code?: string;
  expires_in?: number;
  expires_at?: number;
};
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
          <button type="button" disabled={busy} onClick={() => act("start")}>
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
  signedIn = false,
  updateRequired = false,
  pending = false,
  autoStart = false,
}: {
  node: string;
  done: boolean;
  signedIn?: boolean;
  updateRequired?: boolean;
  pending?: boolean;
  autoStart?: boolean;
}) {
  // Keep device codes in component memory only, outside query caches and persistence.
  const [login, setLogin] = useState<LoginState>({ state: "idle" });
  const generation = useRef(0);
  const actionPending = useRef(false);
  const updateLogin = useCallback(
    (value: LoginState) =>
      setLogin(
        value.state === "waiting" && value.expires_at !== undefined && value.expires_at <= Date.now() / 1000
          ? { state: "expired" }
          : value,
      ),
    [],
  );
  useEffect(() => {
    if (login.state !== "waiting" || !login.code) return;
    const delay =
      login.expires_at === undefined ? (login.expires_in ?? 0) * 1000 : login.expires_at * 1000 - Date.now();
    const timer = setTimeout(() => setLogin({ state: "expired" }), Math.max(0, delay));
    return () => clearTimeout(timer);
  }, [login]);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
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
      setLogin({ state: "idle" });
      setBusy(true);
      setMessage("");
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
        setLogin({ state: "idle" });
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
    if (done || (signedIn && !signInAgain)) return;
    let live = true;
    const poll = async () => {
      if (actionPending.current) return;
      try {
        const version = generation.current;
        const value = (await request("GET", `${path}/model-login`)) as LoginState;
        if (live && version === generation.current) updateLogin(value);
      } catch {
        if (live) {
          setLogin({ state: "idle" });
          setMessage("Sign-in unavailable. Check your owner session and try again.");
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
        {!done && signInAgain && !message && <p>Sign in to ChatGPT to continue.</p>}
        {!done && signedIn && !signInAgain && (
          <p>
            {approvalReady
              ? "Waiting for your approval"
              : updateRequired
                ? "Review the route update and approve with your passkey."
                : "Signed in. Turn it on with your passkey."}
          </p>
        )}
      </div>
      {!done && approvalReady && <a href="/approvals">Review in Approvals</a>}
      {done ? (
        <LoginView login={login} done busy={busy} act={(action) => void act(action)} />
      ) : signedIn && !signInAgain ? (
        <>
          {!approvalReady && (
            <button type="button" disabled={busy} onClick={() => void act("enable")}>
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
