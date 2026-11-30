import { test } from "node:test";
import assert from "node:assert/strict";
import { applyChange, fromSnapshot, needsLook, sortSessions, type Session } from "./sessions.ts";

const session = (id: string, status: Session["status"], unseen = false, updatedAt = "2026-11-29T01:00:00Z"): Session => ({
  hostId: "h",
  agentType: "claude-code",
  sessionId: id,
  status,
  turnId: null,
  turnCount: 1,
  projectName: null,
  unseen,
  snoozedUntil: null,
  windowHint: null,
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
  ], new Date()).map((s) => s.sessionId);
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

test("a snoozed turn sinks until its reminder is due", () => {
  const snoozed = { ...session("snoozed", "completed", true, "2026-11-29T03:00:00Z"), snoozedUntil: "2026-11-29T04:00:00Z" };
  const sessions = [snoozed, session("seen", "completed", false, "2026-11-29T01:00:00Z"), session("unseen", "completed", true)];
  const at = (iso: string) => sortSessions(sessions, new Date(iso)).map((s) => s.sessionId);
  assert.deepEqual(at("2026-11-29T03:30:00Z"), ["unseen", "snoozed", "seen"]);
  assert.deepEqual(at("2026-11-29T04:00:00Z"), ["snoozed", "unseen", "seen"]);
});

test("an idle session is never flagged new", () => {
  assert.equal(needsLook(session("i", "idle", true), new Date()), false);
  assert.equal(needsLook(session("d", "completed", true), new Date()), true);
});
