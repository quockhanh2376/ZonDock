import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AGENT_NAMES } from "./AgentCard.tsx";

interface HookStatus {
  agent: string;
  installed: number;
  expected: number;
  path: string;
}

const NOTES: Record<string, string> = {
  codex: "Codex chỉ chạy hook sau khi bạn duyệt (trust) trong Codex.",
  kiro: "Cần Kiro CLI V3; trạng thái chờ duyệt cần bản 3.4 trở lên.",
  antigravity: "Antigravity không có hook chờ duyệt nên thẻ không hiện Chờ duyệt.",
};

/** Spec §10 Integrations: hook status per agent, install or remove with one click. */
export function Integrations() {
  const [rows, setRows] = useState<HookStatus[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    invoke<HookStatus[]>("integrations")
      .then(setRows)
      .catch((e) => setError(String(e)));
  useEffect(() => {
    void load();
  }, []);

  const toggle = async (row: HookStatus) => {
    setBusy(row.agent);
    setError(null);
    try {
      await invoke("set_integration", { agent: row.agent, enabled: row.installed === 0 });
    } catch (e) {
      setError(String(e));
    }
    setBusy(null);
    void load();
  };

  return (
    <section aria-labelledby="integrations-title" className="flex flex-col gap-2">
      <h2 id="integrations-title" className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
        Integrations
      </h2>
      {error && (
        <p role="alert" className="text-sm text-red-600 dark:text-red-400">
          {error}
        </p>
      )}
      {rows?.map((row) => {
        const state =
          row.installed === 0 ? "Chưa cài" : row.installed === row.expected ? "Đã cài" : `Thiếu ${row.expected - row.installed}/${row.expected}`;
        return (
          <div
            key={row.agent}
            className="flex items-center gap-3 rounded-lg border border-zinc-200 bg-white px-3 py-2 dark:border-zinc-700 dark:bg-zinc-800"
          >
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">
                {AGENT_NAMES[row.agent] ?? row.agent}{" "}
                <span className={row.installed === row.expected ? "text-emerald-600 dark:text-emerald-400" : "text-zinc-500 dark:text-zinc-400"}>
                  · {state}
                </span>
              </p>
              <p className="truncate text-xs text-zinc-500 dark:text-zinc-400" title={row.path}>
                {row.path}
              </p>
              {NOTES[row.agent] && <p className="text-xs text-zinc-500 dark:text-zinc-400">{NOTES[row.agent]}</p>}
            </div>
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void toggle(row)}
              className="rounded-md border border-zinc-300 px-2 py-1 text-xs font-medium hover:bg-zinc-100 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-sky-500 dark:border-zinc-600 dark:hover:bg-zinc-700"
            >
              {busy === row.agent ? "…" : row.installed === 0 ? "Cài" : "Gỡ"}
            </button>
          </div>
        );
      })}
    </section>
  );
}
