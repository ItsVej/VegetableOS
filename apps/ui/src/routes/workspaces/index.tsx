import { createFileRoute } from "@tanstack/react-router";
import { WorkspacesOverview } from "@/components/workspaces-overview";
export const Route = createFileRoute("/workspaces/")({ component: WorkspacesOverview });
