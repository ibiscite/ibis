import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import type { AgentApp, Problem } from "../bindings";
import { type MessageId, useInterfaceMessages } from "../i18n";
import { Button } from "../ui/Button";
import { Group, Note, Row, Section } from "../ui/Layout";
import { rowDetails } from "./declaration";
import { useSettingsRequests } from "./useSettingsRequests";

type Api = {
  agentApps: () => Promise<AgentApp[]>;
  connectAgentApp: (id: string, replace: boolean, expected: string) => Promise<AgentApp[]>;
  disconnectAgentApp: (id: string, expected: string) => Promise<AgentApp[]>;
};
const STATES = {
  "not-connected": "ai-apps-not-connected", connected: "ai-apps-connected", stale: "ai-apps-stale",
  different: "ai-apps-different", plugin: "ai-apps-plugin",
} as const satisfies Partial<Record<AgentApp["state"], MessageId>>;
const ACTIONS = {
  "not-connected": "ai-apps-connect", connected: "ai-apps-disconnect", stale: "ai-apps-repair", different: "ai-apps-replace",
} as const satisfies Partial<Record<AgentApp["state"], MessageId>>;

export function AiApps({ api, highlighted, refresh = 0 }: { api: Api; highlighted: string | null; refresh?: number }) {
  const { text } = useInterfaceMessages();
  const [apps, setApps] = useState<AgentApp[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<{ id?: string; detail?: string } | null>(null);
  const { read: reload, begin, isPending } = useSettingsRequests(api.agentApps, (next) => {
    setApps(next); setFailed((previous) => previous?.detail ? previous : null);
  }, () => setFailed((previous) => previous ?? {}));
  const pendingRead = useRef(false);
  const read = useCallback(() => {
    if (document.visibilityState === "hidden") return;
    if (isPending()) pendingRead.current = true;
    else reload();
  }, [reload, isPending]);
  useEffect(() => {
    void refresh;
    read();
    window.addEventListener("focus", read);
    document.addEventListener("visibilitychange", read);
    return () => { window.removeEventListener("focus", read); document.removeEventListener("visibilitychange", read); };
  }, [read, refresh]);
  const change = (app: AgentApp) => {
    if (isPending()) return;
    const request = begin(app.id);
    setBusy(true); setFailed(null);
    const operation = app.state === "connected" ? api.disconnectAgentApp(app.id, app.revision) : api.connectAgentApp(app.id, app.state === "different", app.revision);
    void operation.then((next) => {
      if (request.current()) setApps(next);
    }, (error: unknown) => {
      if (request.current()) {
        const problem = typeof error === "object" && error !== null ? error as Partial<Problem> : null;
        setFailed({ id: app.id, detail: problem?.message?.args?.detail });
      }
    }).finally(() => {
      if (request.current()) setBusy(false);
      request.finish();
      if (pendingRead.current) { pendingRead.current = false; read(); }
    });
  };
  return <Section id="agent-apps" title={rowDetails("agent-apps", text).label}>
    <Group>
      {!apps && <Row label={text("ai-apps-checking")} pending={!failed} />}
      {apps?.map((app) => {
        const description = app.state === "blocked" || app.state === "by-hand" ? app.detail : text(STATES[app.state]);
        const action = app.state in ACTIONS ? ACTIONS[app.state as keyof typeof ACTIONS] : null;
        const detail = failed?.id === app.id ? failed.detail : undefined;
        const note = detail ?? (app.state === "different" ? app.diff : null);
        return <Row key={app.id} id={`agent-app-${app.id}`} label={app.name} description={description} highlighted={highlighted === "agent-apps"}
          note={app.needs_command && !app.ibis_on_path && app.state !== "plugin" && text("ai-apps-command-needed")}>
          {action && <Button aria-labelledby={`agent-app-${app.id}-action agent-app-${app.id}`} isDisabled={busy} onPress={() => change(app)}><span id={`agent-app-${app.id}-action`}>{text(action)}</span></Button>}
          {note && <Note problem={Boolean(detail)}><code dir="ltr">{note.split("\n").map((line, index) => <Fragment key={`${index}:${line}`}>{index > 0 && <br />}<span>{line}</span></Fragment>)}</code></Note>}
        </Row>;
      })}
    </Group>
    {failed && <Note problem role="alert">{text("ai-apps-failed")}</Note>}
    <Note>{text("ai-apps-kept")}</Note>
  </Section>;
}
