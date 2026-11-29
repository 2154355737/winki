//! `cargo xtask syntax`：编译 `crates/winc-syntax/languages/` 中的语言定义。
//!
//! 写出 `src/dfa/rules.bin`（规则数据）与 `src/lang/generated.rs`（新语言的文件类型与注释符）。
//! `--check` 只检查定义能否编译、生成的文件是否最新；`--bless` 之后重写各语言的高亮快照。

mod compile;
mod parse;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use parse::{Def, Item};

/// 语言定义所在的目录。
pub fn languages_dir() -> PathBuf {
    crate::root().join("crates/winc-syntax/languages")
}

/// 定义与共用片段。
type Loaded = (Vec<Def>, HashMap<String, Vec<Item>>);

/// 读取全部定义并处理继承，按 id 排序。
pub fn load(dir: &Path) -> Result<Loaded, String> {
    let mut shared = HashMap::new();
    let mut defs = Vec::new();
    let shared_dir = dir.join("shared");
    for entry in read_dir(&shared_dir)? {
        let def = parse::parse(&entry)?;
        shared.extend(def.fragments);
    }
    for entry in read_dir(dir)? {
        defs.push(parse::parse(&entry)?);
    }
    defs.sort_by(|a, b| a.id.cmp(&b.id));
    let by_id: HashMap<String, Def> = defs.iter().map(|d| (d.id.clone(), d.clone())).collect();
    let defs = defs
        .iter()
        .map(|d| resolve(d, &by_id, 0))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((defs, shared))
}

/// 列出目录中的 `.syntax` 文件，按名字排序。
fn read_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "syntax"))
        .collect();
    files.sort();
    Ok(files)
}

/// 处理 `extends`：先取父语言的全部内容，再加上本语言的。
///
/// 同名模式中本语言的规则排在父语言的之前，带 `replace` 的模式整体替换父语言的；关键字组与
/// 角色规则追加，片段可以覆盖。
fn resolve(def: &Def, all: &HashMap<String, Def>, depth: usize) -> Result<Def, String> {
    let Some(parent) = &def.extends else {
        return Ok(def.clone());
    };
    if depth > 4 {
        return Err(format!(
            "{}: `extends` nests too deeply",
            def.file.display()
        ));
    }
    let parent = all.get(parent).ok_or_else(|| {
        format!(
            "{}: unknown language `{parent}` in `extends`",
            def.file.display()
        )
    })?;
    let mut out = resolve(parent, all, depth + 1)?;
    out.file = def.file.clone();
    out.id = def.id.clone();
    out.extends = None;
    if !def.name.is_empty() {
        out.name = def.name.clone();
    }
    out.extensions = def.extensions.clone();
    out.files = def.files.clone();
    out.prefixes = def.prefixes.clone();
    out.interpreters = def.interpreters.clone();
    out.table_metadata = def.table_metadata;
    out.sparse = def.sparse;
    if def.first_line.is_some() {
        out.first_line = def.first_line.clone();
    }
    for (kind, _, replace) in &def.keywords {
        if *replace {
            out.keywords.retain(|(k, ..)| k != kind);
        }
    }
    out.keywords.extend(def.keywords.iter().cloned());
    let mut roles = def.roles.clone();
    roles.extend(out.roles);
    out.roles = roles;
    out.fragments.extend(def.fragments.clone());
    for mode in &def.modes {
        match out.modes.iter_mut().find(|m| m.name == mode.name) {
            // `replace`：整体替换父语言的同名模式（例如去掉父语言起始模式中的规则）。
            Some(m) if mode.options.iter().any(|o| o == "replace") => *m = mode.clone(),
            Some(m) => {
                let mut items = mode.items.clone();
                items.append(&mut m.items);
                m.items = items;
                if !mode.options.is_empty() {
                    m.options = mode.options.clone();
                }
            }
            None => out.modes.push(mode.clone()),
        }
    }
    Ok(out)
}

