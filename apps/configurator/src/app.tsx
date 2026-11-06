import { configPartition, ValidationError } from "@vegetableos/install-config";
import { locate, type OutputFile, personalize } from "@vegetableos/install-config/media";
import { createContext, useContext, useEffect, useRef, useState } from "react";
import pinnedKeys from "../../../releases/keys.json";
import { buildConfig } from "./config";
import { type ReleaseKey, ReleaseVerificationError, verifyRelease } from "./release";

const Errors = createContext<Record<string, string>>({});
function Field({
  name,
  label,
  help,
  type = "text",
  required = false,
  defaultValue,
  onChange,
}: {
  name: string;
  label: string;
  help: string;
  type?: string;
  required?: boolean;
  defaultValue?: string;
  onChange?: (e: React.ChangeEvent<HTMLInputElement>) => void;
}) {
  const errors = useContext(Errors);
  return (
    <>
      <label htmlFor={name}>
        {label}
        <input
          id={name}
          name={name}
          defaultValue={defaultValue}
          type={type}
          step={type === "number" ? 1 : undefined}
          required={required}
          autoComplete="off"
          aria-invalid={!!errors[name]}
          aria-describedby={`${name}-help ${name}-error`}
          onChange={onChange}
        />
      </label>
      <small id={`${name}-help`}>{help}</small>
      <small id={`${name}-error`}>{errors[name]}</small>
    </>
  );
}
/** Where an error with no field of its own is reported. */
export function fallbackFields(configImported: boolean, overrides: string): string[] {
  if (configImported) return ["config"];
  if (overrides.trim()) return ["overrides"];
  return [];
}
/**
 * Focus moves only after React has committed busy=false: a control inside a disabled
 * fieldset cannot take focus, and an animation frame may run before that commit.
 * Each request is applied exactly once, so later busy cycles never pull focus back.
 */
export function useFocusWhenIdle(busy: boolean): (id: string) => void {
  const [request, setRequest] = useState<{ id: string; seq: number }>();
  const applied = useRef(0);
  useEffect(() => {
    if (busy || !request || request.seq === applied.current) return;
    applied.current = request.seq;
    document.getElementById(request.id)?.focus();
  }, [busy, request]);
  return (id: string) => setRequest((r) => ({ id, seq: (r?.seq ?? 0) + 1 }));
}

