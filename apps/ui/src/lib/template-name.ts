// Canonical template name specification:
// 1–40 characters, starts with a lowercase ASCII letter, ends with a lowercase letter or digit,
// internal hyphens allowed. No trimming or normalization surprises.

export const TEMPLATE_NAME_REGEX = /^[a-z]([a-z0-9-]{0,38}[a-z0-9])?$/;

export const TEMPLATE_NAME_RULE =
  "1–40 characters: starts with a lowercase letter (a–z), ends with a lowercase letter or digit (0–9), and contains only lowercase letters, digits, and hyphens.";

export interface TemplateValidationResult {
  valid: boolean;
  error?: string;
}

export function validateTemplateName(name: string): TemplateValidationResult {
  if (!name) {
    return { valid: false, error: "Template name is required." };
  }
  if (name.length > 40) {
    return {
      valid: false,
      error: `Template name cannot exceed 40 characters (currently ${name.length}).`,
    };
  }
  if (/\s/.test(name)) {
    return {
      valid: false,
      error: "Template name cannot contain spaces or whitespace.",
    };
  }
  if (/[A-Z]/.test(name)) {
    return {
      valid: false,
      error: "Template name must be lowercase (uppercase letters are not allowed).",
    };
  }
  const first = name[0] ?? "";
  if (!/^[a-z]$/.test(first)) {
    if (/^[0-9]$/.test(first)) {
      return {
        valid: false,
        error: "Template name must start with a lowercase letter (a–z), not a digit.",
      };
    }
    if (first === "-") {
      return {
        valid: false,
        error: "Template name must start with a lowercase letter (a–z), not a hyphen.",
      };
    }
    return {
      valid: false,
      error: "Template name must start with a lowercase letter (a–z).",
    };
  }
  if (name.endsWith("-")) {
    return {
      valid: false,
      error: "Template name must end with a lowercase letter or digit (cannot end with a hyphen).",
    };
  }
  if (/[^a-z0-9-]/.test(name)) {
    return {
      valid: false,
      error: "Template name can only contain lowercase letters, digits, and hyphens.",
    };
  }
  if (!TEMPLATE_NAME_REGEX.test(name)) {
    return {
      valid: false,
      error: TEMPLATE_NAME_RULE,
    };
  }
  return { valid: true };
}
