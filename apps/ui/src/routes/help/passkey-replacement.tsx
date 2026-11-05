import { createFileRoute } from "@tanstack/react-router";
export const Route = createFileRoute("/help/passkey-replacement")({
  component: () => (
    <main className="settings-page passkey-help">
      <h1>Replace my passkey</h1>
      <section className="passkey-procedure" aria-label="Passkey replacement procedure">
        <p>
          Keep your current passkey until replacement is complete. There is no guided replacement command in
          this version. A trusted operator must use the existing node library from a local console.
        </p>
        <ol className="plain-list">
          <li>Get trusted local access to each machine. Keep your current passkey available.</li>
          <li>Create the replacement passkey using a registration request from that machine.</li>
          <li>
            Have the machine prepare an approval for that exact replacement. Review it and sign with your
            current passkey.
          </li>
          <li>
            Finish registration on the machine. It checks the signed approval and replaces its pinned key in
            one transaction.
          </li>
        </ol>
        <p>
          A sign-in, setup code or unsigned console command cannot replace the pinned key. Replays remain
          blocked. A guided fleet replacement flow is a separate follow-up.
        </p>
        <details>
          <summary>Library procedure for the trusted operator</summary>
          <p>
            Use <code>Store::registration_start</code>, then <code>Store::rotation_operation</code> with the
            new registration response. Sign that operation with the current passkey. Pass the new registration
            and the signed operation to <code>Store::registration_finish</code>. The bootstrap CLI does not
            expose this replacement flow.
          </p>
        </details>
        <a href="/settings/safety">Back to Safety &amp; account</a>
      </section>
    </main>
  ),
});
