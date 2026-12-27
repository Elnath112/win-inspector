import { useLanguage } from "../../hooks/useLanguage";
import type { Target } from "../../lib/tree";

export function TargetDetails({ target }: { target?: Target }) {
  const { tr } = useLanguage();
  return (
    <section className="card detail-card">
      <div className="card-head">
        <div className="section-title">
          <h2>{tr("상세")}</h2>
        </div>
      </div>
      {target ? (
        <div className="detail-body">
          <h3 className="detail-title">
            {target.title.trim() || target.class}
          </h3>
          <dl className="properties">
            {!target.title.trim() && (
              <div>
                <dt>{tr("창 제목")}</dt>
                <dd>{tr("(제목 없음)")}</dd>
              </div>
            )}
            <div>
              <dt>{tr("대상 프로세스")}</dt>
              <dd>{target.executable || tr("조회 불가")}</dd>
            </div>
            <div>
              <dt>PID</dt>
              <dd>{target.pid}</dd>
            </div>
            <div>
              <dt>{tr("클래스")}</dt>
              <dd>{target.class}</dd>
            </div>
            {target.placement === "minimized" && (
              <div>
                <dt>{tr("창 상태")}</dt>
                <dd>{tr("최소화")}</dd>
              </div>
            )}
            {target.host && (
              <>
                <div>
                  <dt>{tr("호스트 프로세스")}</dt>
                  <dd>{target.host.executable || tr("조회 불가")}</dd>
                </div>
                <div>
                  <dt>{tr("호스트 PID")}</dt>
                  <dd>{target.host.pid}</dd>
                </div>
                <div>
                  <dt>{tr("호스트 클래스")}</dt>
                  <dd>{target.host.class}</dd>
                </div>
              </>
            )}
          </dl>
        </div>
      ) : null}
    </section>
  );
}
