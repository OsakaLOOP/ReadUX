use crate::dictionary::adapters;

pub use crate::dictionary::adapters::AdaptedOccurrence as DictionaryPresentation;

pub fn present(
    dict_name: &str,
    indexed_headword: &str,
    raw_headword: &str,
    structured_reading: Option<&str>,
    definition: &str,
) -> Vec<DictionaryPresentation> {
    adapters::adapt(
        dict_name,
        indexed_headword,
        raw_headword,
        structured_reading,
        definition,
    )
}

/// 仅面向 `TargetMetaEntry` 的轻量解析入口：跳过 HTML 清洗与展示块拼接，语义与 `present` 保持一致。
pub fn present_for_meta(
    dict_name: &str,
    indexed_headword: &str,
    raw_headword: &str,
    structured_reading: Option<&str>,
    definition: &str,
) -> Vec<DictionaryPresentation> {
    adapters::with_meta_extract_mode(|| {
        adapters::adapt(
            dict_name,
            indexed_headword,
            raw_headword,
            structured_reading,
            definition,
        )
    })
}
