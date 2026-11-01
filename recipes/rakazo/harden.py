#!/usr/bin/env python3
"""Apply deterministic restrictions to the digest-verified upstream source before building."""
from pathlib import Path
import re
import sys


def harden(root):
    root = Path(root)
    tools = root / 'packages/adapters/src/builtin-tools.ts'
    text = tools.read_text()
    marker = '\nexport const agentConnectionTools:'
    if text.count(marker) != 1: raise ValueError("builtin tool marker missing/ambiguous")
    text = text.replace(marker, '''
// VegetableOS: remove mutation tools before any runtime selects its tools.
for (let i = builtinAgentTools.length - 1; i >= 0; i--) {
  if (["skill_create", "skill_update", "skill_delete"].includes(builtinAgentTools[i]!.name)) builtinAgentTools.splice(i, 1);
}
export const agentConnectionTools:''')
    tools.write_text(text)
    # Even a forged tool invocation cannot reach the mutation implementation.
    tools = root / 'packages/adapters/src/skill-tools.ts'
    text = tools.read_text()
    for name in ('skillCreateFromTool','skillUpdateFromTool','skillDeleteFromTool'):
        pattern = r'(export async function ' + name + r'\([\s\S]*?\n\): Promise<[^\n]+> \{)'
        text, count = re.subn(pattern, r'\1\n  throw new Error("Skills are catalog-only on VegetableOS");', text)
        if count != 1: raise ValueError("patch marker missing/ambiguous: " + name)
    tools.write_text(text)
    service = root / 'apps/api/src/agent-skills.ts'
    text = service.read_text()
    for name in ('create', 'update', 'remove'):
        pattern = r'(    async ' + name + r'\([\s\S]*?\): Promise<[^\n]+> \{)'
        text, count = re.subn(pattern, r'\1\n      throw new Error("Skills are catalog-only on VegetableOS");', text)
        if count != 1: raise ValueError("patch marker missing/ambiguous: " + name)
    service.write_text(text)
    # All resolved model material is scoped to the broker; no stored provider keys.
    executor = root / 'packages/adapters/src/executor.ts'
    text = executor.read_text()
    start = text.index('async function resolveModelKeyMaterial(')
    boundary = text.index('  if (credential) {', start)
    text = text[:boundary] + '''  if (provider !== OPENAI_COMPATIBLE_PROVIDER_ID) throw new Error("Broker provider required");
  const taskToken = process.env.VEG_BROKER_TASK_TOKEN;
  if (!taskToken) throw new Error("Broker task capability missing");
  return {apiKey: taskToken, baseUrl: "http://10.231.0.1:8444/v1", allowPrivateEndpoint: true, redact: [taskToken]};
''' + text[boundary:]
    marker = '      !credential &&'
    if text.count(marker) != 1: raise ValueError('connected credential guard missing')
    text = text.replace(marker, '      provider !== OPENAI_COMPATIBLE_PROVIDER_ID && !credential &&')
    executor.write_text(text)
    selection = root / 'packages/adapters/src/model-selection.ts'
    text = selection.read_text()
    start = text.index('export async function validateConnectedModelChoice(')
    boundary = text.index(') {', start) + 3
    text = text[:boundary] + '\n  if (provider === OPENAI_COMPATIBLE_PROVIDER_ID) return modelId === "gpt-5.4" ? undefined : "Broker model required";\n' + text[boundary:]
    start = text.index('export function pinnedModelCredentialError(')
    boundary = text.index('  if (!choice.modelProvider', start)
    text = text[:boundary] + '  if (choice.modelProvider === OPENAI_COMPATIBLE_PROVIDER_ID) return choice.modelId === "gpt-5.4" ? undefined : "Broker model required";\n' + text[boundary:]
    selection.write_text(text)
    roles = root / 'packages/adapters/src/model-roles.ts'
    text = roles.read_text()
    marker = 'Boolean(credential || (provider && provider === input.hostedProvider))'
    if text.count(marker) != 1: raise ValueError('configured model guard missing')
    text = text.replace(marker, 'Boolean(provider === "openai-compatible" || credential || (provider && provider === input.hostedProvider))')
    roles.write_text(text)
    # Expo alone uses the explicit platform CONNECT proxy, not Node env proxy flags.
    expo = root / 'packages/adapters/src/expo-push.ts'
    text = expo.read_text()
    marker = 'const EXPO_PUSH_URL ='
    if text.count(marker) != 1 or text.count('await fetch(url, {') != 1:
        raise ValueError('Expo patch marker missing/ambiguous')
    text = 'import { ProxyAgent } from "undici";\nimport { dispatcherFetch } from "./undici-fetch.js";\n' + text
    text = text.replace(marker, 'const expoDispatcher = new ProxyAgent("http://10.231.0.1:4750");\n' + marker)
    text = text.replace('await fetch(url, {', 'await dispatcherFetch(url, { ...{dispatcher: expoDispatcher},')
    expo.write_text(text)
    # Empty catalog is deliberate: catalog has no approved Rakazo skills yet.
    skills = root / 'packages/adapters/src/builtin-skills.ts'
    text = skills.read_text()
    marker = '}> = SKILLS.map'
    if text.count(marker) != 1: raise ValueError('builtin skill catalog marker missing')
    text = text.replace(marker, '}> = SKILLS.slice(0, 0).map')
    skills.write_text(text)


if __name__ == '__main__':
    harden(sys.argv[1])
