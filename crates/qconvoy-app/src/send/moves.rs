//! Row moves applied in place, for the Send table.
//!
//! Each function takes the rows and the selected indices (ascending) and
//! returns the move as [`change`] states one: the new order as ranges of
//! indices before the move, empty when nothing moved. A step rotates each
//! selected run past one neighbor; a gather extracts the moving rows and
//! splices them in at the drop line. Neither copies the unmoved rows into a
//! new allocation.

use std::ops::Range;

use super::change;

/// Moves each selected run up one place, past the unselected row above it.
pub fn up<T>(rows: &mut [T], selected: &mut [usize]) -> Vec<Range<usize>> {
    let n = rows.len();
    let mut pieces = Vec::new();
    let mut moved = Vec::new();
    let mut at = 0;
    for r in change::runs(selected) {
        if r.start == 0 || r.end > n {
            continue;
        }
        let above = r.start.saturating_sub(1);
        push(&mut pieces, at..above);
        push(&mut pieces, r.clone());
        push(&mut pieces, above..r.start);
        if let Some(s) = rows.get_mut(above..r.end) {
            s.rotate_left(1);
        }
        at = r.end;
        moved.push(r);
    }
    shift(selected, &moved, |i| i.saturating_sub(1));
    finish(pieces, at, n)
}

/// Moves each selected run down one place, past the unselected row below it.
pub fn down<T>(rows: &mut [T], selected: &mut [usize]) -> Vec<Range<usize>> {
    let n = rows.len();
    let mut pieces = Vec::new();
    let mut moved = Vec::new();
    let mut at = 0;
    for r in change::runs(selected) {
        if r.end >= n {
            continue;
        }
        let below = r.end.saturating_add(1);
        push(&mut pieces, at..r.start);
        push(&mut pieces, r.end..below);
        push(&mut pieces, r.clone());
        if let Some(s) = rows.get_mut(r.start..below) {
            s.rotate_right(1);
        }
        at = below;
        moved.push(r);
    }
    shift(selected, &moved, |i| i.saturating_add(1));
    finish(pieces, at, n)
}

/// Moves the rows at `moving` (ascending, distinct, each below the row
/// count) to the drop line before the row at `to` (`to` past the end drops
/// at the end), keeping their order; they become the selection.
pub fn gather<T>(
    rows: &mut Vec<T>,
    selected: &mut Vec<usize>,
    moving: &[usize],
    to: usize,
) -> Vec<Range<usize>> {
    let n = rows.len();
    let count = moving.len();
    let rest = n.saturating_sub(count);
    let before = moving.partition_point(|i| *i < to.min(n));
    let at = to
        .min(rest.saturating_add(before))
        .saturating_sub(before)
        .min(rest);
    *selected = (at..at.saturating_add(count)).collect();
    let Some(&first) = moving.first().filter(|f| **f < n) else {
        return Vec::new();
    };
    let runs = change::runs(moving);
    let (head, tail) = split(&gaps(&runs, n), at);
    let mut pieces = Vec::new();
    for r in head.into_iter().chain(runs).chain(tail) {
        push(&mut pieces, r);
    }
    if change::span(&pieces).is_empty() {
        return Vec::new();
    }
    let mut next = moving.iter().peekable();
    let mut i = first;
    let taken: Vec<T> = rows
        .extract_if(first.., |_| {
            let hit = next.next_if(|m| **m == i).is_some();
            i = i.saturating_add(1);
            hit
        })
        .collect();
    let at = at.min(rows.len());
    rows.splice(at..at, taken);
    pieces
}

/// Appends `r` to `pieces`, joined to the last range when it continues it.
fn push(pieces: &mut Vec<Range<usize>>, r: Range<usize>) {
    if r.is_empty() {
        return;
    }
    match pieces.last_mut() {
        Some(last) if last.end == r.start => last.end = r.end,
        _ => pieces.push(r),
    }
}

/// The pieces with the unmoved rows from `at` to the end, or empty when
/// nothing moved.
fn finish(mut pieces: Vec<Range<usize>>, at: usize, n: usize) -> Vec<Range<usize>> {
    push(&mut pieces, at..n);
    if change::span(&pieces).is_empty() {
        return Vec::new();
    }
    pieces
}

