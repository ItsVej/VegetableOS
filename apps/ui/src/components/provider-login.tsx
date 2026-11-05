import { useEffect, useState } from "react";
import { request } from "@/lib/api";

type Login = { state: string; url?: string; code?: string; callback?: boolean };
const providers = ["codex", "claude", "antigravity", "kimi", "kimi-ai", "xai", "meta"];
export function ProviderLogin({ node, onConnected }: { node: string; onConnected: () => void }) {
  const [provider, setProvider] = useState("claude");
  const [login, setLogin] = useState<Login>({ state: "idle" });
  const [callback, setCallback] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const path = `/owner/nodes/${encodeURIComponent(node)}/model-login`;
  useEffect(() => {
    if (login.state !== "waiting") return;
    let mounted = true;
    const timer = setInterval(() => {
      void request("GET", path).then(
        (value) => {
          if (!mounted) return;
          const result = value as Login;
          setLogin(result);
          if (result.state === "verified") onConnected();
        },
        () => {
          if (mounted) setMessage("Sign-in temporarily unavailable.");
        },
      );
    }, 2000);
    return () => {
      mounted = false;
      clearInterval(timer);
    };
  }, [login.state, path, onConnected]);
  async function act(action: "start" | "cancel" | "callback") {
    setBusy(true);
    setMessage("");
    const pasted = callback;
    setCallback("");
    try {
      const suffix = action === "start" ? `?provider=${provider}` : `/${action}`;
      setLogin(
        (await request("POST", path + suffix, action === "callback" ? { url: pasted } : undefined)) as Login,
      );
    } catch {
      setMessage("Sign-in unavailable. Check the hub and try again.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <div>
      <label>
        Provider{" "}
        <select
          aria-label="Provider"
          value={provider}
          disabled={busy || login.state === "waiting"}
          onChange={(e) => setProvider(e.target.value)}
        >
          {providers.map((p) => (
            <option key={p} value={p}>
              {p === "codex" ? "ChatGPT / Codex" : p}
            </option>
          ))}
        </select>
      </label>
      <button type="button" disabled={busy || login.state === "waiting"} onClick={() => void act("start")}>
        Sign in provider
      </button>
      {login.state === "waiting" && (
        <div>
          {login.url && (
            <a href={login.url} target="_blank" rel="noreferrer">
              Open provider sign-in
            </a>
          )}
          {login.code && (
            <p>
              Enter code: <code>{login.code}</code>
            </p>
          )}
          {login.callback && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void act("callback");
              }}
            >
              <label>
                After consent, paste the final localhost callback URL
                <input
                  aria-label="Callback URL"
                  value={callback}
                  onChange={(e) => setCallback(e.target.value)}
                  autoComplete="off"
                  spellCheck={false}
                />
              </label>
              <button type="submit" disabled={busy || !callback}>
                Complete sign-in
              </button>
            </form>
          )}
          <button type="button" disabled={busy} onClick={() => void act("cancel")}>
            Cancel provider sign-in
          </button>
        </div>
      )}
      {login.state === "verified" && <p>Signed in. Model-route enablement still requires your passkey.</p>}
      {["failed", "expired"].includes(login.state) && <p>Sign-in {login.state}. Start again.</p>}
      {message && <p role="status">{message}</p>}
      <p>
        Gemini and Qwen subscription sign-in are unavailable in the pinned adapter. Devin’s manual flow needs
        a separate reviewed integration. Other signed-in providers are account-only until their model routes
        are enabled.
      </p>
    </div>
  );
}
