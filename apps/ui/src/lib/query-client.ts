import { QueryClient } from "@tanstack/react-query";

/**
 * One place for how Canopy asks the hub. Requests are sent even when the browser believes it is
 * offline, so a lost connection fails loudly instead of pausing with old data on screen. Nothing is
 * retried here: request() asks once more for a read that was cut off, and every request already
 * times out and reports to the hub link.
 */
export function createQueryClient() {
  return new QueryClient({
    defaultOptions: {
      queries: {
        networkMode: "always",
        retry: false,
        refetchOnWindowFocus: true,
        refetchOnReconnect: true,
        staleTime: 0,
      },
      mutations: { networkMode: "always", retry: false },
    },
  });
}
