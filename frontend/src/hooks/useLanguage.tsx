import {
  createContext,
  useContext,
  useState,
  useEffect,
  type ReactNode,
} from "react";
import { translate, countLabel, type Language } from "../lib/messages";

const storageKey = "win-inspector.language";
const Locale = createContext<{
  language: Language;
  setLanguage: (value: Language) => void;
} | null>(null);

function initialLanguage(): Language {
  try {
    return localStorage.getItem(storageKey) === "ko" ? "ko" : "en";
  } catch {
    return "en";
  }
}

export function LanguageProvider({ children }: { children: ReactNode }) {
  const [language, setLanguage] = useState(initialLanguage);
  useEffect(() => {
    document.documentElement.lang = language;
    try {
      localStorage.setItem(storageKey, language);
    } catch {
      // Changes still apply for this session when storage is unavailable.
    }
  }, [language]);
  return (
    <Locale.Provider value={{ language, setLanguage }}>
      {children}
    </Locale.Provider>
  );
}

export function useLanguage() {
  const locale = useContext(Locale);
  if (!locale) throw new Error("Missing language provider");
  const { language } = locale;
  return {
    ...locale,
    tr: (text: string, value?: string | number) =>
      translate(language, text, value),
    count: (value: number, kind: "node" | "match") =>
      countLabel(language, value, kind),
  };
}
