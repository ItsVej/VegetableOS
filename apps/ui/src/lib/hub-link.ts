// What Canopy knows about its connection to the hub, kept outside the query cache so that every
// request reports to it and no screen has to remember to.
import { useSyncExternalStore } from "react";

export type HubLink = {
  /** When the hub last answered anything, in epoch milliseconds. 0: not yet. */
  answeredAt: number;
  /** When requests began failing with no answer since. 0: the last request was answered. */
  failingSince: number;
  /** A sign-in page answered in the hub's place: the session in front of the hub has ended. */
  signedOut?: boolean;
};
let link: HubLink = { answeredAt: 0, failingSince: 0 };
const listeners = new Set<() => void>();
const publish = (next: HubLink) => {
  link = next;
  for (const listener of listeners) listener();
};

export const hubAnswered = (now = Date.now()) => publish({ answeredAt: now, failingSince: 0 });
export const hubSilent = (now = Date.now()) => {
  if (!link.failingSince) publish({ ...link, failingSince: now });
};
export const hubSignedOut = (now = Date.now()) => {
  if (!link.signedOut) publish({ ...link, failingSince: link.failingSince || now, signedOut: true });
};
export const resetHubLinkForTests = () => publish({ answeredAt: 0, failingSince: 0 });
export const hubLinkForTests = () => link;

export function useHubLink(): HubLink {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => link,
  );
}

/**
 * Whether what is on screen may no longer be true. Every screen polls and every request times
 * out, so a hub that hangs, vanishes or hides behind a proxy error ends up here within seconds.
 */
export const hubStale = (state: HubLink) => state.failingSince > 0;
