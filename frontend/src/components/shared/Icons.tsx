const shapes = {
  statusOk: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="m8 12 3 3 5-6" />
    </>
  ),
  statusError: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="m9 9 6 6m0-6-6 6" />
    </>
  ),
  statusWait: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v6m0 3v.2" />
    </>
  ),
  pause: (
    <>
      <rect x="5" y="4" width="5" height="16" rx="1" />
      <rect x="14" y="4" width="5" height="16" rx="1" />
    </>
  ),
  play: <path d="M6 4l13 8-13 8z" />,
  reconnect: (
    <path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7.1-7.1l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7.1 7.1l1.7-1.7" />
  ),
  refresh: <path d="M21 10V4m0 6h-6M21 10l-3-4a8.5 8.5 0 1 0 2 9" />,
  check: <path d="m4 12 5 5L20 6" />,
  settings: (
    <>
      <path d="M9.5 2h5l.6 2.6 2 .9 2.3-1.2 3 5-2.1 1.7v2l2.1 1.7-3 5-2.3-1.2-2 .9-.6 2.6h-5l-.6-2.6-2-.9-2.3 1.2-3-5L3.7 13v-2L1.6 9.3l3-5 2.3 1.2 2-.9z" />
      <circle cx="12" cy="12" r="3.4" />
    </>
  ),
  tree: (
    <>
      <rect x="3" y="3" width="6" height="6" rx="1.3" />
      <rect x="15" y="9" width="6" height="5" rx="1" />
      <rect x="15" y="17" width="6" height="5" rx="1" />
      <path d="M6 9v10h9M6 11h9" />
    </>
  ),
  chevron: <path d="m9 5 7 7-7 7" />,
  down: <path d="m5 9 7 7 7-7" />,
  copy: (
    <>
      <rect x="8" y="8" width="12" height="13" rx="2" />
      <path d="M15 8V3H3v13h5" />
    </>
  ),
  search: (
    <>
      <circle cx="10.5" cy="10.5" r="6.5" />
      <path d="m16 16 5 5" />
    </>
  ),
  fold: (
    <>
      <path d="m7 2 5 5 5-5M7 22l5-5 5 5M4 10h16M4 14h16" />
    </>
  ),
  expand: (
    <>
      <path d="m7 7 5-5 5 5M7 17l5 5 5-5M4 10h16M4 14h16" />
    </>
  ),
  book: (
    <>
      <path d="M12 5C9 3 5 3 2 4v15c3-1 7-1 10 1 3-2 7-2 10-1V4c-3-1-7-1-10 1zm0 0v15" />
    </>
  ),
  cube: (
    <>
      <path d="m12 2 9 5v10l-9 5-9-5V7zM3 7l9 5 9-5m-9 5v10m-5-17 9 5" />
    </>
  ),
  close: <path d="m5 5 14 14M5 19 19 5" />,
  info: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11v6m0-10v.5" />
    </>
  ),
};

export type IconName = keyof typeof shapes;
export function Icon({
  name,
  size = 17,
  className = "",
}: {
  name: IconName;
  size?: number;
  className?: string;
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className={`icon ${className}`}
    >
      {shapes[name]}
    </svg>
  );
}
