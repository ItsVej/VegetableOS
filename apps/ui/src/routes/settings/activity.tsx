import { createFileRoute } from "@tanstack/react-router";
import { Home } from "@/components/home";
export const Route = createFileRoute("/settings/activity")({ component: () => <Home area="today" /> });
