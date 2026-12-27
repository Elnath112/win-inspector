import { useEffect, useState } from "react";
import { copyText } from "../lib/clipboard";

export function useToast() {
  const [toast, setToast] = useState("");

  useEffect(() => {
    if (!toast) return;

    const timer = setTimeout(() => setToast(""), 2800);

    return () => clearTimeout(timer);
  }, [toast]);

  async function copy(text: string) {
    try {
      await copyText(text);
      setToast("복사 완료");
    } catch {
      setToast("복사 실패");
    }
  }

  return { toast, copy, notify: setToast };
}
