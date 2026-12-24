// The siren daemon as the screen calls it, through the console's relay (`docs/api.md`): its sums, its settings and
// the newest of its events, put in the screen's shape. The daemon keeps a ring of events rather than a history, so
// the last minutes are counted from the whole ring and the screen shows one page of it.

import { relayCall } from "bmo-ui/app/domain/relay";

import { RUNNER_AGENTS } from "./siren";
import { HARNESS_NAMES } from "./shapes";

import type { AgentMode, SirenEvent, SirenWatch } from "./shapes";

export const SERVICE = "cache-siren";
export const SIREN_PAGE_SIZE = 60;
export const SIREN_MAX = 600;

const MINUTE_MS = 60_000;
const MINUTES_SHOWN = 10;
const SESSIONS_MOVING_MS = 30 * MINUTE_MS;

interface SessionStats {
  lastAt?: number;
  newTokenCount?: number;
  cachedTokenCount?: number;
  coldCount?: number;
}

interface Stats {
  since?: number;
  sirenCount?: number;
  sessions?: SessionStats[];
}

interface Settings {
  armed?: boolean;
  ttlMs?: number;
  threshold?: number;
}

interface EventData {
  sessionId?: string | null;
  modelName?: string;
  at?: number;
  harnessName?: string;
  kind?: string;
  level?: string;
  note?: string;
  newTokenCount?: number;
  cachedTokenCount?: number;
  projectName?: string;
  directoryName?: string;
}

interface EventRow {
  id?: number;
  kind?: string;
  at?: number;
  data?: EventData;
}

// One event as the screen reads it, with its moment kept whole for the minute the figures are counted in.
interface ReadRow {
  event: SirenEvent;
  at: number | null;
  usage: boolean;
}

export async function readSiren(limit: number = SIREN_PAGE_SIZE, now: number = Date.now()): Promise<SirenWatch> {
  const asked = Math.min(Math.max(limit, 1), SIREN_MAX);
  const [stats, settings, page] = await Promise.all([
    relayCall<Stats>(SERVICE, "/stats"),
    relayCall<Settings>(SERVICE, "/settings"),
    // A reader asking for JSON is answered a page instead of the stream.
    relayCall<{ items?: EventRow[] }>(SERVICE, `/events?limit=${SIREN_MAX}`, { headers: { accept: "application/json" } })
  ]);
  // Newest first: the page holds its events oldest first, and the screen reads downward.
  const rows = (page.items ?? [])
    .map(asRow)
    .filter((row): row is ReadRow => row !== null)
    .sort((left, right) => right.event.seq - left.event.seq);
  const sessions = stats.sessions ?? [];
  const cached = sum(sessions.map((session) => session.cachedTokenCount));
  const newTokens = sum(sessions.map((session) => session.newTokenCount));
  const minutes = countMinutes(rows, now);

  return {
    reachable: true,
    since: typeof stats.since === "number" ? stats.since : null,
    newLastMinute: rows
      .filter((row) => row.usage && row.at !== null && row.at >= now - MINUTE_MS)
      .reduce((total, row) => total + row.event.newTokens, 0),
    perMinute: minutes,
    sessions30m: sessions.filter((session) => typeof session.lastAt === "number" && session.lastAt >= now - SESSIONS_MOVING_MS).length,
    sirenCount: stats.sirenCount ?? 0,
    cacheShare: cached + newTokens > 0 ? cached / (cached + newTokens) : null,
    coldCount: sum(sessions.map((session) => session.coldCount)),
    settings: { armed: settings.armed === true, ttlMs: settings.ttlMs ?? 0, threshold: settings.threshold ?? 0 },
    events: rows.slice(0, asked).map((row) => row.event),
    hasMore: rows.length > asked && asked < SIREN_MAX
  };
}

function sum(values: (number | undefined)[]): number {
  return values.reduce<number>((total, value) => total + (typeof value === "number" ? value : 0), 0);
}

// The last ten minutes, a minute to a bucket oldest first, each holding the new tokens of its requests.
function countMinutes(rows: ReadRow[], now: number): number[] {
  const start = now - MINUTES_SHOWN * MINUTE_MS;
  const minutes = Array.from({ length: MINUTES_SHOWN }, () => 0);

  for (const row of rows) {
    if (!row.usage || row.at === null) continue;

    const at = Math.floor((row.at - start) / MINUTE_MS);

    if (at >= 0 && at < MINUTES_SHOWN) minutes[at] = (minutes[at] ?? 0) + row.event.newTokens;
  }

  return minutes;
}

function asRow(row: EventRow): ReadRow | null {
  const seq = row.id ?? 0;
  const data = row.data ?? {};
  const common = {
    seq,
    project: data.projectName ?? "",
    kind: data.kind ?? "",
    note: data.note ?? "",
    cause: null,
    newTokens: data.newTokenCount ?? 0,
    readTokens: data.cachedTokenCount ?? 0,
    // A session's number cut to the few characters that tell one from another.
    session: (data.sessionId ?? "").slice(0, 8)
  };

  if (row.kind === "usage.created") {
    const at = typeof data.at === "number" ? data.at : null;

    return {
      at,
      usage: true,
      event: {
        ...common,
        atSeconds: at === null ? null : Math.floor(at / 1000),
        agent: agentOf(data.projectName, data.directoryName),
        mode: modeOf(data.harnessName),
        model: data.modelName ?? "",
        level: data.level ?? "info"
      }
    };
  }

  // A siren's own row: raised by a red request or a burst, and made by no harness.
  if (row.kind === "siren.sounded") {
    const at = typeof data.at === "number" ? data.at : typeof row.at === "number" ? row.at : null;

    return {
      at,
      usage: false,
      event: { ...common, atSeconds: at === null ? null : Math.floor(at / 1000), agent: agentOf(data.projectName), mode: null, model: "", level: "red" }
    };
  }

  // A settings change is a fact about the siren, and the list is the requests.
  return null;
}

// A harness the screen does not know, or none at all, is read as Claude Code's.
function modeOf(harness: string | undefined): AgentMode {
  return HARNESS_NAMES.find((name) => name === harness) ?? "claude-code";
}

// A runner works in a directory of its own name outside the repository; every other request is left unnamed.
function agentOf(project = "", directory = ""): string | null {
  return RUNNER_AGENTS.find((name) => directory === name && project.endsWith(`-${name}`)) ?? null;
}
