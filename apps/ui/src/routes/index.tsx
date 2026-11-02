import { createFileRoute } from "@tanstack/react-router";
import { Entry } from "../components/entry";

export const Route = createFileRoute("/")({ component: Entry });