/// 生成 `generated.rs`：编译后语言的下标，以及元数据不在 Rust 语言表中的新语言。
fn generated(defs: &[Def]) -> String {
    let mut s = String::from(
        "//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。\n\n\
         use super::{BASE, Language};\n\n",
    );
    let constant = |id: &str| id.to_ascii_uppercase().replace('-', "_");
    for (i, d) in defs.iter().enumerate() {
        s.push_str(&format!(
            "/// `{}` 在编译后规则中的下标。\npub(crate) const {}: u8 = {i};\n",
            d.id,
            constant(&d.id)
        ));
    }
    let list = |v: &[String]| {
        v.iter()
            .map(|x| format!("{x:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut new = Vec::new();
    for d in defs.iter().filter(|d| !d.table_metadata) {
        let name = format!("{}_LANGUAGE", constant(&d.id));
        let blocks = d
            .block_comments
            .iter()
            .map(|(a, b)| format!("({a:?}, {b:?})"))
            .collect::<Vec<_>>()
            .join(", ");
        let fields = [
            ("id", format!("{:?}", d.id)),
            ("name", format!("{:?}", d.name)),
            ("extensions", format!("&[{}]", list(&d.extensions))),
            ("file_names", format!("&[{}]", list(&d.files))),
            ("name_prefixes", format!("&[{}]", list(&d.prefixes))),
            ("interpreters", format!("&[{}]", list(&d.interpreters))),
            ("ignore_case", d.ignore_case.to_string()),
            ("line_comments", format!("&[{}]", list(&d.line_comments))),
            ("block_comments", format!("&[{blocks}]")),
            ("nested_comments", d.nested_comments.to_string()),
            ("indent_after", "&['{', '(', '[']".to_owned()),
            ("compiled", format!("Some({})", constant(&d.id))),
        ];
        s.push_str(&format!(
            "\n/// {}。\npub(crate) static {name}: Language = Language {{\n",
            d.name
        ));
        for (field, value) in fields {
            s.push_str(&format!("    {field}: {value},\n"));
        }
        s.push_str("    ..BASE\n};\n");
        new.push(name);
    }
    let all = new
        .iter()
        .map(|n| format!("&{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    s.push_str("\n/// 元数据由定义文件生成的语言，排在 Rust 语言表之后识别。\n");
    s.push_str(&format!(
        "pub(crate) static LANGUAGES: &[&Language] = &[{all}];\n"
    ));
    s
}

/// 用 rustfmt 排版生成的代码，使其与 `cargo fmt` 的结果一致；rustfmt 不可用时原样返回。
fn rustfmt(code: String) -> String {
    use std::io::Write;
    let child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return code;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(code.as_bytes());
    }
    match child.wait_with_output() {
        Ok(out) if out.status.success() => String::from_utf8(out.stdout).unwrap_or(code),
        _ => code,
    }
}

/// 执行 `cargo xtask syntax [--check] [--bless] [--report]`。
pub fn run(args: &[String]) -> Result<bool, String> {
    let check = args.iter().any(|a| a == "--check");
    let bless = args.iter().any(|a| a == "--bless");
    let report = args.iter().any(|a| a == "--report");
    let dir = languages_dir();
    let (defs, shared) = load(&dir)?;
    let (blob, stats) = compile::compile(&defs, &shared)?;
    let code = rustfmt(generated(&defs));
    let crate_dir = dir.parent().unwrap_or(&dir).to_owned();
    let blob_path = crate_dir.join("src/dfa/rules.bin");
    let code_path = crate_dir.join("src/lang/generated.rs");
    if report {
        let total: usize = stats.iter().map(|s| s.total_bytes).sum();
        for s in &stats {
            let (id, modes, rules, words) = (&s.id, s.modes, s.rules, s.keywords);
            print!("{id:<12} modes {modes:>2}  rules {rules:>3}  keywords {words:>3}  ");
            let (dfa, dense, sparse, total) =
                (s.dfa_bytes, s.dense_bytes, s.sparse_bytes, s.total_bytes);
            println!("dfa {dfa:>6} B (dense {dense:>6}, sparse {sparse:>6})  added {total:>6} B");
        }
        println!(
            "all {} languages: {} B (file {} B)",
            stats.len(),
            total,
            blob.len()
        );
    }
    if check {
        let current = std::fs::read(&blob_path).unwrap_or_default() == blob
            && std::fs::read_to_string(&code_path).unwrap_or_default() == code;
        if !current {
            return Err("生成的规则不是最新的，请运行 `cargo xtask syntax`".to_owned());
        }
        return Ok(true);
    }
    std::fs::write(&blob_path, &blob).map_err(|e| e.to_string())?;
    std::fs::write(&code_path, &code).map_err(|e| e.to_string())?;
    println!(
        "{}（{} 种语言，{} 字节）",
        blob_path.display(),
        defs.len(),
        blob.len()
    );
    if bless {
        let status = Command::new(env!("CARGO"))
            .args(["test", "-p", "winc-syntax", "--lib", "dfa::tests"])
            .env("WINC_SYNTAX_BLESS", "1")
            .status()
            .map_err(|e| e.to_string())?;
        return Ok(status.success());
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    /// 编译一段定义，返回出错信息。
    fn error(text: &str) -> String {
        let def = super::parse::parse_text(Path::new("t.syntax"), text).unwrap();
        super::compile::compile(&[def], &HashMap::new()).unwrap_err()
    }

    #[test]
    fn base_modes_must_not_form_a_cycle() {
        let text = "language t\nmode a base b\n  /x/ text\nmode b base a\n  /y/ text\n";
        assert!(error(text).contains("cycle"), "{}", error(text));
    }

    #[test]
    fn rejected_regexes_name_the_line_and_the_reason() {
        let e = error("language t\nmode a\n  /x(?=y)/ text\n");
        assert!(
            e.starts_with("t.syntax:3:") && e.contains("look-around"),
            "{e}"
        );
        let e = error("language t\nmode a\n  /x*/ text\n");
        assert!(e.starts_with("t.syntax:3:") && e.contains("empty"), "{e}");
    }

    /// 全部定义能够编译，且仓库中生成的文件是最新的。
    #[test]
    fn definitions_compile_and_generated_files_are_current() {
        assert_eq!(super::run(&["--check".to_owned()]), Ok(true));
    }
}
