import { type ClassValue, clsx } from "clsx";
import { twMerge } from "tailwind-merge";
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/** "24GiB" → "24 GiB", matching how sizes are written elsewhere. */
export const spaced = (value: string) => value.replace(/^(\d+(?:\.\d+)?)([KMGT]i?B)$/, "$1 $2");
