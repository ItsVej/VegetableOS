"""Read installed skill metadata as the workspace user; never run skill code."""
import json
from pathlib import Path


def inventory(home, workspace=None):
    seen = set()
    skills = []
    sources = [(home / source, '~/' + source) for source in ('.agents/skills', '.codex/skills', '.claude/skills', '.config/opencode/skills', '.gemini/skills', '.grok/skills')]
    if workspace is not None:
        sources.extend((workspace / source, str(workspace / source)) for source in ('.agents/skills', '.claude/skills', '.opencode/skills'))
    for root, location in sources:
        if not root.is_dir():
            continue
        for folder in sorted(root.iterdir()):
            if len(skills) >= 512:
                break
            document = folder / 'SKILL.md'
            try:
                resolved = document.resolve()
                if resolved in seen or not document.is_file():
                    continue
                with document.open() as file:
                    text = file.read(65536)
                if not text.startswith('---\n'):
                    continue
                metadata = text.split('---', 2)[1]
                description = ''
                lines = metadata.splitlines()
                for index, line in enumerate(lines):
                    if not line.startswith('description:'):
                        continue
                    description = line.split(':', 1)[1].strip().strip('\"\'')
                    if description in ('>', '|', '>-', '|-'):
                        parts = []
                        for continuation in lines[index + 1:]:
                            if continuation and not continuation[0].isspace():
                                break
                            parts.append(continuation.strip())
                        description = ' '.join(parts)
                    break
                seen.add(resolved)
                skills.append({'name': folder.name[:128], 'description': description[:512], 'location': location + '/' + folder.name})
            except (OSError, ValueError, UnicodeError):
                continue
    return {'state': 'running', 'skills': skills}


if __name__ == '__main__':
    print(json.dumps(inventory(Path.home(), Path('/workspace'))))
