import { createFileRoute } from "@tanstack/react-router";
import { Chat } from "./-chat";
export const Route = createFileRoute("/assistant/")({ component: Chat });
