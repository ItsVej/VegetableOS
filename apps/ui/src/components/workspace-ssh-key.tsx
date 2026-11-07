import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";

export function WorkspaceSSHKey() {
  const [message, setMessage] = useState("");
  const key = useQuery({
    queryKey: ["workspace-ssh-key"],
    queryFn: async () => (await request("GET", "/owner/workspace-ssh-key")) as { public_key: string },
    staleTime: Infinity,
    retry: false,
  });
  async function copy() {
    try {
      await navigator.clipboard.writeText(key.data?.public_key ?? "");
      setMessage("Public key copied.");
    } catch {
      setMessage("Select the public key below and copy it.");
    }
  }
  return (
    <section className="panel" aria-labelledby="workspace-ssh-key-title" id="ssh-key">
      <h2 id="workspace-ssh-key-title">Workspace SSH key</h2>
      <p>One VegetableOS identity, installed automatically in every workspace.</p>
      <p>
        Add this public key to GitHub in Settings → SSH and GPG keys → New SSH key, or use a read-only deploy
        key on a repository. Every workspace can use the repository permissions you grant this key.
      </p>
      {key.isPending && <p role="status">Loading public key…</p>}
      {key.isError && (
        <p role="alert">
          Public key unavailable.{" "}
          <button type="button" onClick={() => void key.refetch()}>
            Retry
          </button>
        </p>
      )}
      {key.data && (
        <>
          <label htmlFor="workspace-ssh-public-key">VegetableOS SSH public key</label>
          <textarea
            id="workspace-ssh-public-key"
            className="mono"
            rows={3}
            readOnly
            value={key.data.public_key}
          />
          <button type="button" onClick={() => void copy()}>
            Copy public key
          </button>
          <p>In a workspace terminal:</p>
          <pre>
            <code>cd /workspace{String.fromCharCode(10)}git clone git@github.com:OWNER/REPO.git</code>
          </pre>
        </>
      )}
      {message && <p role="status">{message}</p>}
    </section>
  );
}
