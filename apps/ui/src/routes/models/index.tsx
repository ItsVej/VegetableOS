import { createFileRoute } from "@tanstack/react-router";
import { Models } from "@/components/models";
export const Route = createFileRoute("/models/")({
  component: () => (
    <main className="models-page">
      <Models />
    </main>
  ),
});
