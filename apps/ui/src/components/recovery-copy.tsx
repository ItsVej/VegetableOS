import { useQuery } from "@tanstack/react-query";
import { ago } from "@/lib/age";
import { api } from "@/lib/api";
import type { paths } from "@/lib/api.gen";

type Recovery = paths["/owner/recovery"]["get"]["responses"]["200"]["content"]["application/json"];
/** Whether this hub could come back if its disk died today. */
export function RecoveryCopy() {
  const recovery = useQuery({
    queryKey: ["recovery"],
    queryFn: () => api.get("/owner/recovery") as Promise<Recovery>,
    refetchInterval: 60000,
  });
  const { saved_at: saved, held_by: heldBy = [], problem } = recovery.data ?? ({} as Partial<Recovery>);
  const keepers = heldBy.length === 1 ? "One other machine keeps" : `${heldBy.length} other machines keep`;
  return (
    <section>
      <h2>Recovery</h2>
      {recovery.isPending ? (
        <p>Checking the recovery copy…</p>
      ) : recovery.isError ? (
        <p role="alert">Canopy can’t check the recovery copy right now.</p>
      ) : saved == null ? (
        problem ? (
          <p role="alert">The hub can’t make a recovery copy of itself: {problem}. It keeps trying.</p>
        ) : (
          <>
            <p>
              If this hub’s disk died today, you would have to set up your fleet again. A recovery code
              changes that: it brings the hub back, and your other machines and their workspaces carry on.
            </p>
            <p>
              Make one on the computer you prepared the installer on: <code>veg recover code</code>
            </p>
          </>
        )
      ) : (
        <>
          <p>
            {heldBy.length > 0
              ? `If this hub’s disk dies, your recovery code brings it back. ${keepers} an encrypted copy, last saved ${ago(saved * 1000, Date.now())}.`
              : "No other machine keeps this hub’s recovery copy yet. Download one and store it away from this hub. Only your recovery code opens it."}{" "}
            <a
              href="https://github.com/ItsVej/VegetableOS/blob/master/docs/when-the-hub-is-down.md"
              target="_blank"
              rel="noopener noreferrer"
            >
              What to do if the hub’s disk dies
            </a>
          </p>
          {problem && <p role="alert">The hub couldn’t save a newer copy: {problem}. It keeps trying.</p>}
          <p>
            <a href="/owner/recovery/copy" download>
              Download the encrypted copy
            </a>
          </p>
        </>
      )}
    </section>
  );
}
