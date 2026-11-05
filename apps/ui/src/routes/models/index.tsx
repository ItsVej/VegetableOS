import { createFileRoute } from "@tanstack/react-router";
import { Models } from "@/components/models";
export const Route = createFileRoute("/models/")({
  component: () => (
    <main className="models-page">
      <h1 className="sr-only">Model connections</h1>
      <Models />
    </main>
  ),
});
