//! 现场里用户为打开着的文件选择的语言，以及在状态文件中的读写。
//!
//! 状态文件中写作以文件路径为键、语言 id 为值的对象；没有选择语言的文件不记录。

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::json::Json;

/// 读出现场 `s` 中各文件选择的语言；没有记录、路径或 id 为空的项被丢弃。
pub(super) fn read_languages(s: &BTreeMap<String, Json>) -> Vec<(PathBuf, String)> {
    let files = s
        .get("languages")
        .and_then(Json::as_object)
        .into_iter()
        .flatten();
    let files = files.filter(|(path, _)| !path.is_empty());
    let id = |(path, id): (&String, &Json)| {
        let id = id.as_str().filter(|id| !id.is_empty())?;
        Some((PathBuf::from(path), id.to_owned()))
    };
    files.filter_map(id).collect()
}

/// 返回各文件选择的语言 `languages` 在状态文件中的写法；没有记录时返回 `None`，不写这一项。
pub(super) fn languages_json(languages: &[(PathBuf, String)]) -> Option<Json> {
    if languages.is_empty() {
        return None;
    }
    let files = languages.iter().map(|(path, id)| {
        (
            path.to_string_lossy().into_owned(),
            Json::String(id.clone()),
        )
    });
    Some(Json::Object(files.collect()))
}