/// Applies `f` to each index of `selected` inside one of `moved`; both
/// ascending.
fn shift(selected: &mut [usize], moved: &[Range<usize>], f: impl Fn(usize) -> usize) {
    let mut runs = moved.iter().peekable();
    for i in selected.iter_mut() {
        while runs.next_if(|r| r.end <= *i).is_some() {}
        if runs.peek().is_some_and(|r| r.contains(i)) {
            *i = f(*i);
        }
    }
}

/// The ranges of `0..n` outside `runs` (ascending, disjoint).
fn gaps(runs: &[Range<usize>], n: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for r in runs {
        if r.start > at {
            out.push(at..r.start);
        }
        at = r.end;
    }
    if n > at {
        out.push(at..n);
    }
    out
}

/// `ranges` split after their first `count` indices.
fn split(ranges: &[Range<usize>], count: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (mut head, mut tail) = (Vec::new(), Vec::new());
    let mut left = count;
    for r in ranges {
        let take = r.len().min(left);
        left = left.saturating_sub(take);
        let mid = r.start.saturating_add(take);
        push(&mut head, r.start..mid);
        push(&mut tail, mid..r.end);
    }
    (head, tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The new order as old indices, built the plain way: a full index
    /// list, as the moves' result must match.
    fn reference_step(n: usize, sel: &[usize], up: bool) -> Vec<usize> {
        let mut flags = vec![false; n];
        sel.iter().for_each(|i| flags[*i] = true);
        let mut order: Vec<usize> = (0..n).collect();
        let pairs: Vec<usize> = if up {
            (1..n).collect()
        } else {
            (1..n).rev().collect()
        };
        for i in pairs {
            let (lead, other) = if up { (i, i - 1) } else { (i - 1, i) };
            if flags[lead] && !flags[other] {
                order.swap(i - 1, i);
                flags.swap(i - 1, i);
            }
        }
        order
    }

    fn reference_gather(n: usize, moving: &[usize], to: usize) -> Vec<usize> {
        let before = moving.iter().filter(|i| **i < to.min(n)).count();
        let (moved, mut rest): (Vec<usize>, Vec<usize>) = (0..n).partition(|i| moving.contains(i));
        let at = to
            .min(rest.len() + before)
            .saturating_sub(before)
            .min(rest.len());
        rest.splice(at..at, moved);
        rest
    }

    /// Checks one move against its reference order: the rows, the returned
    /// ranges and the selection, which follows its rows.
    fn check(
        n: usize,
        sel: &[usize],
        want: &[usize],
        run: impl Fn(&mut Vec<usize>, &mut Vec<usize>) -> Vec<Range<usize>>,
    ) {
        let mut rows: Vec<usize> = (0..n).collect();
        let mut selected = sel.to_vec();
        let order = run(&mut rows, &mut selected);
        assert_eq!(rows, want, "rows, n {n}, selection {sel:?}");
        let mut copy: Vec<usize> = (0..n).collect();
        change::reorder(&mut copy, &order);
        assert_eq!(copy, want, "a view's copy, n {n}, selection {sel:?}");
        let identity = want.iter().enumerate().all(|(i, o)| i == *o);
        if identity {
            assert!(order.is_empty(), "{order:?}");
        } else {
            assert_eq!(
                order,
                change::runs(want),
                "ranges, n {n}, selection {sel:?}"
            );
        }
        let mut after: Vec<usize> = selected.iter().map(|i| rows[*i]).collect();
        after.sort_unstable();
        assert_eq!(after, sel, "selection, n {n}");
    }

    #[test]
    fn every_move_of_every_selection_matches_the_full_index_order() {
        for n in 0..=7usize {
            for mask in 0u32..(1 << n) {
                let sel: Vec<usize> = (0..n).filter(|i| mask & (1 << i) != 0).collect();
                check(n, &sel, &reference_step(n, &sel, true), |r, s| up(r, s));
                check(n, &sel, &reference_step(n, &sel, false), |r, s| down(r, s));
                for to in 0..=n + 1 {
                    let want = reference_gather(n, &sel, to);
                    check(n, &sel, &want, |r, s| {
                        let moving = std::mem::take(s);
                        gather(r, s, &moving, to)
                    });
                }
            }
        }
    }
}
