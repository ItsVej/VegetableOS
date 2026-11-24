import { WorkspaceAgents } from "./workspace-agents";
import { WorkspaceSkills } from "./workspace-skills";

export function WorkspaceAgentContextTab({
  node,
  workspace,
  kind,
}: {
  node: string;
  workspace: string;
  kind?: "windows" | undefined;
}) {
  const scope = kind === "windows" ? `winn-${node.replace(/^node-/, "")}` : node;
  const target = `${scope}/${workspace}`;
  return (
    <>
      <section className="panel">
        <WorkspaceAgents workspace={target} node={node} kind={kind} />
      </section>
      <section className="panel">
        <WorkspaceSkills workspace={target} kind={kind} />
      </section>
    </>
  );
}
