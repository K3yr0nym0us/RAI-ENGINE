use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::i18n::{
    CatalogEntry, LocaleId, LocalizedText, MessageTemplate, PluralCategory, TextArguments, TextId,
};

pub(super) fn locale(value: &str) -> LocaleId {
    LocaleId::parse(value).expect("test locale should parse")
}

pub(super) fn localized(namespace: &str, key: &str, source: &str) -> LocalizedText {
    LocalizedText::new(TextId::new(namespace, key), source)
}

pub(super) fn entry(source: &str, template: MessageTemplate) -> CatalogEntry {
    CatalogEntry {
        source: source.to_owned(),
        template,
    }
}

pub(super) fn arguments(values: &[(&str, Value)]) -> TextArguments {
    values
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

pub(super) struct TestCatalogDirectory {
    pub(super) path: PathBuf,
}

impl TestCatalogDirectory {
    pub(super) fn new(label: &str) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rai-engine-i18n-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("test directory should be created");
        Self { path }
    }

    pub(super) fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.path.join(name);
        fs::write(&path, contents).expect("test catalog should be written");
        path
    }
}

impl Drop for TestCatalogDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(super) fn catalog_document(template: Value) -> String {
    catalog_document_with_source("en", "Hello", template)
}

pub(super) fn catalog_document_with_source(locale: &str, source: &str, template: Value) -> String {
    json!({
        "locale": locale,
        "namespace": "ui",
        "entries": [
            {
                "id": {"namespace": "ui", "key": "hello"},
                "source": source,
                "template": template
            }
        ]
    })
    .to_string()
}

pub(super) fn plural(forms: &[(PluralCategory, &str)]) -> MessageTemplate {
    MessageTemplate::plural(
        forms
            .iter()
            .map(|(category, text)| (*category, (*text).to_owned()))
            .collect(),
    )
}
