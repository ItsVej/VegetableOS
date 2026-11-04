import { describe, expect, it } from "vitest";
import { TEMPLATE_NAME_REGEX, TEMPLATE_NAME_RULE, validateTemplateName } from "./template-name";

describe("validateTemplateName", () => {
  it("accepts valid canonical template names", () => {
    expect(validateTemplateName("a")).toEqual({ valid: true });
    expect(validateTemplateName("backend-dev")).toEqual({ valid: true });
    expect(validateTemplateName("web-1")).toEqual({ valid: true });
    expect(validateTemplateName("worker-task-2025")).toEqual({ valid: true });
    expect(validateTemplateName("a".repeat(40))).toEqual({ valid: true });
  });

  it("rejects leading digit", () => {
    const res = validateTemplateName("1st-task");
    expect(res.valid).toBe(false);
    expect(res.error).toMatch(/start with a lowercase letter.*digit/);
  });

  it("rejects trailing hyphen", () => {
    const res = validateTemplateName("website-");
    expect(res.valid).toBe(false);
    expect(res.error).toMatch(/end with a lowercase letter or digit/);
  });

  it("rejects leading hyphen", () => {
    const res = validateTemplateName("-website");
    expect(res.valid).toBe(false);
    expect(res.error).toMatch(/start with a lowercase letter/);
  });

  it("rejects uppercase characters", () => {
    const res1 = validateTemplateName("Backend");
    expect(res1.valid).toBe(false);
    expect(res1.error).toMatch(/lowercase/);

    const res2 = validateTemplateName("backendDev");
    expect(res2.valid).toBe(false);
    expect(res2.error).toMatch(/lowercase/);
  });

  it("rejects whitespace and does not trim", () => {
    const res1 = validateTemplateName(" backend");
    expect(res1.valid).toBe(false);
    expect(res1.error).toMatch(/whitespace/);

    const res2 = validateTemplateName("back end");
    expect(res2.valid).toBe(false);
    expect(res2.error).toMatch(/whitespace/);
  });

  it("rejects names exceeding 40 characters", () => {
    const res = validateTemplateName("a".repeat(41));
    expect(res.valid).toBe(false);
    expect(res.error).toMatch(/cannot exceed 40 characters/);
  });

  it("rejects empty name", () => {
    const res = validateTemplateName("");
    expect(res.valid).toBe(false);
    expect(res.error).toMatch(/required/);
  });

  it("rejects special characters", () => {
    const res = validateTemplateName("task_1");
    expect(res.valid).toBe(false);
    expect(res.error).toMatch(/lowercase letters, digits, and hyphens/);
  });

  it("matches canonical regex", () => {
    expect(TEMPLATE_NAME_REGEX.test("a")).toBe(true);
    expect(TEMPLATE_NAME_REGEX.test("backend-dev")).toBe(true);
    expect(TEMPLATE_NAME_REGEX.test("1task")).toBe(false);
    expect(TEMPLATE_NAME_REGEX.test("task-")).toBe(false);
    expect(TEMPLATE_NAME_REGEX.test("task ")).toBe(false);
    expect(TEMPLATE_NAME_REGEX.test("a".repeat(41))).toBe(false);
  });
});
