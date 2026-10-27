// Markdown link extraction for the link gate. Pure functions so they can be tested.
//
// Checked: inline links `[x](path)` with optional "double", 'single' or (parenthesised) titles,
// angle-bracket targets `[x](<path with spaces>)`, and reference definitions `[x]: path`.
// Skipped: fenced code blocks (any indentation, ``` or ~~~), inline code spans, footnote definitions
// `[^n]: ...`, external URLs, anchors and absolute paths.
// Known limits: link targets that themselves contain `)` and HTML `<a href>` links are not checked.

const fence = /^\s*(`{3,}|~{3,})/;

/** Removes fenced code blocks (at any indentation) and inline code spans. */
export function stripCode(text) {
  const out = [];
  let open = null;
  for (const line of text.split("\n")) {
    const m = line.match(fence);
    if (open) {
      if (m && m[1][0] === open[0] && m[1].length >= open.length) open = null;
      out.push("");
    } else if (m) {
      open = m[1];
      out.push("");
    } else {
      out.push(line.replace(/`+[^`\n]*`+/g, ""));
    }
  }
  return out.join("\n");
}

const inline = /\]\(\s*(<[^>\n]+>|[^)\s]+)(?:\s+(?:"[^"\n]*"|'[^'\n]*'|\([^)\n]*\)))?\s*\)/g;
const reference = /^\s{0,3}\[(?!\^)[^\]\n]+\]:\s*(<[^>\n]+>|\S+)/gm;
const external = /^(https?:|mailto:|#|t3-thread:|file:)/;

/** Returns the relative, local link targets (without #anchors) found in Markdown text. */
export function localTargets(text) {
  const body = stripCode(text);
  return [...body.matchAll(inline), ...body.matchAll(reference)]
    .map((m) => (m[1] ?? "").replace(/^<|>$/g, ""))
    .filter((t) => t && !external.test(t) && !t.startsWith("/"))
    .map((t) => decodeURIComponent(t.split("#")[0] ?? ""))
    .filter(Boolean);
}
