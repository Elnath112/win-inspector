import { Icon } from "../shared/Icons";
import { useLanguage } from "../../hooks/useLanguage";
import { sessionAction } from "../../lib/live";
import type { Session } from "../../lib/tree";

export function SessionBar({
  session,
  onPause,
}: {
  session: Session;
  onPause: () => void;
}) {
  const { tr } = useLanguage();
  const { target } = session;
  const title = target.title.trim() || target.class;
  const state = sessionAction(session);
  const paused = state === "resume";
  const progress = [tr("연결 중"), session.source].join(" · ");
  return (
    <section className="session-bar" aria-label={tr("현재 세션")}>
      <span className="session-title" data-tip={title}>
        <strong>{title}</strong>
      </span>
      <span className="small-tag numeric">PID {target.pid}</span>
      <div className="session-action">
        {state === "wait" ? (
          <span
            className="connection-progress"
            role="status"
            aria-label={progress}
          />
        ) : state === "retry" ? (
          <button className="text-button" onClick={onPause}>
            <Icon name="reconnect" size={14} />
            {tr("재연결")}
          </button>
        ) : (
          <button className="text-button" onClick={onPause}>
            <Icon name={paused ? "play" : "pause"} size={14} />
            {paused ? tr("재개") : tr("중지")}
          </button>
        )}
      </div>
    </section>
  );
}
