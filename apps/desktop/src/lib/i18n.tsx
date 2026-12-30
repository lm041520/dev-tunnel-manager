import React, { createContext, useContext } from "react";
import type { UiLanguage } from "../types";

interface I18nContextValue {
  lang: UiLanguage;
  isEn: boolean;
  setLang: (lang: UiLanguage) => void;
  t: (zh: string, en: string) => string;
}

const I18nContext = createContext<I18nContextValue>({
  lang: "zh_cn",
  isEn: false,
  setLang: () => {},
  t: (zh) => zh,
});

export const I18nProvider: React.FC<{
  lang: UiLanguage;
  setLang: (lang: UiLanguage) => void;
  children: React.ReactNode;
}> = ({ lang, setLang, children }) => {
  const isEn = lang === "en_us";
  const t = (zh: string, en: string) => (isEn ? en : zh);
  return (
    <I18nContext.Provider value={{ lang, isEn, setLang, t }}>
      {children}
    </I18nContext.Provider>
  );
};

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
