// What the console calls the agents and the reader's rooms, read from the console's own routes under the reader's
// session: the siren names a request by a registration name alone. A read that fails leaves the registration names.

import { onMounted, shallowRef } from "vue";

import type { ShallowRef } from "vue";
import type { Translate } from "bmo-ui/shared/wording";

import type { AgentMode } from "./shapes";

export interface ConsoleNames {
  agents: readonly { name: string; label: string | null; defaultAnswerer: boolean }[];
  rooms: readonly { chatId: number; title: string }[];
  // What a room calls the agent answering every room that names none; empty while it is not known.
  chatLabel: string;
}

const CHAT_PREFIX = "chat:";

const MODEL_LABELS: Record<string, string> = {
  "gpt-5.6-sol": "GPT-5.6 Sol",
  "gpt-5.6-terra": "GPT-5.6 Terra",
  "gpt-5.6-luna": "GPT-5.6 Luna",
  "gpt-6-astra": "GPT-6 Astra",
  "qwen3-27b": "Qwen3 27B"
};

const CLAUDE_MODEL = /^claude-([a-z]+)((?:-\d+)+)$/;
const BUILD_DATE = /^\d{8}$/;

const MODE_NAMES: Record<Exclude<AgentMode, "registered">, string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  openrouter: "OpenRouter",
  deepseek: "DeepSeek",
  anthropic: "Anthropic API"
};

export function modelLabel(model: string): string {
  const known = MODEL_LABELS[model];

  if (known !== undefined) return known;

  const [, family = "", generation = ""] = CLAUDE_MODEL.exec(model) ?? [];
  const parts = generation.slice(1).split("-").filter((part) => part !== "" && !BUILD_DATE.test(part));

  return parts.length === 0 ? model : `${family.charAt(0).toUpperCase()}${family.slice(1)} ${parts.join(".")}`;
}

export function modeLabel(t: Translate, mode: AgentMode): string {
  return mode === "registered" ? t("cache-siren.label.mode_registered") : MODE_NAMES[mode];
}

export function chatIdOf(name: string): number | null {
  if (!name.startsWith(CHAT_PREFIX)) return null;

  const chatId = Number(name.slice(CHAT_PREFIX.length));

  return Number.isSafeInteger(chatId) ? chatId : null;
}

export function agentLabel(names: ConsoleNames, name: string): string {
  return names.agents.find((agent) => agent.name === name)?.label || name;
}

export function roomTitle(names: ConsoleNames, chatId: number): string {
  return names.rooms.find((room) => room.chatId === chatId)?.title ?? String(chatId);
}

export function useConsoleNames(): ShallowRef<ConsoleNames> {
  const names = shallowRef<ConsoleNames>({ agents: [], rooms: [], chatLabel: "" });

  onMounted(async () => {
    const [list, rooms] = await Promise.all([
      $fetch<{ agents: ConsoleNames["agents"] }>("/api/agents").catch(() => null),
      $fetch<ConsoleNames["rooms"]>("/api/rooms").catch(() => null)
    ]);
    const agents = list?.agents ?? [];

    names.value = { agents, rooms: rooms ?? [], chatLabel: agents.find((agent) => agent.defaultAnswerer)?.label ?? "" };
  });

  return names;
}
