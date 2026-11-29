import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { applyChange, fromSnapshot, type ChangeRecord, type HubState, type Session, type Snapshot } from "./sessions.ts";

/** Live hub state: listens for `hub_changed` first, then loads the snapshot (spec §3). */
export interface AgentActions {
  markSeen: (s: Session) => void;
  /** Resolves to "window", "unavailable", "denied" or "unsupported". */
  focus: (s: Session) => Promise<string>;
  snooze: (s: Session, minutes: number) => void;
}

export function useAgents(): { state: HubState | null; error: string | null; actions: AgentActions } {
  const [state, setState] = useState<HubState | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current: HubState | null = null;
    let pending: ChangeRecord[] = [];
    let disposed = false;

    const load = async () => {
      try {
        let next = fromSnapshot(await invoke<Snapshot>("get_snapshot"));
        for (const change of pending) next = applyChange(next, change) ?? next;
        pending = [];
        current = next;
        if (!disposed) {
          setState(next);
          setError(null);
        }
      } catch (e) {
        if (!disposed) setError(String(e));
      }
    };

    const unlisten = listen<ChangeRecord>("hub_changed", ({ payload }) => {
      if (!current) {
        pending.push(payload);
        return;
      }
      const next = applyChange(current, payload);
      if (next === null) {
        // Missed a revision: start over from a fresh snapshot.
        current = null;
        pending = [payload];
        void load();
        return;
      }
      current = next;
      setState(next);
    });
    void unlisten.then(load);

    return () => {
      disposed = true;
      void unlisten.then((stop) => stop());
    };
  }, []);

  // The hub answers with a hub_changed event; nothing to update here.
  const call = (command: string, s: Session, extra: Record<string, unknown> = {}) => {
    const key = { hostId: s.hostId, agentType: s.agentType, sessionId: s.sessionId };
    invoke(command, { key, turnCount: s.turnCount, ...extra }).catch((e) => setError(String(e)));
  };
  const actions: AgentActions = {
    markSeen: (s) => call("mark_seen", s),
    focus: (s) =>
      invoke<string>("focus_session", { key: { hostId: s.hostId, agentType: s.agentType, sessionId: s.sessionId } }).catch(
        () => "unavailable",
      ),
    snooze: (s, minutes) => call("snooze_turn", s, { minutes }),
  };

  return { state, error, actions };
}
