import { useEffect, useState } from "react";
import { AgentCard } from "./AgentCard.tsx";
import { sortSessions } from "./sessions.ts";
import { useAgents } from "./useAgents.ts";

export function App() {
  const { state, error, actions } = useAgents();
  // Re-sort periodically so snoozed turns come back when their reminder is due.
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 30_000);
    return () => clearInterval(timer);
  }, []);
  const sessions = state ? sortSessions(state.sessions.values(), now) : [];
  return (
    <main className="min-h-screen bg-zinc-100 p-3 text-zinc-900 dark:bg-zinc-900 dark:text-zinc-100">
      <h1 className="mb-3 text-sm font-semibold tracking-wide">ZonDock</h1>
      {error ? (
        <p role="alert" className="text-sm text-red-600 dark:text-red-400">
          Không đọc được hub: {error}
        </p>
      ) : state && sessions.length === 0 ? (
        <p className="text-sm text-zinc-500 dark:text-zinc-400">
          Chưa có phiên agent nào. Nối hook bằng <code>zondock-ctl hook --agent claude-code</code>.
        </p>
      ) : (
        <ul aria-live="polite" className="flex flex-col gap-2">
          {sessions.map((s) => (
            <AgentCard key={`${s.hostId}/${s.agentType}/${s.sessionId}`} session={s} now={now} actions={actions} />
          ))}
        </ul>
      )}
    </main>
  );
}
