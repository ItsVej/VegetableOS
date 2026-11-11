export function relativeTime(seconds: number) {
  if (!seconds || seconds <= 0 || !Number.isFinite(seconds)) return "Not seen yet";
  const age = Math.max(0, Date.now() / 1000 - seconds);
  if (age < 60) return "just now";
  if (age < 3600) return `${Math.floor(age / 60)} min ago`;
  if (age < 86400) return `${Math.floor(age / 3600)} hours ago`;
  const date = new Date(seconds * 1000);
  const yesterday = new Date();
  yesterday.setDate(yesterday.getDate() - 1);
  return date.toDateString() === yesterday.toDateString()
    ? `Yesterday, ${date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}`
    : date.toLocaleDateString();
}