export function App({
  releaseKeys = pinnedKeys,
  initialVerifiedRelease,
}: {
  releaseKeys?: ReleaseKey[];
  initialVerifiedRelease?: { version: string; isoName: string };
}) {
  const [fleet, setFleet] = useState(false),
    [role, setRole] = useState("hub"),
    [target, setTarget] = useState("blank");
  const [wifi, setWifi] = useState(false),
    [busy, setBusy] = useState(false),
    [status, setStatus] = useState(""),
    [error, setError] = useState("");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [prepared, setPrepared] = useState<{ iso: File; config: string } | undefined>();
  const focusAfterRender = useFocusWhenIdle(busy);
  const [verifiedRelease, setVerifiedRelease] = useState<{ version: string; isoName: string } | undefined>(
    initialVerifiedRelease,
  );
  const [progress, setProgress] = useState(0);
  const [showConfig, setShowConfig] = useState(false);
  const cancel = useRef<AbortController | null>(null);
  const [result, setResult] = useState<string>();
  const form = useRef<HTMLFormElement>(null);

  function handleReleaseFileChange() {
    setVerifiedRelease(undefined);
    setPrepared(undefined);
    setResult(undefined);
    setStatus("");
  }

  function handleFormChange(event: React.FormEvent<HTMLFormElement>) {
    const target = event.target as HTMLElement;
    const name = target?.getAttribute("name") || target?.id;
    if (name === "iso" || name === "manifest" || name === "signature") {
      setVerifiedRelease(undefined);
    }
    setPrepared(undefined);
    setResult(undefined);
  }

  async function verifyReleaseAssets() {
    if (!form.current) return;
    setError("");
    setErrors({});
    setStatus("Verifying release ISO, manifest, and signature…");
    const data = new FormData(form.current);
    const iso = data.get("iso");
    const manifest = data.get("manifest");
    const signature = data.get("signature");
    setBusy(true);
    try {
      if (!(iso instanceof File) || !iso.size) throw new ValidationError("iso");
      if (!(manifest instanceof File) || !manifest.size)
        throw new ReleaseVerificationError("manifest", "Invalid release manifest");
      if (!(signature instanceof File) || !signature.size)
        throw new ReleaseVerificationError("signature", "Release signature refused");
      const version = await verifyRelease(releaseKeys, iso, manifest, signature);
      try {
        await locate(iso);
      } catch {
        throw new ValidationError("iso");
      }
      setVerifiedRelease({ version, isoName: iso.name });
      setStatus(`Release ${version} verified successfully! Authentic signature and ISO checksum matched.`);
      focusAfterRender("personalisation-heading");
    } catch (error) {
      setVerifiedRelease(undefined);
      report(error);
      setStatus("");
    } finally {
      setBusy(false);
    }
  }
  function report(error: unknown) {
    if (error instanceof ReleaseVerificationError) {
      setErrors({ [error.field]: error.message });
      setError(error.message);
      focusAfterRender(error.field);
      return;
    }
    const mappings: Record<string, string[]> = {
      machine: ["hostname"],
      owner: ["ssh_keys"],
      "owner.ssh_keys": ["ssh_keys"],
      "owner.github": ["github"],
      "fleet.id": ["fleet_id"],
      "fleet.naming": ["prefix"],
      "fleet.naming.prefix": ["prefix"],
      "join.secret": ["join_secret"],
      "join.expires_at": ["expires_at"],
      "join.use_cap": ["use_cap"],
      join: ["join_secret", "expires_at", "use_cap"],
      "fleet.owner_passkey": ["cose_key", "rp_id", "origin"],
      "fleet.owner_passkey.origin": ["origin"],
      "fleet.overrides": ["overrides"],
      "adoption.hub": ["adoption_hub"],
      "adoption.pairing_secret": ["pairing_secret"],
      adoption: ["adoption_hub", "pairing_secret"],
      "hub block": ["hub_block"],
      "hub credentials": ["hub_block"],
      "hub block syntax": ["hub_block"],
      "hub block fleet ID": ["hub_block"],
      "hub/claim (exactly one required)": ["hub_block"],
      cloudflare: ["hub_block"],
      "network.wifi.ssid": ["ssid"],
      "network.wifi.passphrase": ["passphrase"],
      "network.wifi": ["ssid", "passphrase"],
      "target.serial": ["serial"],
      "target.rule.wipe": ["wipe"],
      "target.rule.bus": ["bus"],
      "target.rule.min_size": ["min_size"],
      "target.rule.max_size": ["max_size"],
      "target.rule.model": ["model"],
      "target.rule": ["min_size", "max_size", "model", "wipe"],
      "target.largest": ["wipe"],
      "install.target": ["target"],
    };
    // Unmapped errors go to the config import only when one was chosen; otherwise to the
    // fleet overrides JSON when present, and else to no single field (form-level message).
    const configInput = document.getElementById("config") as HTMLInputElement | null;
    const overrides = document.getElementById("overrides") as HTMLTextAreaElement | null;
    const fallback = fallbackFields(!!configInput?.files?.length, overrides?.value ?? "");
    const field = error instanceof ValidationError ? error.field : "";
    const fields =
      field === "config-hub-combination"
        ? ["config", "hub_block"]
        : (mappings[field] ?? (field && document.getElementById(field) ? [field] : fallback));
    const next: Record<string, string> = {};
    for (const id of fields) {
      const input = document.getElementById(id);
      const label =
        Array.from(input?.closest("label")?.childNodes ?? [])
          .filter((node) => node.nodeType === Node.TEXT_NODE)
          .map((node) => node.textContent)
          .join(" ")
          .trim() || "Local files";
      next[id] =
        `Check ${label}.${error instanceof ValidationError && error.message === "Enter a whole number." ? " Enter a whole number." : ""}`;
    }
    setErrors(next);
    setError(
      field === "config-hub-combination"
        ? "Existing vegos.toml and Import hub.toml cannot be combined here. Merge them with veg iso personalize --config --hub-block, then import the complete config alone."
        : fields.length
          ? Object.values(next).join(" ")
          : "These settings could not be turned into a valid install config. Check the values and try again.",
    );
    focusAfterRender(fields[0] ?? "errors");
  }
  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!form.current) return;
    if (!verifiedRelease) {
      setError("Verify authentic release assets before personalising.");
      return;
    }
    setError("");
    setErrors({});
    setPrepared(undefined);
    setBusy(true);
    setStatus("Validating local config and ISO…");
    try {
      if (!(document.getElementById("accept") as HTMLInputElement).checked) {
        document.getElementById("accept")?.focus();
        throw new ValidationError("accept");
      }
      const data = new FormData(form.current);
      const imported = data.get("config"),
        hub = data.get("hub_block");
      let config: string;
      if (imported instanceof File && imported.size) {
        if (hub instanceof File && hub.size) throw new ValidationError("config-hub-combination");
        if (imported.size > 1024 * 1024) throw new ValidationError("config");
        config = await imported.text();
      } else config = await buildConfig(data, { fleet, role, target, wifi });
      let partition: Uint8Array;
      try {
        partition = await configPartition(config);
      } catch (error) {
        if (imported instanceof File && imported.size) throw new ValidationError("config");
        throw error;
      }
      partition.fill(0);
      const iso = data.get("iso");
      if (!(iso instanceof File) || !iso.size) throw new ValidationError("iso");
      const manifest = data.get("manifest"),
        signature = data.get("signature");
      if (!(manifest instanceof File) || !manifest.size)
        throw new ReleaseVerificationError("manifest", "Invalid release manifest");
      if (!(signature instanceof File) || !signature.size)
        throw new ReleaseVerificationError("signature", "Release signature refused");
      await verifyRelease(releaseKeys, iso, manifest, signature);
      try {
        await locate(iso);
      } catch {
        throw new ValidationError("iso");
      }
      setPrepared({ iso, config });
      setStatus("Validated. Review or export the config, then save to a new file.");
    } catch (error) {
      report(error);
      setStatus("");
    } finally {
      setBusy(false);
    }
  }
  function exportConfig() {
    if (!prepared) return;
    const url = URL.createObjectURL(new Blob([prepared.config], { type: "text/plain;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = "vegos.toml";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  async function save() {
    if (!prepared) return;
    setBusy(true);
    setError("");
    setProgress(0);
    cancel.current = new AbortController();
    let handle:
      | { createWritable(): Promise<OutputFile>; getFile(): Promise<File>; remove?: () => Promise<void> }
      | undefined;
    let writing = false;
    try {
      const picker = (
        window as unknown as { showSaveFilePicker?: (o: unknown) => Promise<NonNullable<typeof handle>> }
      ).showSaveFilePicker;
      handle = picker ? await picker({ suggestedName: "vegetableos-personal.iso" }) : undefined;
      cancel.current.signal.throwIfAborted();
      if (handle && (await handle.getFile()).size !== 0) throw new Error("existing-output");
      const destination = handle;
      const output = destination ? await destination.createWritable() : undefined;
      writing = !!output;
      setStatus("Writing and verifying personal ISO…");
      const blob = await personalize(
        prepared.iso,
        prepared.config,
        output && destination
          ? {
              write: (b) => output.write(b),
              close: () => output.close(),
              abort: () => output.abort(),
              getFile: () => destination.getFile(),
            }
          : undefined,
        setProgress,
        cancel.current.signal,
      );
      if (result) URL.revokeObjectURL(result);
      setResult(blob ? URL.createObjectURL(blob) : undefined);
      setPrepared(undefined);
      setShowConfig(false);
      form.current?.reset();
      setFleet(false);
      setRole("hub");
      setTarget("blank");
      setWifi(false);
      setStatus(
        blob
          ? "Personal ISO verified. Save it below, then clear the download."
          : "Personal ISO saved and verified. Config cleared.",
      );
    } catch (error) {
      let cleanup = "";
      if (writing && handle) {
        try {
          await handle.remove?.();
        } catch {
          cleanup = " Remove the partial destination file manually.";
        }
        if (!handle.remove) cleanup = " Remove the partial destination file manually.";
      }
      if ((error instanceof Error || error instanceof DOMException) && error.name === "AbortError")
        setStatus(`Save cancelled.${cleanup}`);
      else {
        setStatus("");
        setError(
          error instanceof Error && error.message === "existing-output"
            ? "The destination already contains data. Choose a new empty file; existing files are never overwritten."
            : `Save or verification failed. Check the destination and retry.${cleanup}`,
        );
      }
    } finally {
      cancel.current = null;
      setBusy(false);
    }
  }
  return (
    <main>
      <h1>Make your VegetableOS installer</h1>
      <p>
        Configure a personal installer entirely on this computer. The generic release ISO is secret-free;
        sensitive configuration exists only in your local personalized config. Nothing is uploaded. No
        analytics, remote fonts or third-party calls. Ethernet uses DHCP.
      </p>
      {!releaseKeys.length ? (
        <section aria-labelledby="release-unavailable-title" className="card unavailable-card">
          <h2 id="release-unavailable-title">Browser installer preparation is unavailable</h2>
          <p>
            VegetableOS requires cryptographic release verification before preparing an installer image. No
            release key pinned yet; the founder must pin a production release key in{" "}
            <code>releases/keys.json</code> before the browser route can be offered.
          </p>
          <p>
            VegetableOS never bypasses release verification or generates unverified images in the browser.
          </p>
          <div className="cli-guide">
            <h3>Supported CLI preparation route</h3>
            <p>To prepare install media, run the guided CLI tool on your computer (Linux or macOS):</p>
            <ul>
              <li>
                <strong>Prerequisites:</strong> A computer with the <code>veg</code> CLI installed, an empty
                USB drive (at least 4 GB) that will be completely overwritten, and target disk details for
                your spare machine. For a hub, a Cloudflare domain and API token are also required.
              </li>
              <li>
                <strong>For a fleet stick:</strong> <code>veg iso personalize --fleet</code>
              </li>
              <li>
                <strong>For a single machine:</strong> <code>veg iso personalize</code>
              </li>
            </ul>
            <p>
              <a href="https://github.com/ItsVej/VegetableOS/blob/master/docs/personalised-install.md">
                Read the personalised install guide &rarr;
              </a>
            </p>
          </div>
        </section>
      ) : (
        <>
          <section aria-labelledby="release-verification-heading">
            <h2 id="release-verification-heading">Verify authentic release assets</h2>
            <p>
              VegetableOS installers are created by personalising an authentic release ISO. To prepare an
              installer, you need authentic release assets (<strong>generic ISO</strong>,{" "}
              <strong>manifest.json</strong>, and detached Ed25519 signature{" "}
              <strong>manifest.json.sig</strong>) obtained from the founder&apos;s private beta release
              distribution.
            </p>
            <p className="mt-2 text-sm text-muted-foreground">
              A pinned key alone is not a supplied release; authentic signed assets must be provided. Select
              your release files in Step 1 below to verify their cryptographic authenticity locally in your
              browser before personalising.
            </p>
            <div className="release-key-info my-2">
              {releaseKeys.map((key) => (
                <div key={key.public_key} className="trusted-key">
                  <p>
                    Trusted release key: <strong>{key.label}</strong>
                  </p>
                  <details className="mt-1">
                    <summary className="text-xs cursor-pointer text-muted-foreground hover:text-foreground">
                      Key details (public key hex)
                    </summary>
                    <code className="text-xs break-all block mt-1">{key.public_key}</code>
                  </details>
                </div>
              ))}
            </div>
            <div className="fixture-badge mt-2">
              Release verification ready ({releaseKeys.length} key{releaseKeys.length === 1 ? "" : "s"}{" "}
              configured)
              {!verifiedRelease && (
                <>
                  {" "}
                  · Next action: Select your authentic ISO, manifest.json, and manifest.json.sig in Step 1
                  below and click &ldquo;Verify release files&rdquo;.
                </>
              )}
            </div>
            {verifiedRelease && (
              <div className="verified-badge mt-2" role="status">
                ✓ Release {verifiedRelease.version} verified ({verifiedRelease.isoName}). Checksum and
                signature match.
              </div>
            )}
          </section>

          <section aria-labelledby="warning" className="sensitive-media-notice my-3">
            <h2 id="warning">The stick is a key</h2>
            <p>
              Personal secrets (Wi-Fi passwords, join secrets, tunnel credentials) exist in your personalized
              configuration on the USB drive. Keep media on encrypted storage, do not clone the stick, and
              scrub media after installation with <code>veg iso scrub</code>. Only public SSH keys belong
              here.
            </p>
            <details className="mt-2">
              <summary className="text-xs cursor-pointer font-medium text-muted-foreground hover:text-foreground">
                Full media handling and security rules
              </summary>
              <div className="pt-2 text-xs text-muted-foreground space-y-1.5">
                <p>
                  The generic release ISO is secret-free; personal secrets exist only in your local
                  personalized config. Fleet media stay sensitive after expiry: scrub them with{" "}
                  <code>veg iso scrub</code>, and rotate exposed credentials.
                </p>
                <p>
                  A fleet stick installs the hub first. Its hub block is erased and verified BEFORE
                  installation; later machines become nodes awaiting your passkey approval. Do not clone the
                  stick. Install success never means approval.
                </p>
              </div>
            </details>
          </section>
          <Errors value={errors}>
            <form ref={form} onSubmit={submit} autoComplete="off" noValidate onChange={handleFormChange}>
              <fieldset disabled={busy}>
                <legend>1. Authentic release assets</legend>
                <Field
                  name="iso"
                  label="Local generic ISO"
                  type="file"
                  required
                  help="Choose the downloaded generic ISO and its signed metadata below. Verification failures refuse all writes. The original file stays unchanged."
                  onChange={handleReleaseFileChange}
                />
                <Field
                  name="manifest"
                  label="Release manifest.json"
                  type="file"
                  required
                  help="Download from the same release as the ISO."
                  onChange={handleReleaseFileChange}
                />
                <Field
                  name="signature"
                  label="Release manifest.json.sig"
                  type="file"
                  required
                  help="Detached Ed25519 signature; checked against the pinned release keys."
                  onChange={handleReleaseFileChange}
                />
                <button type="button" onClick={verifyReleaseAssets} disabled={busy} className="mb-2">
                  Verify release files
                </button>
              </fieldset>

              <section
                id="personalisation-section"
                aria-labelledby="personalisation-heading"
                hidden={!verifiedRelease}
              >
                <h2 id="personalisation-heading" tabIndex={-1}>
                  2. Personalise your installer
                </h2>

                <fieldset disabled={busy || !verifiedRelease}>
                  <legend>Install profile</legend>

                  <label htmlFor="fleet">
                    <input
                      id="fleet"
                      aria-invalid={!!errors.fleet}
                      aria-describedby="fleet-error"
                      type="checkbox"
                      checked={fleet}
                      onChange={(e) => setFleet(e.target.checked)}
                    />
                    One stick for a fleet (version 2)
                  </label>
                  <small id="fleet-error">{errors.fleet}</small>

                  {!fleet && (
                    <>
                      <label htmlFor="role">
                        Machine role
                        <select
                          id="role"
                          aria-invalid={!!errors.role}
                          aria-describedby="role-error"
                          value={role}
                          onChange={(e) => setRole(e.target.value)}
                        >
                          <option value="hub">Hub</option>
                          <option value="node">Node</option>
                        </select>
                      </label>
                      <small id="role-error">{errors.role}</small>

                      <Field
                        name="hostname"
                        required
                        label="Hostname"
                        help="Lowercase DNS hostname, at most 64 bytes."
                      />
                    </>
                  )}

                  <Field
                    name="username"
                    label="Owner username"
                    defaultValue="owner"
                    help="Lowercase non-system user, up to 32 characters. Root login is disabled."
                  />
                  <Field
                    name="console_password"
                    label="Optional console password"
                    type="password"
                    help="Recommended for physical recovery: allows signing in at the machine’s physical monitor and keyboard if network or SSH fails. If skipped, physical password login is unavailable (root is locked), leaving owner-key SSH as your sole local recovery route."
                  />
                  <Field
                    name="console_password_confirm"
                    label="Confirm console password"
                    type="password"
                    help="Enter the same password to confirm."
                  />
                  <label htmlFor="ssh_keys">
                    Owner SSH public keys
                    <textarea
                      id="ssh_keys"
                      name="ssh_keys"
                      required
                      aria-invalid={!!errors.ssh_keys}
                      aria-describedby="keys-help ssh_keys-error"
                    />
                  </label>
                  <small id="ssh_keys-error">{errors.ssh_keys}</small>
                  <small id="keys-help">
                    One OpenSSH public key per line, 1–8 keys. These grant SSH access to every machine. Never
                    paste a private key.
                  </small>

                  <Field
                    name="github"
                    label="GitHub username (optional)"
                    help="Provenance only. No keys are fetched from GitHub."
                  />
                  {fleet && (
                    <>
                      <Field
                        name="fleet_id"
                        required
                        label="Fleet ID"
                        help="Lowercase UUID matching the imported hub block."
                      />
                      <Field
                        name="prefix"
                        label="Naming prefix"
                        help="Defaults to veg. One lowercase DNS label, at most 16 bytes. Names use the hardware model."
                      />
                      <Field
                        name="join_secret"
                        required
                        label="Join secret"
                        type="password"
                        help="64 lowercase hex digits from 32 random bytes. Authenticates joining, never approves."
                      />
                      <Field
                        name="expires_at"
                        required
                        label="Join expiry (UTC Unix seconds)"
                        type="number"
                        help="Absolute UTC timestamp. Expiry does not erase secrets."
                      />
                      <Field
                        name="use_cap"
                        required
                        label="Join use cap"
                        type="number"
                        help="1–1,000,000 nodes. The hub uses none."
                      />
                      <details className="advanced-options">
                        <summary>Advanced · Pin existing owner passkey or per-machine overrides</summary>
                        <Field
                          name="cose_key"
                          label="Existing owner public COSE key (optional)"
                          help="Hex public key. Omit for a new fleet; pins existing owner authority."
                        />
                        <Field
                          name="rp_id"
                          label="Existing owner RP ID"
                          help="Exact relying-party domain when pinning an owner."
                        />
                        <Field
                          name="origin"
                          label="Existing owner origin"
                          help="Exact HTTPS origin when pinning an owner."
                        />

                        <label htmlFor="overrides">
                          Per-machine overrides (optional JSON array)
                          <textarea
                            id="overrides"
                            name="overrides"
                            aria-invalid={!!errors.overrides}
                            aria-describedby="overrides-help overrides-error"
                          />
                        </label>
                        <small id="overrides-error">{errors.overrides}</small>
                        <small id="overrides-help">
                          Each entry has exactly one serial or dmi selector, optional hostname and target.
                          Example: [
                          {'{"serial":"DISK-123","hostname":"veg-laptop-01","target":{"serial":"DISK-123"}}'}
                          ]. More than one matching selector aborts. No patterns.
                        </small>
                      </details>
                    </>
                  )}
                </fieldset>
                <fieldset disabled={busy || !verifiedRelease}>
                  <legend>Headless install target</legend>
                  <p>
                    The installer excludes the boot medium and aborts on ambiguous matches. Serial and rule
                    targets erase existing data. Check the physical machine and disk before confirming.
                  </p>

                  <label htmlFor="target">
                    Target
                    <select
                      id="target"
                      aria-invalid={!!errors.target}
                      aria-describedby="target-error"
                      value={target}
                      onChange={(e) => setTarget(e.target.value)}
                    >
                      <option value="blank">One blank disk</option>
                      <option value="serial">Exact disk serial (erases data)</option>
                      <option value="rule">Internal disk rule (erases data)</option>
                      <option value="largest">Largest internal SSD (erases data)</option>
                    </select>
                  </label>
                  <small id="target-error">{errors.target}</small>

                  {target === "largest" && (
                    <p>
                      Selects an internal, non-removable, non-rotational whole disk above the installer
                      minimum. Excludes USB and the boot medium. Aborts with no match, a tie within 2%,
                      attached Thunderbolt/USB4 devices, or an unproven-internal disk at least as large.
                      Rechecks before writing.
                    </p>
                  )}
                  {target === "largest" && (
                    <>
                      <label htmlFor="wipe">
                        <input
                          id="wipe"
                          name="wipe"
                          type="checkbox"
                          required
                          aria-invalid={!!errors.wipe}
                          aria-describedby="wipe-error"
                        />
                        Erase this disk. I accept permanent data loss
                      </label>
                      <small id="wipe-error">{errors.wipe}</small>
                    </>
                  )}
                  {target !== "blank" && (
                    <Field
                      name="erase"
                      required
                      label="Type ERASE to confirm permanent data loss"
                      help="Confirm only after identifying the intended disk."
                    />
                  )}
                  {target === "serial" && (
                    <Field
                      name="serial"
                      required
                      label="Disk serial"
                      help="Exact serial; external USB disks must use this option."
                    />
                  )}
                  {target === "rule" && (
                    <>
                      <label htmlFor="bus">
                        Disk bus
                        <select id="bus" aria-invalid={!!errors.bus} aria-describedby="bus-error" name="bus">
                          {["sata", "nvme", "scsi", "virtio"].map((bus) => (
                            <option key={bus}>{bus}</option>
                          ))}
                        </select>
                      </label>
                      <small id="bus-error">{errors.bus}</small>

                      <Field
                        name="min_size"
                        required
                        label="Minimum bytes (inclusive)"
                        type="number"
                        help="At least 1 GiB (1073741824)."
                      />
                      <Field
                        name="max_size"
                        required
                        label="Maximum bytes (inclusive)"
                        type="number"
                        help="At most 1 PiB (1125899906842624)."
                      />
                      <Field
                        name="model"
                        required
                        label="Exact disk model"
                        help="No patterns. Only internal disks can match a rule, regardless of bus."
                      />

                      <label htmlFor="wipe">
                        <input
                          id="wipe"
                          name="wipe"
                          type="checkbox"
                          required
                          aria-invalid={!!errors.wipe}
                          aria-describedby="wipe-error"
                        />
                        Erase this disk. I accept permanent data loss
                      </label>
                      <small id="wipe-error">{errors.wipe}</small>
                    </>
                  )}
                </fieldset>
                <fieldset disabled={busy || !verifiedRelease}>
                  <legend>Network and remote access</legend>

                  <label htmlFor="wifi">
                    <input
                      id="wifi"
                      aria-invalid={!!errors.wifi}
                      aria-describedby="wifi-error"
                      type="checkbox"
                      checked={wifi}
                      onChange={(e) => setWifi(e.target.checked)}
                    />
                    Configure Wi-Fi
                  </label>
                  <small id="wifi-error">{errors.wifi}</small>

                  {wifi && (
                    <>
                      <Field name="ssid" required label="Wi-Fi SSID" help="At most 32 UTF-8 bytes." />
                      <Field
                        name="passphrase"
                        required
                        label="Wi-Fi passphrase"
                        type="password"
                        help="8–63 printable ASCII characters or a 64-hex PSK."
                      />
                    </>
                  )}
                  {(fleet || role === "hub") && (
                    <Field
                      name="hub_block"
                      label="Import hub.toml from veg cloudflare setup"
                      type="file"
                      help="Run setup on your own computer. Imports tunnel_id, credentials_json, ssh_hostname, access_team and access_aud. No Cloudflare API token is accepted. The browser never calls Cloudflare."
                    />
                  )}
                  {!fleet && role === "node" && (
                    <>
                      <Field
                        name="adoption_hub"
                        required
                        label="Existing hub address"
                        help="LAN hostname or IP, optionally with port; bracket IPv6 with a port."
                      />
                      <Field
                        name="pairing_secret"
                        required
                        label="Single-use pairing secret"
                        type="password"
                        help="At least 16 characters supplied by the existing hub. Never approval authority."
                      />
                    </>
                  )}
                </fieldset>
                <fieldset disabled={busy || !verifiedRelease}>
                  <legend>Config override (optional)</legend>
                  <Field
                    name="config"
                    label="Existing vegos.toml (optional)"
                    type="file"
                    help="Uses these exact UTF-8 bytes instead of all form answers, preserving comments and ordering for CLI parity. Supports v1 and v2, including complete claim state (serial, dmi_uuid, claimed_at, hub_public_key). Never reconstruct a consumed hub block."
                  />
                </fieldset>
                <fieldset disabled={busy || !verifiedRelease}>
                  <legend>Confirm and prepare</legend>
                  <label htmlFor="accept">
                    <input
                      id="accept"
                      name="accept"
                      type="checkbox"
                      required
                      aria-invalid={!!errors.accept}
                      aria-describedby="accept-error"
                    />
                    I understand the stick is a key and will keep this image private.
                  </label>
                  <small id="accept-error">{errors.accept}</small>

                  <button type="submit" disabled={busy || !verifiedRelease}>
                    {busy ? "Preparing…" : "Validate config and ISO"}
                  </button>
                </fieldset>
              </section>
              {prepared && !busy && (
                <section>
                  <p>
                    Choose a new file. Nonempty files are refused. The browser cannot distinguish a new empty
                    file from an existing empty file.
                  </p>
                  <button type="button" onClick={() => setShowConfig(!showConfig)}>
                    View/export generated TOML
                  </button>
                  <button type="button" onClick={exportConfig}>
                    Export private vegos.toml
                  </button>
                  {showConfig && (
                    <label>
                      Private config (contains secrets; copy this text into a file named vegos.toml to export)
                      <textarea readOnly value={prepared.config} />
                    </label>
                  )}
                  <button type="button" onClick={save}>
                    Save validated personal ISO locally
                  </button>
                </section>
              )}
              {busy && cancel.current && (
                <>
                  <progress aria-label="ISO write progress" value={progress} max={1} />
                  <button type="button" onClick={() => cancel.current?.abort()}>
                    Cancel save
                  </button>
                </>
              )}
              <p id="errors" role="alert" tabIndex={-1}>
                {error}
              </p>
              <p role="status">{status}</p>
            </form>
          </Errors>
          {result && (
            <section>
              <h2>Save your private image</h2>
              <p>
                <a className="underline" href={result} download="vegetableos-personal.iso">
                  Download personal ISO
                </a>
              </p>
              <button
                type="button"
                onClick={() => {
                  URL.revokeObjectURL(result);
                  setResult(undefined);
                  setStatus("Download cleared.");
                }}
              >
                Clear download from memory
              </button>
            </section>
          )}
          <p>
            Write the saved ISO raw using a disk imager or dd, not Ventoy or ISO file-copy mode. Scrub reused
            sticks first. Keep only one fleet stick; boot the intended hub first, then approve waiting nodes
            with your passkey.
          </p>
        </>
      )}
    </main>
  );
}
