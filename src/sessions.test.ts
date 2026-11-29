import { test } from "node:test";
import assert from "node:assert/strict";
import { applyChange, fromSnapshot, sortSessions, type Session } from "./sessions.ts";

const session = (id: string, status: Session["status"], unseen = false, updatedAt = "2026-11-29T01:00:00Z"): Session => ({
  hostId: "h",
  agentType: "claude-code",
  sessionId: id,
  status,
  turnId: null,
  turnCount: 1,
  projectName: null,
  unseen,
  needsVerify: false,
  updatedAt,
  revision: 1,
});

test("sorts by attention, then newest", () => {
  const order = sortSessions([
    session("idle", "idle"),
    session("run", "running"),
    session("seen", "completed"),
    session("unseen", "completed", true),
    session("err-unseen", "error", true, "2026-11-29T02:00:00Z"),
    session("wait", "waiting-permission"),
  ]).map((s) => s.sessionId);
  assert.deepEqual(order, ["wait", "err-unseen", "unseen", "seen", "run", "idle"]);
});

test("applies changes in order, skips old ones, reports gaps", () => {
  let state = fromSnapshot({ revision: 1, sessions: [session("a", "running")] });
  assert.equal(applyChange(state, { revision: 1, session: session("a", "idle") }), state);
  assert.equal(applyChange(state, { revision: 3, session: session("a", "idle") }), null);
  state = applyChange(state, { revision: 2, session: session("a", "completed", true) })!;
  state = applyChange(state, { revision: 3, session: session("b", "running") })!;
  assert.equal(state.revision, 3);
  assert.deepEqual([...state.sessions.values()].map((s) => [s.sessionId, s.status]), [
    ["a", "completed"],
    ["b", "running"],
  ]);
});
