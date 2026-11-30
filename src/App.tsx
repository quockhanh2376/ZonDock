import { useEffect, useState } from "react";
import { Settings, X } from "lucide-react";
import { AgentCard } from "./AgentCard.tsx";
import { Integrations } from "./Integrations.tsx";
import { sortSessions } from "./sessions.ts";
import { useAgents } from "./useAgents.ts";

export function App() {
  const { state, error, actions } = useAgents();
  const [showSettings, setShowSettings] = useState(false);
  // Re-sort periodically so snoozed turns come back when their reminder is due.
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 30_000);
    return () => clearInterval(timer);
  }, []);
  const sessions = state ? sortSessions(state.sessions.values(), now) : [];
  const SettingsIcon = showSettings ? X : Settings;
  return (
    <main className="min-h-screen bg-zinc-100 p-3 text-zinc-900 dark:bg-zinc-900 dark:text-zinc-100">
      <header className="mb-3 flex items-center justify-between">
        <h1 className="text-sm font-semibold tracking-wide">ZonDock</h1>
        <button
          type="button"
          onClick={() => setShowSettings(!showSettings)}
          aria-label={showSettings ? "Đóng cài đặt" : "Cài đặt"}
          aria-expanded={showSettings}
          title={showSettings ? "Đóng cài đặt" : "Cài đặt"}
          className="rounded p-1 text-zinc-500 hover:bg-zinc-200 hover:text-zinc-800 focus-visible:outline-2 focus-visible:outline-sky-500 dark:text-zinc-400 dark:hover:bg-zinc-700 dark:hover:text-zinc-100"
        >
          <SettingsIcon aria-hidden className="size-4" />
        </button>
      </header>
      {showSettings ? (
        <Integrations />
      ) : error ? (
        <p role="alert" className="text-sm text-red-600 dark:text-red-400">
          Không đọc được hub: {error}
        </p>
      ) : state && sessions.length === 0 ? (
        <p className="text-sm text-zinc-500 dark:text-zinc-400">
          Chưa có phiên agent nào. Bấm{" "}
          <button type="button" onClick={() => setShowSettings(true)} className="font-medium text-sky-600 underline dark:text-sky-400">
            Cài đặt
          </button>{" "}
          để nối Claude Code, Codex hoặc Antigravity.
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
