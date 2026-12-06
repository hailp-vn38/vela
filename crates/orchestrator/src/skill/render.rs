use super::*;
pub(crate) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `<skill_content>` theo docs/04 §4.5; `skill_files` chỉ là tham chiếu, không tự đọc.
pub(crate) fn render(skill: &LoadedSkill) -> String {
    let mut out = format!(
        "<skill_content name=\"{}\">\n# Skill: {}\n\n{}\n\nBase directory: {}\n",
        xml_escape(&skill.name),
        skill.id,
        skill.content,
        skill.directory.display()
    );
    if !skill.related_files.is_empty() {
        out.push_str("<skill_files>\n");
        for f in &skill.related_files {
            out.push_str(&format!("  <file>{}</file>\n", xml_escape(f)));
        }
        out.push_str("</skill_files>\n");
    }
    out.push_str("</skill_content>");
    out
}

/// Frontmatter `---` … `---` với dòng `key: value` (không dùng parser YAML đầy đủ).
pub(super) fn parse_frontmatter(text: &str) -> Option<(BTreeMap<String, String>, &str)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut consumed = text.split_inclusive('\n').next()?.len();
    let mut map = BTreeMap::new();
    for line in lines {
        consumed += line.len();
        if line.trim() == "---" {
            return Some((map, &text[consumed..]));
        }
        if let Some((k, v)) = line.split_once(':') {
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(v);
            map.insert(k.trim().to_owned(), v.to_owned());
        }
    }
    None
}

/// File tham khảo (bounded, không symlink); chỉ là danh sách đường dẫn tương đối.
pub(super) async fn list_related(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new(), 0usize)];
    while let Some((path, rel, depth)) = stack.pop() {
        let Ok(mut rd) = tokio::fs::read_dir(&path).await else {
            continue;
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // Hidden entries (for example `.SKILL.md.corrupt-*` recovery backups) are
            // server-owned and must not be advertised to the model.
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type().await else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if ft.is_dir() {
                if depth + 1 < MAX_RELATED_DEPTH {
                    stack.push((entry.path(), child_rel, depth + 1));
                }
            } else if ft.is_file() && child_rel != SKILL_FILE {
                out.push(child_rel);
            }
            if out.len() >= MAX_RELATED_SCAN {
                break;
            }
        }
    }
    out.sort();
    out.truncate(MAX_RELATED_FILES);
    out
}
