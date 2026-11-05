import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import { useMachines } from "@/lib/machines";
import { ChatGPT, type Setup } from "./start-work";

type Inventory = {
  accounts: { provider: string; name: string }[];
  models: string[];
  models_available: boolean;
};
export function Models() {
  const machines = useMachines();
  const hub = machines.data?.find((machine) => machine.role === "hub");
  const route = useQuery({
    queryKey: ["start-work", hub?.node],
    enabled: !!hub,
    queryFn: () =>
      request("GET", `/owner/nodes/${encodeURIComponent(hub?.node ?? "")}/start-work`) as Promise<
        Partial<Setup>
      >,
    refetchInterval: 30000,
  });
  const inventory = useQuery({
    queryKey: ["models"],
    queryFn: async () => {
      const value = (await request("GET", "/owner/models")) as Inventory;
      if (!Array.isArray(value?.accounts) || !Array.isArray(value?.models))
        throw new Error("Accounts unavailable");
      return value;
    },
    refetchInterval: 30000,
  });
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  async function remove() {
    setBusy(true);
    setMessage("");
    try {
      await request("POST", "/owner/models/remove");
      await inventory.refetch();
      setMessage(
        "Signed out. Model requests are paused. Sign in again, then turn ChatGPT back on with your passkey.",
      );
    } catch {
      setMessage("Sign-out unavailable. Try again after any active sign-in finishes.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <section aria-labelledby="models-title">
      <h2 id="models-title">Models</h2>
      <p>
        Provider accounts stay on your hub. Sign-in and sign-out use your owner session. Turning on a model
        route still needs your passkey.
      </p>
      <p>ChatGPT is the provider enabled for this beta.</p>
      {inventory.isError && (
        <p role="status">Account list temporarily unavailable. It refreshes after sign-in finishes.</p>
      )}
      {inventory.data?.accounts.map((account) => (
        <p key={account.name}>{account.name}</p>
      ))}
      {inventory.data?.accounts.length === 0 && <p>No accounts connected.</p>}
      {hub && (
        <ChatGPT
          node={hub.node}
          done={false}
          signedIn={!!inventory.data?.accounts.length}
          routeActive={route.data?.chatgpt?.state === "done"}
        />
      )}
      {!!inventory.data?.accounts.length && (
        <button type="button" disabled={busy} onClick={() => void remove()}>
          Sign out ChatGPT accounts
        </button>
      )}
      {message && <p role="status">{message}</p>}
      <h3>Models offered by your hub account</h3>
      <p>Workspaces currently use gpt-6.1-sol through the broker.</p>
      {inventory.data?.models_available ? (
        <ul>
          {inventory.data.models.map((model) => (
            <li key={model}>{model}</li>
          ))}
        </ul>
      ) : (
        <p>Models are available when the hub model service is running.</p>
      )}
    </section>
  );
}
