import { useLanguage } from "../../hooks/useLanguage";
import { useLayoutEffect, useRef } from "react";
import { Icon } from "../shared/Icons";

export function GuideDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const { tr } = useLanguage();
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const element = ref.current;
    if (!open || !element) return;
    element.showModal();
    return () => element.close();
  }, [open]);
  return (
    <dialog
      inert={!open}
      className="dialog"
      ref={ref}
      aria-labelledby="dialog-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="dialog-content">
        <header className="dialog-header">
          <h2 id="dialog-title">
            <Icon name="book" size={16} />
            {tr("사용자 가이드")}
          </h2>
          <button
            className="icon-button"
            onClick={onClose}
            aria-label={tr("닫기")}
          >
            <Icon name="close" />
          </button>
        </header>
        <section className="guide-shortcuts">
          <h3>{tr("기본 단축키")}</h3>
          <p>{tr("다른 창을 사용하는 중에도 작동합니다.")}</p>
          <div>
            <strong>
              {tr("감지")}
              <kbd>Alt+1</kbd>
            </strong>
            <p>
              {tr(
                "대상에서는 포인터 아래 창을 선택합니다. 분석에서는 가장 깊은 요소부터 선택하고, 같은 위치에서 다시 누르면 겹친 요소를 순서대로 선택합니다.",
              )}
            </p>
          </div>
          <div>
            <strong>
              {tr("다음 소스")}
              <kbd>Alt+2</kbd>
            </strong>
            <p>
              {tr(
                "선택한 소스를 순서대로 전환합니다. 마지막 소스에서는 처음으로 돌아갑니다.",
              )}
            </p>
          </div>
          <div>
            <strong>
              {tr("중지·재개·재연결")}
              <kbd>Alt+3</kbd>
            </strong>
            <p>
              {tr(
                "모든 소스를 함께 중지하거나 재개합니다. 연결 실패 시 현재 소스만 재연결합니다.",
              )}
            </p>
          </div>
          <div>
            <strong>
              {tr("탭 전환")}
              <kbd>Alt+4</kbd>
            </strong>
            <p>{tr("대상 탭과 분석 탭을 전환합니다.")}</p>
          </div>
        </section>
      </div>
    </dialog>
  );
}
