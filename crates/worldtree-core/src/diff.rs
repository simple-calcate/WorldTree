use crate::models::{DiffLine, DiffLineKind};

pub fn compute_line_diff(before_text: &str, after_text: &str) -> Vec<DiffLine> {
    let norm_before = before_text.replace("\r\n", "\n");
    let norm_after = after_text.replace("\r\n", "\n");

    let a: Vec<&str> = if norm_before.is_empty() {
        Vec::new()
    } else {
        norm_before.split('\n').collect()
    };
    let b: Vec<&str> = if norm_after.is_empty() {
        Vec::new()
    } else {
        norm_after.split('\n').collect()
    };

    let m = a.len();
    let n = b.len();

    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            if a[i] == b[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut result = Vec::new();
    let mut i = 0usize;
    let mut j = 0usize;
    while i < m && j < n {
        if a[i] == b[j] {
            result.push(DiffLine {
                kind: DiffLineKind::Same,
                text: a[i].to_string(),
                old_line: Some(i + 1),
                new_line: Some(j + 1),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            result.push(DiffLine {
                kind: DiffLineKind::Removed,
                text: a[i].to_string(),
                old_line: Some(i + 1),
                new_line: None,
            });
            i += 1;
        } else {
            result.push(DiffLine {
                kind: DiffLineKind::Added,
                text: b[j].to_string(),
                old_line: None,
                new_line: Some(j + 1),
            });
            j += 1;
        }
    }

    while i < m {
        result.push(DiffLine {
            kind: DiffLineKind::Removed,
            text: a[i].to_string(),
            old_line: Some(i + 1),
            new_line: None,
        });
        i += 1;
    }

    while j < n {
        result.push(DiffLine {
            kind: DiffLineKind::Added,
            text: b[j].to_string(),
            old_line: None,
            new_line: Some(j + 1),
        });
        j += 1;
    }

    result
}
