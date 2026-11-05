// Callback codes and states are opaque strings, never JSON or numbers.
export const routerSearch = {
  parseSearch(search: string): Record<string, string | string[]> {
    const result: Record<string, string | string[]> = Object.create(null);
    for (const [key, value] of new URLSearchParams(search)) {
      const previous = result[key];
      result[key] =
        previous === undefined ? value : [...(Array.isArray(previous) ? previous : [previous]), value];
    }
    return result;
  },
  stringifySearch(search: Record<string, unknown>): string {
    const result = new URLSearchParams();
    for (const [key, value] of Object.entries(search)) {
      if (value !== undefined)
        for (const item of Array.isArray(value) ? value : [value]) result.append(key, String(item));
    }
    const encoded = result.toString();
    return encoded ? `?${encoded}` : "";
  },
};
