import { createFileRoute } from "@tanstack/react-router";
import { Chat } from "../assistant/-chat";
export const Route = createFileRoute("/settings/assistant")({ component: Chat });
