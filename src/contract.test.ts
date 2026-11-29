import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { SESSION_KEYS, STATUSES } from "./contract.ts";

const fixture = JSON.parse(readFileSync(new URL("../tests/fixtures/session.json", import.meta.url), "utf8"));

test("Session fields match what hub-core serializes", () => {
  assert.deepEqual(Object.keys(fixture).sort(), Object.keys(SESSION_KEYS).sort());
  assert.ok((STATUSES as string[]).includes(fixture.status));
});
