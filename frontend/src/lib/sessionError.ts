const reasons: [string, string][] = [
  ["Invalid tree", "트리 구조 또는 노드 ID 오류"],
  ["Window is no longer available", "대상 종료"],
  ["XAML module missing", "진단 DLL 없음 · 백엔드 재빌드 필요"],
  [
    "XAML module copy failed",
    "진단 DLL 복사 실패 · 임시 폴더 권한 및 용량 확인",
  ],
  ["XAML access denied", "진단 연결 거부됨"],
  ["XAML multiple content owners", "내부 창을 직접 선택하세요"],
  ["XAML unsupported runtime location", "지원하지 않는 WinUI 런타임 경로"],
  ["XAML API unavailable", "XAML 진단 API 없음"],
  ["XAML runtime not detected", "XAML 런타임 미감지"],
  ["FrameworkUdk", "WinUI 진단 모듈 로드 실패"],
  ["XAML endpoint missing", "XAML 진단 연결을 찾지 못함"],
  ["XAML endpoint search timed out", "XAML 진단 연결 탐색 시간 초과"],
  ["XAML stream closed", "XAML 데이터 수신 중단"],
  ["XAML timeout", "XAML 응답 시간 초과"],
  ["XAML tree unavailable", "XAML 루트 없음"],
  ["RPC request timed out", "백엔드 응답 시간 초과"],
  ["Invalid XAML", "XAML 데이터 오류"],
  ["UI Automation unavailable", "UIA 사용 불가"],
  ["XAML channel unavailable", "XAML 통신 불가"],
];

export function sessionError(error: unknown): string {
  const message = error instanceof Error ? error.message : "";
  return reasons.find(([code]) => message.includes(code))?.[1] ?? "연결 실패";
}

// Electron wraps the RPC error. Never show raw messages, paths or target data.
export function diagnosticCode(error: unknown): string | undefined {
  if (!(error instanceof Error)) return;
  return error.message.match(
    /\[((?:TokenAppContainerSid|CreateFileMapping|Windows\.UI\.Xaml\.dll|FrameworkUdk|InitializeXamlDiagnosticsEx|VisualTree) 0x[\dA-F]{8})\]/,
  )?.[1];
}
