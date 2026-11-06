import { createFileRoute } from "@tanstack/react-router";
import { Home } from "@/components/home";
export const Route = createFileRoute("/settings/safety")({ component: () => <Home area="safety" /> });
