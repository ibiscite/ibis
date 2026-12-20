//! Line diffs written as `diff -u` and `git diff` write them, so a change can
//! be read before it is made.

/// Lines of unchanged text shown around each change.
const CONTEXT: usize = 3;
/// Past this many differing lines, the changed middle is shown as one
/// replacement rather than searched for the shortest script.
const MAX_EDITS: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Equal,
    Delete,
    Insert,
}

/// `before` and `after` as a unified diff of the file `name`, with
/// `--- a/name` and `+++ b/name` headers and `@@` hunks; empty when the texts
/// are the same.
pub fn unified(name: &str, before: &str, after: &str) -> String {
    if before == after {
        return String::new();
    }
    let a: Vec<&str> = before.split_inclusive('\n').collect();
    let b: Vec<&str> = after.split_inclusive('\n').collect();
    let ops = script(&a, &b);
    let mut out = format!("--- a/{name}\n+++ b/{name}\n");
    // Each op with its line in a and in b, so hunks can be cut by position.
    let mut placed = Vec::with_capacity(ops.len());
    let (mut i, mut j) = (0, 0);
    for op in ops {
        placed.push((op, i, j));
        match op {
            Op::Equal => (i, j) = (i + 1, j + 1),
            Op::Delete => i += 1,
            Op::Insert => j += 1,
        }
    }
    let changed: Vec<usize> = (0..placed.len()).filter(|&k| placed[k].0 != Op::Equal).collect();
    let mut k = 0;
    while k < changed.len() {
        let start = changed[k].saturating_sub(CONTEXT);
        let mut end = changed[k];
        while k < changed.len() && changed[k] <= end + 2 * CONTEXT {
            end = changed[k];
            k += 1;
        }
        let end = (end + CONTEXT + 1).min(placed.len());
        let hunk = &placed[start..end];
        let count = |skip: Op| hunk.iter().filter(|(op, ..)| *op != skip).count();
        let (old, new) = (count(Op::Insert), count(Op::Delete));
        let (_, first_a, first_b) = hunk[0];
        out.push_str(&format!("@@ -{} +{} @@\n", range(first_a, old), range(first_b, new)));
        for &(op, i, j) in hunk {
            let (sign, line) = match op {
                Op::Equal => (' ', a[i]),
                Op::Delete => ('-', a[i]),
                Op::Insert => ('+', b[j]),
            };
            out.push(sign);
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    out
}

fn range(start: usize, count: usize) -> String {
    match count {
        0 => format!("{start},0"),
        1 => format!("{}", start + 1),
        _ => format!("{},{count}", start + 1),
    }
}

/// The shortest edit script (Myers), after the common head and tail.
fn script(a: &[&str], b: &[&str]) -> Vec<Op> {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (x, y) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut ops = vec![Op::Equal; head];
    ops.extend(middle(x, y).unwrap_or_else(|| {
        let mut replaced = vec![Op::Delete; x.len()];
        replaced.extend(vec![Op::Insert; y.len()]);
        replaced
    }));
    ops.extend(vec![Op::Equal; tail]);
    ops
}

fn middle(a: &[&str], b: &[&str]) -> Option<Vec<Op>> {
    if a.len().abs_diff(b.len()) > MAX_EDITS {
        return None;
    }
    let (n, m) = (a.len() as isize, b.len() as isize);
    // Row d holds just the d + 1 reachable diagonals, -d, -d+2, …, d.
    // At 4096 edits the entire trace takes at most 33 MiB regardless of file size.
    let mut trace: Vec<Vec<u32>> = vec![vec![0]];
    let step = |row: &[u32], d: isize, k: isize| {
        let i = ((k + d) / 2) as usize;
        if k == -d || k != d && row[i - 1] < row[i] {
            (row[i] as isize, k + 1)
        } else {
            (row[i - 1] as isize, k - 1)
        }
    };
    'search: {
        // The common prefix has already been removed.
        for d in 1..=(a.len() + b.len()).min(MAX_EDITS) as isize {
            let mut row = Vec::with_capacity(d as usize + 1);
            for k in (-d..=d).step_by(2) {
                let (px, previous) = step(trace.last()?, d, k);
                let mut x = px + isize::from(previous < k);
                let mut y = x - k;
                while x < n && y < m && a[x as usize] == b[y as usize] {
                    x += 1;
                    y += 1;
                }
                if x >= n && y >= m {
                    break 'search;
                }
                row.push(u32::try_from(x).ok()?);
            }
            trace.push(row);
        }
        return None;
    }
    let (mut x, mut y) = (n, m);
    let mut ops = Vec::new();
    for (d, row) in trace.iter().enumerate().rev() {
        let (px, previous) = step(row, d as isize + 1, x - y);
        let py = px - previous;
        while x > px && y > py {
            ops.push(Op::Equal);
            x -= 1;
            y -= 1;
        }
        ops.push(if x == px { Op::Insert } else { Op::Delete });
        (x, y) = (px, py);
    }
    ops.reverse();
    Some(ops)
}

#[cfg(test)]
mod tests {
    use super::unified;

    #[test]
    fn divergent_files_fall_back_to_one_replacement_with_context() {
        let old = "old\n".repeat(30_000);
        let new = "new\n".repeat(30_000);
        assert_eq!(
            unified("x", &format!("start\n{old}end"), &format!("start\n{new}end")),
            format!(
                "--- a/x\n+++ b/x\n@@ -1,30002 +1,30002 @@\n start\n{}{} end\n\\ No newline at end of file\n",
                "-old\n".repeat(30_000),
                "+new\n".repeat(30_000)
            )
        );
    }

    #[test]
    fn a_changed_line_is_one_hunk_with_its_context() {
        let before = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let after = "a\nb\nc\nD\ne\nf\ng\nh\n";
        assert_eq!(
            unified("refs.bib", before, after),
            "--- a/refs.bib\n+++ b/refs.bib\n@@ -1,7 +1,7 @@\n a\n b\n c\n-d\n+D\n e\n f\n g\n"
        );
    }

    #[test]
    fn additions_removals_and_a_missing_final_newline_are_marked() {
        assert_eq!(unified("x", "same", "same"), "");
        assert_eq!(unified("x", "", "one\n"), "--- a/x\n+++ b/x\n@@ -0,0 +1 @@\n+one\n");
        assert_eq!(
            unified("x", "one\ntwo", "one\n"),
            "--- a/x\n+++ b/x\n@@ -1,2 +1 @@\n one\n-two\n\\ No newline at end of file\n"
        );
    }
}
