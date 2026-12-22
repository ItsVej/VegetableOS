import { useEffect, useState } from "react";
import { request } from "@/lib/api";
export type Routing = {
  enabled: boolean;
  subagents: boolean;
  ttl_minutes: number;
  rebind_on: "quota" | "any";
};
export function AccountRouting({
  settings,
  disabled,
  onSaved,
}: {
  settings: Routing;
  disabled: boolean;
  onSaved: () => Promise<unknown>;
}) {
  const [value, setValue] = useState(settings);
  useEffect(() => setValue(settings), [settings]);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  async function save(event: React.FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      const ttlValid =
        Number.isInteger(value.ttl_minutes) && value.ttl_minutes >= 1 && value.ttl_minutes <= 1440;
      const payload = {
        ...value,
        ttl_minutes: !value.enabled && !ttlValid ? settings.ttl_minutes : value.ttl_minutes,
      };
      const result = (await request("POST", "/owner/models/routing", payload)) as { active: boolean };
      await onSaved();
      setMessage(
        result.active ? "Routing settings saved." : "Saved. Applies when the provider connection starts.",
      );
    } catch {
      setMessage("Could not confirm routing settings. Refresh and try again after any sign-in finishes.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <details className="card models-card account-routing">
      <summary>
        <div>
          <h2>Account routing</h2>
          <span className="muted">
            {settings.enabled
              ? `Each conversation stays on one account for ${settings.ttl_minutes} min`
              : "Conversations share every account"}
          </span>
        </div>
      </summary>
      <p>
        New conversations share the available accounts. Session affinity keeps a conversation on one account
        to improve cache reuse. An unavailable account can still fail over.
      </p>
      <form onSubmit={(event) => void save(event)}>
        <fieldset disabled={disabled || busy}>
          <legend>Shared subscription accounts</legend>
          <label>
            <input
              type="checkbox"
              checked={value.enabled}
              onChange={(e) => setValue({ ...value, enabled: e.target.checked })}
            />
            Keep conversations on the same account
          </label>
          <label>
            <input
              type="checkbox"
              checked={value.subagents}
              disabled={!value.enabled}
              onChange={(e) => setValue({ ...value, subagents: e.target.checked })}
            />
            Subagents use their parent’s account
          </label>
          <label>
            Keep account binding (minutes)
            <input
              type="number"
              min={1}
              max={1440}
              required
              disabled={!value.enabled}
              value={Number.isNaN(value.ttl_minutes) ? "" : value.ttl_minutes}
              onChange={(e) => setValue({ ...value, ttl_minutes: e.target.valueAsNumber })}
            />
          </label>
          <p>This retains the account choice; it does not extend the provider’s prompt-cache lifetime.</p>
          <label>
            Move the conversation to a replacement account
            <select
              disabled={!value.enabled}
              value={value.rebind_on}
              onChange={(e) => setValue({ ...value, rebind_on: e.target.value as Routing["rebind_on"] })}
            >
              <option value="quota">After quota or account-access failures</option>
              <option value="any">After any account-attributed failure</option>
            </select>
          </label>
          <p>
            Temporary errors can use another account for that request. Changing these settings can reassign
            existing conversations.
          </p>
          <button type="submit">{busy ? "Saving…" : "Save routing settings"}</button>
        </fieldset>
      </form>
      {message && <p role="status">{message}</p>}
    </details>
  );
}
