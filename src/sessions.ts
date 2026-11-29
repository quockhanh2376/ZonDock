// Mirrors the JSON of hub-core (crates/hub-core/src/store.rs).
// shortcut: hand-written types; generate them from the Rust schema (spec §8) when the schema grows.

export type Status = "running" | "waiting-permission" | "completed" | "error" | "idle";

export interface Session {
  hostId: string;
  agentType: string;
  sessionId: string;
  status: Status;
  turnId: string | null;
  turnCount: number;
  projectName: string | null;
  unseen: boolean;
  needsVerify: boolean;
  updatedAt: string;
  revision: number;
}

export interface Snapshot {
  revision: number;
  sessions: Session[];
}

export type ChangeRecord = { revision: number } & ({ session: Session } | { notification: unknown });

export interface HubState {
  revision: number;
  sessions: Map<string, Session>;
}

const key = (s: Session) => `${s.hostId}\u0000${s.agentType}\u0000${s.sessionId}`;

export function fromSnapshot(snapshot: Snapshot): HubState {
  return { revision: snapshot.revision, sessions: new Map(snapshot.sessions.map((s) => [key(s), s])) };
}

/** Applies one change in order. Returns null on a revision gap: reload the snapshot. */
export function applyChange(state: HubState, change: ChangeRecord): HubState | null {
  if (change.revision <= state.revision) return state;
  if (change.revision > state.revision + 1) return null;
  const sessions = new Map(state.sessions);
  if ("session" in change) sessions.set(key(change.session), change.session);
  return { revision: change.revision, sessions };
}

// Spec W5: waiting for approval, finished-unseen, finished, running, idle; newest first within a group.
function rank(s: Session): number {
  if (s.status === "waiting-permission") return 0;
  const finished = s.status === "completed" || s.status === "error";
  if (finished) return s.unseen ? 1 : 2;
  return s.status === "running" ? 3 : 4;
}

export function sortSessions(sessions: Iterable<Session>): Session[] {
  return [...sessions].sort((a, b) => rank(a) - rank(b) || b.updatedAt.localeCompare(a.updatedAt));
}
