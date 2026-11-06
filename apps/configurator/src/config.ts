import { passwordHash } from "./password";
import { encodeConfig, importHub, type Table, ValidationError } from "@vegetableos/install-config";
export async function buildConfig(
  data: FormData,
  { fleet, role, target, wifi }: { fleet: boolean; role: string; target: string; wifi: boolean },
): Promise<string> {
  const s = (k: string) => String(data.get(k) ?? "").trim(),
    n = (k: string) => {
      const value = Number(s(k));
      if (!s(k) || !Number.isSafeInteger(value)) throw new ValidationError(k, "Enter a whole number.");
      return value;
    };
  for (const key of [
    ...(target === "rule" ? ["min_size", "max_size"] : []),
    ...(fleet ? ["expires_at", "use_cap"] : []),
  ])
    n(key);
  const owner: Table = { ssh_keys: s("ssh_keys").split("\n").filter(Boolean) };
  if (s("username")) owner.username = s("username");
  const password = String(data.get("console_password") ?? "");
  if (password) {
    if (password !== data.get("console_password_confirm"))
      throw new ValidationError("console_password", "Passwords differ.");
    owner.password_hash = await passwordHash(password);
  }
  if (s("github")) owner.github = s("github");
  let installTarget: unknown = "blank";
  if (target === "serial") installTarget = { serial: s("serial") };
  if (target !== "blank" && s("erase") !== "ERASE")
    throw new ValidationError("erase", "Type ERASE to confirm destructive target selection.");
  if (target === "largest")
    installTarget = { version: 1, largest: "internal-ssd", wipe: data.get("wipe") === "on" };
  if (target === "rule")
    installTarget = {
      rule: { bus: s("bus"), min_size: n("min_size"), max_size: n("max_size"), model: s("model") },
      wipe: data.get("wipe") === "on",
    };
  const network = wifi ? { wifi: { ssid: s("ssid"), passphrase: String(data.get("passphrase") ?? "") } } : {};
  const profile: Table = { owner, install: { target: installTarget }, network };
  const hubFile = data.get("hub_block");
  let hub: Table | undefined;
  if (hubFile instanceof File && hubFile.size) {
    if (hubFile.size > 1024 * 1024) throw new ValidationError("hub_block", "Hub block exceeds 1 MiB.");
    hub = importHub(await hubFile.text(), fleet ? s("fleet_id") : undefined);
  }
  if (fleet) {
    profile.id = s("fleet_id");
    profile.naming = { prefix: s("prefix") || "veg" };
    if (s("cose_key"))
      profile.owner_passkey = { cose_key: s("cose_key"), rp_id: s("rp_id"), origin: s("origin") };
    if (s("overrides")) {
      try {
        profile.overrides = JSON.parse(s("overrides"));
      } catch {
        throw new ValidationError("overrides", "Check per-machine overrides JSON.");
      }
    }
    if (!hub)
      throw new ValidationError(
        "hub_block",
        "Import the hub block from veg cloudflare setup for unclaimed fleet media.",
      );
    return encodeConfig({
      version: 2,
      fleet: profile,
      join: { secret: s("join_secret"), expires_at: n("expires_at"), use_cap: n("use_cap") },
      hub,
    });
  }
  const c: Table = { version: 1, ...profile, machine: { hostname: s("hostname"), role } };
  if (hub) c.cloudflare = hub;
  if (role === "node")
    c.adoption = { hub: s("adoption_hub"), pairing_secret: String(data.get("pairing_secret") ?? "") };
  return encodeConfig(c);
}
