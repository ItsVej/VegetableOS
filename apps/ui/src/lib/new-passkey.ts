// `veg owner recover` prints this address: the hub then takes one code for a new passkey.
const NAME = "new-passkey";

export const replacingPasskey = () => new URLSearchParams(window.location.search).has(NAME);

export function passkeyReplaced() {
  if (replacingPasskey()) window.history.replaceState(null, "", window.location.pathname);
}
