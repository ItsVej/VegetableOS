import { createFileRoute } from "@tanstack/react-router";
import { ReplacePasskey } from "@/components/replace-passkey";
export const Route = createFileRoute("/help/passkey-replacement")({
  component: () => (
    <main className="settings-page">
      <header className="page-head">
        <h1>Passkey help</h1>
      </header>
      <ReplacePasskey />
      <a href="/settings/safety">Back to Safety &amp; account</a>
    </main>
  ),
});
