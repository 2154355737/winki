//! Render a captured unified patch in the native diff view without reading the live file.

use super::*;

#[derive(Default)]
struct Side {
    text: String,
    numbers: Vec<usize>,
    no_newline: bool,
}

impl Side {
    fn push(&mut self, number: usize, text: &str) -> Option<()> {
        if text.contains('\r')
            || self.no_newline
            || self.numbers.last().is_some_and(|&last| last >= number)
        {
            return None;
        }
        self.numbers.push(number);
        self.text.push_str(text);
        self.text.push('\n');
        Some(())
    }

    fn mark_no_newline(&mut self) {
        self.no_newline = true;
        // Keep the separator for empty payloads so the last line still exists.
        if self.text.len() > 1 && !self.text.ends_with("\n\n") {
            self.text.pop();
        }
    }

    fn finish(self, title: &str, language: &'static Language, missing: bool) -> DiffSide {
        let mut side = DiffSide::new(title, &self.text, None, language).with_missing(missing);
        side.original_lines = Some(self.numbers);
        side
    }
}

fn span(word: &str, sign: char) -> Option<Range<usize>> {
    let word = word.strip_prefix(sign)?;
    let (start, count) = word.split_once(',').unwrap_or((word, "1"));
    let start: u32 = start.parse().ok()?;
    let count: u32 = count.parse().ok()?;
    let start = start.checked_add(u32::from(count == 0))?;
    (start != 0).then_some(start as usize..start.checked_add(count)? as usize)
}

impl DiffView {
    /// Compare the available lines of a single unified patch, preserving its exact
    /// change blocks and original line numbers. Context outside the patch is not shown.
    pub fn from_unified_patch(
        patch: &str,
        titles: [&str; 2],
        language: &'static Language,
    ) -> Option<Self> {
        let mut sides = [Side::default(), Side::default()];
        let mut hunks = Vec::new();
        let mut missing = [false; 2];
        let mut in_body = false;
        let mut lines = patch.lines().peekable();
        while let Some(line) = lines.next() {
            if let Some(range) = line.strip_prefix("@@ ") {
                in_body = true;
                let mut fields = range.split_ascii_whitespace();
                let mut old = span(fields.next()?, '-')?;
                let mut new = span(fields.next()?, '+')?;
                if fields.next() != Some("@@") {
                    return None;
                }
                let mut start: Option<[usize; 2]> = None;
                let mut previous: Option<Range<usize>> = None;
                while let Some(&line) = lines.peek() {
                    if line == "\\ No newline at end of file" {
                        lines.next();
                        let previous = previous.take()?;
                        for side in &mut sides[previous] {
                            side.mark_no_newline();
                        }
                        continue;
                    }
                    if old.is_empty() && new.is_empty() {
                        break;
                    }
                    lines.next();
                    let (sign, text) = line.split_at_checked(1)?;
                    let at = [sides[LEFT].numbers.len(), sides[RIGHT].numbers.len()];
                    let range = match sign {
                        " " => {
                            if let Some([l, r]) = start.take() {
                                hunks.push(LineHunk {
                                    old: l..at[LEFT],
                                    new: r..at[RIGHT],
                                });
                            }
                            LEFT..RIGHT + 1
                        }
                        "-" => {
                            start.get_or_insert(at);
                            LEFT..LEFT + 1
                        }
                        "+" => {
                            start.get_or_insert(at);
                            RIGHT..RIGHT + 1
                        }
                        _ => return None,
                    };
                    for side in range.clone() {
                        let number = if side == LEFT {
                            old.next()?
                        } else {
                            new.next()?
                        };
                        sides[side].push(number, text)?;
                    }
                    previous = Some(range);
                }
                if !old.is_empty() || !new.is_empty() {
                    return None;
                }
                if let Some([l, r]) = start {
                    hunks.push(LineHunk {
                        old: l..sides[LEFT].numbers.len(),
                        new: r..sides[RIGHT].numbers.len(),
                    });
                }
            } else if in_body {
                if !line.is_empty() {
                    return None;
                }
            } else if let Some(path) = line.strip_prefix("--- ") {
                missing[LEFT] = path.trim_end_matches('\t') == "/dev/null";
            } else if let Some(path) = line.strip_prefix("+++ ") {
                missing[RIGHT] = path.trim_end_matches('\t') == "/dev/null";
            } else if line.starts_with("new file mode ") {
                missing[LEFT] = true;
            } else if line.starts_with("deleted file mode ") {
                missing[RIGHT] = true;
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                return None;
            }
        }
        if (hunks.is_empty() && !missing.contains(&true))
            || (0..2).any(|i| missing[i] && !sides[i].numbers.is_empty())
        {
            return None;
        }
        let [old, new] = sides;
        let old = old.finish(titles[LEFT], language, missing[LEFT]);
        let new = new.finish(titles[RIGHT], language, missing[RIGHT]);
        let inline = hunks
            .iter()
            .map(|h| inline_marks(&old.text, &new.text, h))
            .collect();
        let keys = vec![0; hunks.len()]; // Captured patches do not support staging.
        Some(Self::with_comparison(
            old,
            new,
            Compared {
                hunks,
                inline,
                keys,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(patch: &str) -> Option<DiffView> {
        DiffView::from_unified_patch(patch, ["Before", "After"], winc_syntax::detect("sample.rs"))
    }

    #[test]
    fn patch_uses_change_boundaries_and_source_numbers_in_both_layouts() {
        let patch = "@@ -8,3 +9,3 @@\n same\n-repeat\n+different\n repeat\n\
                     @@ -40,0 +42 @@\n+inserted\n\\ No newline at end of file\n";
        let mut view = view(patch).unwrap();
        assert_eq!(view.stats(), (2, 1));
        assert_eq!(view.hunks[0].old, 1..2);
        assert_eq!(view.hunks[1].old, 3..3);
        assert_eq!(view.old.line_number(2), 10);
        assert_eq!(view.new.line_number(3), 42);
        assert_eq!(view.new.max_line_number(), 42);
        assert_eq!(
            view.new.text.to_string(),
            "same\ndifferent\nrepeat\ninserted"
        );
        view.set_unified(true);
        assert_eq!(view.scroll_rows(), 5);
        assert_eq!(view.unified_row(1), Some((LEFT, 1)));
        assert_eq!(view.unified_row(2), Some((RIGHT, 1)));
        assert!(view.disk_path().is_none());
    }

    #[test]
    fn patch_rejects_incomplete_hunks_and_supports_empty_created_files() {
        assert!(view("@@ -2 +2,2 @@\n-old\n+new\n").is_none());
        assert!(view("@@ -0,0 +4294967295 @@\n+x\n").is_none());
        assert!(view("diff --git a/a b/a\nBinary files a/a and b/a differ\n").is_none());
        let new_file = view("--- /dev/null\n+++ b/empty\n").unwrap();
        assert!(new_file.old.missing && !new_file.new.missing);
    }
}
