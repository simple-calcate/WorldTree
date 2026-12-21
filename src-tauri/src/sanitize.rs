use std::path::{Component, Path, PathBuf};

/// Validate a card ID (`concepts/<id>.md` or `logic/<id>.md`).
/// Rejects empty strings, path separators, `..`, leading dots, NUL bytes, and control chars.
pub fn sanitize_card_id(id: &str) -> Result<String, String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err("卡片 ID 不能为空。".to_string());
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err("卡片 ID 包含非法控制字符。".to_string());
    }
    if trimmed.starts_with('.') || trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err(format!("卡片 ID「{trimmed}」包含非法路径字符。"));
    }
    if trimmed.contains(':') {
        return Err(format!("卡片 ID「{trimmed}」不能包含冒号。"));
    }

    let mut comps = Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(os_str)), None) if os_str.to_string_lossy() == trimmed => {
            Ok(trimmed.to_string())
        }
        _ => Err(format!("卡片 ID「{trimmed}」不是合法的单一文件名标识。")),
    }
}

/// Validate a relative subdirectory path such as `concepts` or `corpus/concepts`.
/// Rejects empty strings, absolute paths, `..`, backslashes, drive prefixes, and NUL bytes.
pub fn sanitize_rel_subdir(rel: &str) -> Result<String, String> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return Err("子目录配置不能为空。".to_string());
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err("子目录配置包含非法控制字符。".to_string());
    }
    if trimmed.contains('\\') || trimmed.contains(':') || trimmed.starts_with('/') {
        return Err(format!("子目录配置「{trimmed}」必须为安全的相对路径。"));
    }

    let mut segments = Vec::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s == "." || s == ".." || s.starts_with('.') {
                    return Err(format!("子目录配置「{trimmed}」不允许包含隐藏或跳转目录。"));
                }
                segments.push(s.to_string());
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("子目录配置「{trimmed}」存在越界路径片段。"));
            }
            Component::CurDir => {
                return Err(format!("子目录配置「{trimmed}」不允许使用「.」。"));
            }
        }
    }

    if segments.is_empty() {
        return Err("子目录配置不能为空。".to_string());
    }

    Ok(segments.join("/"))
}

/// Validate a user-provided workspace/import/export directory path.
/// Rejects empty strings, NUL bytes, control chars, and `..` parent traversal segments.
pub fn sanitize_dir_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("目录路径不能为空。".to_string());
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err("目录路径包含非法控制字符。".to_string());
    }
    if trimmed.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(format!("目录路径「{trimmed}」不允许包含上级目录跳转「..」。"));
    }
    let path = PathBuf::from(trimmed);
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!("目录路径「{trimmed}」不允许包含上级目录跳转「..」。"));
        }
    }
    Ok(path)
}

/// Validate an imported Markdown filename (e.g. `knowledge.md`) and return its sanitized stem.
pub fn sanitize_import_filename(filename: &str) -> Result<String, String> {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        return Err("导入文件名不能为空。".to_string());
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err("导入文件名包含非法控制字符。".to_string());
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") || trimmed.starts_with('.') {
        return Err(format!("导入文件名「{trimmed}」包含非法路径字符。"));
    }

    let mut comps = Path::new(trimmed).components();
    let single = match (comps.next(), comps.next()) {
        (Some(Component::Normal(s)), None) => s.to_string_lossy().to_string(),
        _ => return Err(format!("导入文件名「{trimmed}」不能包含目录层级。")),
    };

    let stem = single.strip_suffix(".md").unwrap_or(&single);
    sanitize_card_id(stem)
}
