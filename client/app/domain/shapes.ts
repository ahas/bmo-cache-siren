// What the siren screen reads: the daemon's answers put in the screen's shape.

/** The harnesses a request may have gone out on, by the names the console gives them. */
export const HARNESS_NAMES = ["claude-code", "codex", "openrouter", "registered", "deepseek", "anthropic"] as const;

export type AgentMode = (typeof HARNESS_NAMES)[number];

export interface SirenCause {
  // A document a session reads was written, the code went live, or the line a session is opened on moved with it.
  why: "reload" | "deploy" | "launch";
  // The document, or the commit, or the part of the line that moved.
  detail: string;
  at: number;
}

// One request as the cache siren saw it: which session made it, on what model, whether it went to the cache or
// burned new tokens, and how loud that is.
export interface SirenEvent {
  // The siren's own event number, which only grows and carries on across restarts.
  seq: number;
  // The second the request was made, which carries a press on the row to the place in the agent's log where
  // that request stands, and which the screen writes as a clock; null where the feed is too old to carry it.
  atSeconds: number | null;
  project: string;
  session: string;
  // Which agent made the request, by its registration name. A request the console has no ground to name one
  // for says nothing rather than guessing.
  agent: string | null;
  // The harness the request went out on, as the siren names it; null for a siren's own row, which a harness
  // did not make.
  mode: AgentMode | null;
  model: string;
  kind: string;
  level: string;
  note: string;
  // Why the prefix moved, where this request lost one and a move is on record in the gap before it.
  cause: SirenCause | null;
  newTokens: number;
  readTokens: number;
}

// The siren's own switch, the cache lifetime it assumes and the new tokens that make a cold or growth request
// red: the three settings `GET /settings` answers.
export interface SirenSettings {
  armed: boolean;
  ttlMs: number;
  threshold: number;
}

// The siren itself: whether it is up, the sums it keeps over its window, and how much new token has gone out
// lately — the last ten minutes a minute at a time, and the last one alone, both counted from the events it
// hands back. It keeps no quota source and no count of the files it watches, so the screen carries neither.
export interface SirenWatch {
  reachable: boolean;
  // When the sums start: the oldest event the siren holds.
  since: number | null;
  newLastMinute: number;
  perMinute: number[];
  // The sessions that saw a request in the last half hour.
  sessions30m: number;
  // The sirens raised over the window, and the sums the siren keeps over it.
  sirenCount: number;
  // Cached tokens over cached and new tokens, 0 to 1; null with neither.
  cacheShare: number | null;
  coldCount: number;
  settings: SirenSettings;
  events: SirenEvent[];
  // Whether the siren held more events than the screen asked for. It keeps a ring rather than a history, so
  // this says a reader who has scrolled to the foot has reached the end of what there is.
  hasMore: boolean;
}
