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
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m) as usize;
    let offset = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let index = |k: isize| (k + offset) as usize;
    'search: {
        for d in 0..=max.min(MAX_EDITS) as isize {
            trace.push(v.clone());
            let mut k = -d;
            while k <= d {
                let mut x = if k == -d || k != d && v[index(k - 1)] < v[index(k + 1)] {
                    v[index(k + 1)]
                } else {
                    v[index(k - 1)] + 1
                };
                let mut y = x - k;
                while x < n && y < m && a[x as usize] == b[y as usize] {
                    x += 1;
                    y += 1;
                }
                v[index(k)] = x;
                if x >= n && y >= m {
                    break 'search;
                }
                k += 2;
            }
        }
        return None;
    }
    let (mut x, mut y) = (n, m);
    let mut ops = Vec::new();
    for (d, v) in trace.iter().enumerate().rev() {
        let d = d as isize;
        let k = x - y;
        let previous = if k == -d || k != d && v[index(k - 1)] < v[index(k + 1)] {
            k + 1
        } else {
            k - 1
        };
        let px = v[index(previous)];
        let py = px - previous;
        while x > px && y > py {
            ops.push(Op::Equal);
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            ops.push(if x == px { Op::Insert } else { Op::Delete });
        }
        (x, y) = (px, py);
    }
    ops.reverse();
    Some(ops)
}

#[cfg(test)]
mod tests {
    use super::unified;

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
