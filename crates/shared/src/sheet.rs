//! Deterministic formula evaluator for native Geode Spreadsheets.
//! Supports =SUM, =AVG, =MIN, =MAX, =COUNT over cell ranges (e.g. A1:B4) and single cell refs.

pub fn col_index(col: &str) -> Option<usize> {
    if col.is_empty() || !col.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut acc = 0usize;
    for b in col.bytes() {
        acc = acc * 26 + ((b.to_ascii_uppercase() - b'A') as usize + 1);
    }
    acc.checked_sub(1)
}

pub fn col_label(mut idx: usize) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

pub fn parse_cell_ref(s: &str) -> Option<(usize, usize)> {
    let t = s.trim();
    let split = t.find(|c: char| c.is_ascii_digit())?;
    let (col_s, row_s) = t.split_at(split);
    let col = col_index(col_s)?;
    let row = row_s.parse::<usize>().ok()?.checked_sub(1)?;
    Some((row, col))
}

pub fn eval_cell(rows: &[Vec<String>], raw: &str, depth: usize) -> String {
    let trimmed = raw.trim();
    if !trimmed.starts_with('=') || depth > 8 {
        return raw.to_string();
    }
    let expr = trimmed[1..].trim();
    if let Some((func, rest)) = expr.split_once('(') {
        let Some(inner) = rest.strip_suffix(')') else {
            return "#ERR".to_string();
        };
        let vals = collect_args(rows, inner, depth + 1);
        let f = func.trim().to_ascii_uppercase();
        let res = match f.as_str() {
            "SUM" => vals.iter().sum::<f64>(),
            "AVG" | "AVERAGE" => {
                if vals.is_empty() {
                    0.0
                } else {
                    vals.iter().sum::<f64>() / vals.len() as f64
                }
            }
            "MIN" => vals.iter().copied().reduce(f64::min).unwrap_or(0.0),
            "MAX" => vals.iter().copied().reduce(f64::max).unwrap_or(0.0),
            "COUNT" => vals.len() as f64,
            _ => return "#NAME?".to_string(),
        };
        return format_num(res);
    }
    if let Some((r, c)) = parse_cell_ref(expr) {
        return rows
            .get(r)
            .and_then(|row| row.get(c))
            .map(|v| eval_cell(rows, v, depth + 1))
            .unwrap_or_default();
    }
    if let Some(val) = eval_simple_arith(rows, expr, depth + 1) {
        return format_num(val);
    }
    "#ERR".to_string()
}

fn collect_args(rows: &[Vec<String>], inner: &str, depth: usize) -> Vec<f64> {
    let mut out = Vec::new();
    for part in inner.split(',') {
        let p = part.trim();
        if let Some((a, b)) = p.split_once(':') {
            if let (Some((r1, c1)), Some((r2, c2))) = (parse_cell_ref(a), parse_cell_ref(b)) {
                let (rmin, rmax) = (r1.min(r2), r1.max(r2));
                let (cmin, cmax) = (c1.min(c2), c1.max(c2));
                for r in rmin..=rmax {
                    for c in cmin..=cmax {
                        if let Some(v) = rows.get(r).and_then(|row| row.get(c)) {
                            let s = eval_cell(rows, v, depth);
                            if let Ok(n) = s.trim().parse::<f64>() {
                                out.push(n);
                            }
                        }
                    }
                }
            }
        } else if let Some((r, c)) = parse_cell_ref(p) {
            if let Some(v) = rows.get(r).and_then(|row| row.get(c)) {
                let s = eval_cell(rows, v, depth);
                if let Ok(n) = s.trim().parse::<f64>() {
                    out.push(n);
                }
            }
        } else if let Ok(n) = p.parse::<f64>() {
            out.push(n);
        }
    }
    out
}

fn eval_simple_arith(rows: &[Vec<String>], expr: &str, depth: usize) -> Option<f64> {
    for op in ['+', '-', '*', '/'] {
        if let Some((lhs, rhs)) = expr.rsplit_once(op)
            && !lhs.trim().is_empty() && !rhs.trim().is_empty() {
                let a = resolve_operand(rows, lhs.trim(), depth)?;
                let b = resolve_operand(rows, rhs.trim(), depth)?;
                return match op {
                    '+' => Some(a + b),
                    '-' => Some(a - b),
                    '*' => Some(a * b),
                    '/' => if b == 0.0 { None } else { Some(a / b) },
                    _ => None,
                };
            }
    }
    expr.parse::<f64>().ok()
}

fn resolve_operand(rows: &[Vec<String>], s: &str, depth: usize) -> Option<f64> {
    if let Some((r, c)) = parse_cell_ref(s) {
        let cell = rows.get(r)?.get(c)?;
        return eval_cell(rows, cell, depth).trim().parse::<f64>().ok();
    }
    s.parse::<f64>().ok()
}

fn format_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_sum_avg_and_arithmetic() {
        let rows = vec![
            vec!["10".into(), "20".into(), "=A1+B1".into()],
            vec!["30".into(), "40".into(), "=SUM(A1:B2)".into()],
            vec!["=AVG(A1:A2)".into(), "=MAX(B1:B2)".into(), "=COUNT(A1:B2)".into()],
        ];
        assert_eq!(eval_cell(&rows, &rows[0][2], 0), "30");
        assert_eq!(eval_cell(&rows, &rows[1][2], 0), "100");
        assert_eq!(eval_cell(&rows, &rows[2][0], 0), "20");
        assert_eq!(eval_cell(&rows, &rows[2][1], 0), "40");
        assert_eq!(eval_cell(&rows, &rows[2][2], 0), "4");
    }

    #[test]
    fn col_labels_round_trip() {
        assert_eq!(col_label(0), "A");
        assert_eq!(col_label(25), "Z");
        assert_eq!(col_label(26), "AA");
        assert_eq!(col_index("AA"), Some(26));
    }
}
