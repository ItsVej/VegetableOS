import { WorkspaceAgents } from "./workspace-agents";
import { WorkspaceSkills } from "./workspace-skills";

export function WorkspaceAgentContextTab({ node, workspace }: { node: string; workspace: string }) {
  const target = `${node}/${workspace}`;
  return (
    <>
      <section className="panel">
        <WorkspaceAgents workspace={target} />
      </section>
      <section className="panel">
        <WorkspaceSkills workspace={target} />
      </section>
    </>
  );
}
