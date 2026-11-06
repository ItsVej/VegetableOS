// Storage stores ONLY public advisory metadata. NEVER assertion, credential, session, or token.
// Storage NEVER authorizes any action.

export interface UnknownOutcomeAdvisory {
  opId: string;
  digest: string;
  destination: string;
  recordedAt: number;
  acknowledgedAt?: number;
}

const STORAGE_PREFIX = "veg-unknown-outcome:";

export function advisoryKey(opId: string, digest: string, destination: string): string {
  return `${STORAGE_PREFIX}${opId}:${digest}:${destination}`;
}

export interface ReadAdvisoryResult {
  advisory: UnknownOutcomeAdvisory | null;
  corrupt: boolean;
  storageAvailable: boolean;
}

export function getUnknownOutcomeAdvisory(
  opId: string,
  digest: string,
  destination: string,
): ReadAdvisoryResult {
  try {
    const key = advisoryKey(opId, digest, destination);
    const raw = window.localStorage.getItem(key);
    if (!raw) {
      return { advisory: null, corrupt: false, storageAvailable: true };
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      return { advisory: null, corrupt: true, storageAvailable: true };
    }

    if (
      typeof parsed !== "object" ||
      parsed === null ||
      !("opId" in parsed) ||
      parsed.opId !== opId ||
      !("digest" in parsed) ||
      parsed.digest !== digest ||
      !("destination" in parsed) ||
      parsed.destination !== destination ||
      !("recordedAt" in parsed) ||
      typeof parsed.recordedAt !== "number" ||
      !Number.isFinite(parsed.recordedAt)
    ) {
      return { advisory: null, corrupt: true, storageAvailable: true };
    }
    return {
      advisory: {
        opId: parsed.opId,
        digest: parsed.digest,
        destination: parsed.destination,
        recordedAt: parsed.recordedAt,
        ...("acknowledgedAt" in parsed &&
        typeof parsed.acknowledgedAt === "number" &&
        Number.isFinite(parsed.acknowledgedAt)
          ? { acknowledgedAt: parsed.acknowledgedAt }
          : {}),
      },
      corrupt: false,
      storageAvailable: true,
    };
  } catch {
    return { advisory: null, corrupt: false, storageAvailable: false };
  }
}

export function recordUnknownOutcomeAdvisory(advisory: UnknownOutcomeAdvisory): { persisted: boolean } {
  try {
    const key = advisoryKey(advisory.opId, advisory.digest, advisory.destination);
    const data: UnknownOutcomeAdvisory = {
      opId: advisory.opId,
      digest: advisory.digest,
      destination: advisory.destination,
      recordedAt: advisory.recordedAt,
      ...(advisory.acknowledgedAt !== undefined ? { acknowledgedAt: advisory.acknowledgedAt } : {}),
    };
    window.localStorage.setItem(key, JSON.stringify(data));
    return { persisted: true };
  } catch {
    return { persisted: false };
  }
}

export function clearUnknownOutcomeAdvisory(opId: string, digest: string, destination: string): void {
  try {
    const key = advisoryKey(opId, digest, destination);
    window.localStorage.removeItem(key);
  } catch {
    // ignore
  }
}
