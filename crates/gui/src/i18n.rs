use dtm_common::config::UiLanguage;

pub struct Text {
    lang: UiLanguage,
}

impl Text {
    pub fn new(lang: UiLanguage) -> Self {
        Self { lang }
    }

    pub fn t<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        match self.lang {
            UiLanguage::ZhCn => zh,
            UiLanguage::EnUs => en,
        }
    }
}
