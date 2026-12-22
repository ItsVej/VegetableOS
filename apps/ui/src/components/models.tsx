import { AccountRouting, type Routing } from "./account-routing";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import { startWorkQuery, useMachines } from "@/lib/machines";
import { ProviderLogin } from "./provider-login";
import { ChatGPT, type Setup } from "./start-work";

type Inventory = {
  routing?: Routing;
  accounts: { provider: string; name: string; health?: string; quota?: string }[];
  models: string[];
  models_available: boolean;
};
const providers: Record<string, string> = {
  codex: "ChatGPT / Codex",
  claude: "Claude",
  antigravity: "Antigravity",
  kimi: "Kimi",
  "kimi-ai": "Kimi AI",
  xai: "xAI",
  meta: "Meta",
  opencode: "OpenCode Console",
  "opencode-go": "OpenCode Go",
};
export function Models() {
  const machines = useMachines();
  const hub = machines.data?.find((machine) => machine.role === "hub");
  const route = useQuery({ ...startWorkQuery(hub?.node ?? ""), enabled: !!hub });
  const inventory = useQuery({
    queryKey: ["models"],
    queryFn: async () => {
      const value = (await request("GET", "/owner/models")) as Inventory;
      if (!Array.isArray(value?.accounts) || !Array.isArray(value?.models))
        throw new Error("Accounts unavailable");
      return value;
    },
    refetchInterval: 30000,
    retry: false,
  });
  const [busy, setBusy] = useState(false);
  const [loginBusy, setLoginBusy] = useState(false);
  const [provider, setProvider] = useState("codex");
  const [message, setMessage] = useState("");
  async function remove() {
    setBusy(true);
    setMessage("");
    try {
      await request("POST", "/owner/models/remove");
      await Promise.all([inventory.refetch(), route.refetch()]);
      setMessage(
        "Signed out. Model requests are paused. Sign in again, then turn the model route back on with your passkey.",
      );
    } catch {
      setMessage("Sign-out unavailable. Try again after any active sign-in finishes.");
    } finally {
      setBusy(false);
    }
  }
  const data = inventory.data;
  const refreshError = inventory.isError || route.isError || machines.isError;
  return (
    <div>
      <header className="page-head">
        <div>
          <h1 id="models-title">Models</h1>
          <p className="subtitle">
            Provider accounts stay on your hub. Turning on a model route needs your passkey.
          </p>
        </div>
      </header>
      {route.data?.chatgpt?.state === "done" && route.data.workspaces?.length === 0 && (
        // First run: the account is connected and nothing has been created yet. Point the way back.
        <p className="next-step">
          <span>Your account is connected. Next, create your first workspace.</span>
          <a className="button-primary" href="/workspaces">
            Create a workspace
          </a>
        </p>
      )}
      {refreshError && (
        <p className="notice" role="status">
          {(inventory.isError && !data) ||
          (route.isError && !route.data) ||
          (machines.isError && !machines.data)
            ? "Model information could not be loaded. Try again to check your accounts and route."
            : "Some information could not be refreshed; current state may be stale."}{" "}
          <button
            type="button"
            onClick={() => {
              void inventory.refetch();
              void machines.refetch();
              if (hub) void route.refetch();
            }}
          >
            Try again
          </button>
        </p>
      )}
      <section className="card models-card" aria-labelledby="accounts-title">
        <h2 id="accounts-title">Connected accounts</h2>
        {inventory.isError && !data ? (
          <p>Account status is unknown.</p>
        ) : !data ? (
          <p>Loading accounts…</p>
        ) : data.accounts.length ? (
          <ul className="models-list">
            {data.accounts.map((account) => (
              <li key={`${account.provider}-${account.name}`}>
                <strong>{account.name}</strong>
                <span className="account-meta">
                  {providers[account.provider] ?? account.provider}
                  {account.quota && ` · ${account.quota}`}
                </span>
                <span className="account-pills">
                  {account.health && (
                    <span
                      className={`state-pill ${account.health === "ok" ? "state-online" : "state-awaiting"}`}
                    >
                      <span className="state-dot" aria-hidden="true" />
                      {account.health === "ok" ? "Healthy" : `Health: ${account.health}`}
                    </span>
                  )}
                  {account.provider === "codex" && (
                    <span className="state-pill">
                      ChatGPT route{" "}
                      {route.isLoading
                        ? "checking"
                        : route.isError || !route.data?.chatgpt
                          ? "unknown"
                          : route.data.chatgpt.state === "done"
                            ? "on"
                            : route.data.chatgpt.state === "unavailable"
                              ? "unavailable"
                              : "off"}
                    </span>
                  )}
                </span>
              </li>
            ))}
          </ul>
        ) : (
          <p>No accounts connected.</p>
        )}
        {data && data.accounts.length > 0 && (
          <div>
            <p className="muted">
              Signing out pauses model requests. Sign in again and approve the route with your passkey to
              resume.
            </p>
            <button type="button" disabled={busy || loginBusy} onClick={() => void remove()}>
              Sign out all provider accounts
            </button>
          </div>
        )}
        {message && <p role="status">{message}</p>}
      </section>
      <section className="card models-card" aria-labelledby="route-title">
        <h2 id="route-title">Connect a provider</h2>
        {machines.isPending ? (
          <p>Checking for your hub…</p>
        ) : machines.isError && !machines.data ? (
          <p>Hub status is unknown.</p>
        ) : !hub ? (
          <p>No hub found. Connect a hub to manage model accounts.</p>
        ) : (
          <>
            <label>
              Provider{" "}
              <select
                value={provider}
                disabled={loginBusy || busy}
                onChange={(e) => setProvider(e.target.value)}
              >
                {Object.entries(providers).map(([id, name]) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
            </label>
            {provider === "opencode" || provider === "opencode-go" ? (
              <OpenCodeKey
                node={hub.node}
                provider={provider}
                configured={data?.accounts.some((account) => account.provider === provider) ?? false}
                onSaved={() => {
                  void inventory.refetch();
                  void route.refetch();
                }}
              />
            ) : provider === "codex" ? (
              <ChatGPT
                node={hub.node}
                done={false}
                requireCodexLogin
                signedIn={data?.accounts.some((account) => account.provider === "codex") ?? false}
                routeActive={!route.isError && route.data?.chatgpt?.state === "done"}
                routeKnown={!route.isError && !!route.data?.chatgpt}
                onVerified={() => {
                  void inventory.refetch();
                  void route.refetch();
                }}
                onLoginBusyChange={setLoginBusy}
              />
            ) : (
              <ProviderLogin
                key={provider}
                node={hub.node}
                provider={provider}
                providerName={providers[provider] ?? provider}
                onConnected={() => void inventory.refetch()}
                onLoginBusyChange={setLoginBusy}
              />
            )}
            <details>
              <summary>Provider availability</summary>
              <p>
                Gemini and Qwen subscription sign-in are unavailable in the pinned adapter. Devin’s manual
                flow needs a separate reviewed integration. Other signed-in providers are account-only until
                their model routes are enabled.
              </p>
            </details>
          </>
        )}
      </section>
      {data?.routing && (
        <AccountRouting
          settings={data.routing}
          disabled={busy || loginBusy}
          onSaved={() => inventory.refetch()}
        />
      )}
      <section className="card models-card">
        <h2>Models offered by your hub</h2>
        <p className="muted">This list does not confirm that a route works.</p>
        {!data ? (
          <p>{inventory.isError ? "Model availability is unknown." : "Loading models…"}</p>
        ) : data.models_available ? (
          data.models.length ? (
            <ul className="models-list model-chips">
              {data.models.map((model) => (
                <li key={model}>{model}</li>
              ))}
            </ul>
          ) : (
            <p>No models reported.</p>
          )
        ) : (
          <p>Model availability is not reported by the hub.</p>
        )}
      </section>
      <section className="card models-card">
        <h2>Workspace agents</h2>
        {!hub ? (
          <p>Connect a hub to check workspace delivery.</p>
        ) : route.isError ? (
          <p>Workspace delivery could not be loaded.</p>
        ) : !route.data ? (
          <p>Checking workspace delivery…</p>
        ) : route.data.workspaces?.length ? (
          <ul className="models-list agent-rows">
            {route.data.workspaces.map((w) => {
              const agents = [
                ["Claude Code", w.claude_delivery],
                ["Grok", w.grok_delivery],
                ["Antigravity", w.antigravity_delivery],
                ["Muse Code", w.muse_delivery],
              ] as const;
              const unchecked = agents.every(([, state]) => state !== "ready" && state !== "unavailable");
              return (
                <li key={w.name}>
                  <strong>{w.name}</strong>
                  {unchecked ? (
                    <span className="agents-unchecked">
                      {agents.length} agents · not yet checked. Starting the workspace checks them.
                    </span>
                  ) : (
                    agents.map(([label, state]) => (
                      <span key={label} data-state={state ?? "unchecked"}>
                        {label}:{" "}
                        {state === "ready"
                          ? "Ready"
                          : state === "unavailable"
                            ? "Unavailable"
                            : "Not yet checked"}
                      </span>
                    ))
                  )}
                </li>
              );
            })}
          </ul>
        ) : (
          <p>No workspace delivery reported.</p>
        )}
      </section>
    </div>
  );
}

function OpenCodeKey({
  node,
  provider,
  configured,
  onSaved,
}: {
  node: string;
  provider: string;
  configured: boolean;
  onSaved: () => void;
}) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  async function save(value: string) {
    setBusy(true);
    setStatus("");
    setKey("");
    try {
      await request("POST", `/owner/nodes/${encodeURIComponent(node)}/model-key`, {
        provider,
        api_key: value,
      });
      setStatus(
        (value
          ? "Key saved on your hub. OpenCode checks entitlement when you use a model."
          : provider === "opencode"
            ? "Free OpenCode models connected; Console credits are disabled."
            : "OpenCode Go key removed.") +
          " Restart the OpenCode provider in T3 Code to refresh its models. First-time connection setup still needs your passkey.",
      );
      onSaved();
    } catch {
      setStatus("Could not save the key. Try again after any provider sign-in finishes.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void save(key);
      }}
    >
      <p>
        {provider === "opencode-go"
          ? "Use your OpenCode Go subscription key. There is no fallback to pay-as-you-go credits."
          : "Free OpenCode models need no key. Add a Console key only to use your pay-as-you-go credits."}{" "}
        Keys stay on the hub.
      </p>
      <label>
        OpenCode API key
        <input type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
      </label>
      <button type="submit" disabled={busy || !key}>
        {busy ? "Saving…" : "Save OpenCode key"}
      </button>
      {(provider === "opencode" || configured) && (
        <button type="button" disabled={busy} onClick={() => void save("")}>
          {provider === "opencode"
            ? configured
              ? "Remove key; use free models"
              : "Connect free models"
            : "Remove OpenCode Go key"}
        </button>
      )}
      <p role="status">{status}</p>
    </form>
  );
}
