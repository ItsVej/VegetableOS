// Every screen stays usable by touch, by keyboard, zoomed in, and with motion turned down.
// Measured in a browser on the same list of screens the screenshots and axe walk.
import { appendFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { screens } from "./screens.ts";
import { expect, settled, test } from "./support.ts";

const dump = process.env.CANOPY_AUDIT_OUT;
const note = (kind: string, screen: string, found: unknown[]) => {
  if (dump && found.length) appendFileSync(dump, `${JSON.stringify({ kind, screen, found })}\n`);
};

/** Controls a finger has to hit that are smaller than 44 by 44 CSS pixels. */
const smallTargets = (page: Page) =>
  page.evaluate(() => {
    const controls =
      'a[href], button, summary, select, textarea, input:not([type="hidden"]), [role="button"], [role="tab"]';
    const found: string[] = [];
    for (const control of document.querySelectorAll<HTMLElement>(controls)) {
      if (!control.checkVisibility({ visibilityProperty: true }) || control.matches(":disabled, .skip-link"))
        continue;
      // A control inside a sentence is as tall as its line; the sentence cannot grow to 44 pixels.
      const flow = getComputedStyle(control).display;
      if (flow === "inline" || (flow === "inline-block" && control.parentElement?.matches("p"))) continue;
      // A checkbox or radio is pressed through its label.
      const target = control.matches('input[type="checkbox"], input[type="radio"]')
        ? (control.closest("label") ?? (control as HTMLInputElement).labels?.[0] ?? control)
        : // The terminal keeps its text input as a sliver under the cursor; a finger presses the terminal.
          control.matches(".xterm-helper-textarea")
          ? (control.closest<HTMLElement>(".xterm") ?? control)
          : control;
      const box = target.getBoundingClientRect();
      if (!box.width || !box.height) continue;
      if (box.width < 43.5 || box.height < 43.5)
        found.push(
          `${Math.round(box.width)}x${Math.round(box.height)} ${control.tagName.toLowerCase()}.${control.className} "${(control.getAttribute("aria-label") ?? control.textContent ?? "").trim().slice(0, 40)}"`,
        );
    }
    return found;
  });

/** How far the page scrolls sideways; a page that reflows does not. */
const sideways = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

/** Anything still set to move for longer than an instant. */
const moving = (page: Page) =>
  page.evaluate(() => {
    const seconds = (value: string) =>
      Math.max(
        ...value.split(",").map((part) => Number.parseFloat(part) * (part.includes("ms") ? 0.001 : 1)),
      );
    const found = new Set<string>();
    for (const element of document.querySelectorAll<HTMLElement>("body *")) {
      const style = getComputedStyle(element);
      const animated = style.animationName !== "none" && seconds(style.animationDuration) > 0.01;
      if (animated || seconds(style.transitionDuration) > 0.01)
        found.add(`${element.tagName.toLowerCase()}.${element.className}`);
    }
    return [...found];
  });

/** Tab through the page: every stop is on screen, shows where it is, and none repeats out of turn. */
async function keyboardStops(page: Page) {
  const problems: string[] = [];
  const seen: string[] = [];
  for (let stop = 0; stop < 80; stop++) {
    await page.keyboard.press("Tab");
    const at = await page.evaluate(() => {
      const element = document.activeElement as HTMLElement | null;
      if (!element || element === document.body) return null;
      for (const animation of element.getAnimations()) animation.finish();
      const style = getComputedStyle(element);
      const box = element.getBoundingClientRect();
      const outlined = (css: CSSStyleDeclaration) =>
        css.outlineStyle !== "none" && Number.parseFloat(css.outlineWidth) > 0;
      // A card whose whole surface is the link draws the ring around the card.
      const card = element.closest("li, article");
      const ring =
        outlined(style) || style.boxShadow !== "none" || (!!card && outlined(getComputedStyle(card)));
      element.dataset.audit ??= String(document.querySelectorAll("[data-audit]").length);
      return {
        key: element.dataset.audit,
        name: `${element.tagName.toLowerCase()}.${element.className} "${(element.getAttribute("aria-label") ?? element.textContent ?? "").trim().slice(0, 40)}"`,
        ring,
        visible: box.width > 0 && box.height > 0,
        positive: element.tabIndex > 0,
      };
    });
    if (!at) break;
    if (seen.includes(at.key)) break;
    seen.push(at.key);
    if (!at.ring) problems.push(`no visible focus: ${at.name}`);
    if (!at.visible) problems.push(`focus on nothing visible: ${at.name}`);
    if (at.positive) problems.push(`jumps the order: ${at.name}`);
  }
  return { problems, stops: seen.length };
}

for (const [name, scenario, path, then] of screens) {
  test(`${scenario} ${name}`, async ({ page, garden }, info) => {
    const phone = info.project.name === "phone";
    const screen = `${info.project.name} ${scenario}--${name}`;
    await garden.use(scenario);
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto(path);
    await settled(page);
    if (then) {
      await then(page);
      await settled(page);
    }

    const still = await moving(page);
    note("moving", screen, still);
    expect.soft(still, "moves although the owner asked for reduced motion").toEqual([]);

    if (phone) {
      const small = await smallTargets(page);
      note("small", screen, small);
      expect.soft(small, "touch targets under 44 by 44 pixels").toEqual([]);
    } else {
      const keyboard = await keyboardStops(page);
      note("keyboard", screen, keyboard.problems);
      expect.soft(keyboard.problems, "keyboard focus").toEqual([]);
      expect.soft(keyboard.stops, "nothing to reach by keyboard").toBeGreaterThan(0);
    }

    // Zoomed to 200%, the page has half the width to work with and must still fit it.
    await page.setViewportSize(phone ? { width: 320, height: 568 } : { width: 720, height: 450 });
    await settled(page);
    const overflow = await sideways(page);
    note("sideways", screen, overflow > 1 ? [overflow] : []);
    expect.soft(overflow, "scrolls sideways at 200% zoom").toBeLessThanOrEqual(1);
  });
}
