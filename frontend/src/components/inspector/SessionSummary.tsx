import { useLanguage } from "../../hooks/useLanguage";
import { sessionState } from "../../lib/live";
import type { Session } from "../../lib/tree";
import { Icon } from "../shared/Icons";

const statusLabels = {
  failed: "연결 실패",
  paused: "중지됨",
  pending: "연결 중",
  live: "분석 중",
} as const;

export function SessionSummary({
  session,
  nodeCount,
  deferred,
}: {
  session: Session;
  nodeCount?: number;
  deferred?: boolean;
}) {
  const { tr, count } = useLanguage();
  const tree = typeof session.tree === "string" ? undefined : session.tree;
  const state = sessionState(session);
  const glyph =
    state === "failed"
      ? "statusError"
      : state === "live"
        ? "statusOk"
        : "statusWait";
  const status = tr(statusLabels[state]);
  const counts = tree?.counts;
  const stats: [string, number][] = counts
    ? [
        ["현재 요소", counts.received],
        ["트리 반영", counts.included],
        ["루트", counts.roots],
      ]
    : nodeCount !== undefined
      ? [["트리 반영", nodeCount]]
      : [];
  const warnings: [string, number][] = counts
    ? [
        ["자식 누락 부모", counts.incomplete_parents ?? 0],
        ["부모 미확인", counts.detached],
        ["보호 요소 제외", counts.protected],
        ["깊이 제한 제외", counts.depth_limited],
        ["순환 관계 제외", counts.cyclic],
      ]
    : [];

  return (
    <div className="session-summary">
      {nodeCount !== undefined && (
        <span className="numeric">{count(nodeCount, "node")}</span>
      )}
      <div className="capture-info">
        <span
          className="info-glyph"
          role="img"
          aria-label={tr("수집 정보") + " · " + status}
          aria-describedby="capture-details"
        >
          <Icon name="info" size={14} />
        </span>
        <div id="capture-details" role="tooltip">
          <strong className="capture-status">
            {status}
            <span data-state={state}>
              <Icon name={glyph} size={14} />
            </span>
          </strong>
          {session.error && session.error !== "연결 실패" && (
            <span>{tr(session.error)}</span>
          )}
          {session.diagnostic && <span>{session.diagnostic}</span>}
          {session.targetClosed && session.error !== "대상 종료" && (
            <span>{tr("대상 종료")}</span>
          )}
          {tree?.partial && <span>{tr("일부 수집")}</span>}
          {counts?.timed_out && <span>{tr("대기 시간 만료")}</span>}
          {stats.length > 0 && (
            <dl className="capture-counts">
              {stats
                .concat(warnings.filter(([, n]) => n > 0))
                .map(([label, n], index) => (
                  <div
                    key={label}
                    className={
                      index >= stats.length ? "capture-warning" : undefined
                    }
                  >
                    <dt>{tr(label)}</dt>
                    <dd className="numeric">{tr("{n}개", n)}</dd>
                  </div>
                ))}
            </dl>
          )}
          {deferred && <span>{tr("지연 조회")}</span>}
        </div>
      </div>
    </div>
  );
}
