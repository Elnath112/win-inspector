import { useRef } from "react";
import { useLanguage } from "../../hooks/useLanguage";
import { Icon } from "./Icons";

type SearchProps = {
  label: string;
  placeholder: string;
  value: string;
  onChange: (value: string) => void;
  matches?: number;
};

export function SearchField({
  label,
  placeholder,
  value,
  onChange,
  matches,
}: SearchProps) {
  const { tr, count } = useLanguage();
  const input = useRef<HTMLInputElement>(null);
  return (
    <div className="search-field">
      <Icon name="search" size={15} />
      <input
        ref={input}
        aria-label={label}
        placeholder={placeholder}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
      {matches !== undefined && matches > 0 && (
        <span className="match-count">{count(matches, "match")}</span>
      )}
      {value && (
        <button
          className="clear-search"
          aria-label={tr("검색어 지우기")}
          onClick={() => {
            onChange("");
            input.current?.focus();
          }}
        >
          <Icon name="close" size={13} />
        </button>
      )}
    </div>
  );
}

export function NoResults() {
  const { tr } = useLanguage();
  return (
    <div className="empty-state" role="status">
      <Icon name="search" size={26} />
      <strong>{tr("결과 없음")}</strong>
    </div>
  );
}
