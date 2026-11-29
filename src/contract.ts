// Contract with crates/hub-core: every Session field, exactly once. `tsc` (npm run build) fails if
// this drifts from src/sessions.ts; src/contract.test.ts checks it against tests/fixtures/session.json,
// which a Rust test checks against what hub-core serializes.
import type { Session, Status } from "./sessions.ts";

export const SESSION_KEYS = {
  hostId: true,
  agentType: true,
  sessionId: true,
  status: true,
  turnId: true,
  turnCount: true,
  projectName: true,
  windowHint: true,
  unseen: true,
  snoozedUntil: true,
  needsVerify: true,
  updatedAt: true,
  revision: true,
} satisfies Record<keyof Session, true>;

export const STATUSES = ["running", "waiting-permission", "completed", "error", "idle"] satisfies Status[];
