import { useEffect, useRef, useState } from "react";
import { request } from "@/lib/api";

type Login = { state: string; url?: string; code?: string; callback?: boolean };
export function ProviderLogin({
  node,
  provider,
  providerName,
  modelsOn = false,
  onConnected,
  onLoginBusyChange,
}: {
  node: string;
  provider: string;
  providerName: string;
  /** Models are already on: a new account needs nothing more. */
  modelsOn?: boolean;
  onConnected: () => void;
  onLoginBusyChange?: (busy: boolean) => void;
}) {
  const [login, setLogin] = useState<Login>({ state: "idle" });
  const [callback, setCallback] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [pollMessage, setPollMessage] = useState("");
  useEffect(() => {
    onLoginBusyChange?.(busy || login.state === "waiting");
  }, [busy, login.state, onLoginBusyChange]);
  useEffect(() => () => onLoginBusyChange?.(false), [onLoginBusyChange]);
  const connectedCallback = useRef(onConnected);
  connectedCallback.current = onConnected;
  useEffect(() => {
    if (login.state === "verified") connectedCallback.current();
  }, [login.state]);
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
          setPollMessage("");
        },
        () => {
          if (mounted) setPollMessage("Sign-in temporarily unavailable.");
        },
      );
    }, 2000);
    return () => {
      mounted = false;
      clearInterval(timer);
    };
  }, [login.state, path]);
  async function act(action: "start" | "cancel" | "callback") {
    setBusy(true);
    setMessage("");
    setPollMessage("");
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
      <button
        className="model-primary"
        type="button"
        disabled={busy || login.state === "waiting"}
        onClick={() => void act("start")}
      >
        Sign in to {providerName}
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
      {login.state === "verified" && (
        <p>{modelsOn ? "Signed in." : "Signed in. Turn on models under Connected accounts, above."}</p>
      )}
      {["failed", "expired"].includes(login.state) && <p>Sign-in {login.state}. Start again.</p>}
      {message && <p role="status">{message}</p>}
      {pollMessage && <p role="status">{pollMessage}</p>}
    </div>
  );
}
