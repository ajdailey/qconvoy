//! Row changes as a [`crate::view::SendView`] receives them, and their
//! application to a view's own copy of the rows.
//!
//! A removal is a list of index ranges before the removal, ascending and
//! disjoint. A move is the new order as ranges of indices before the move,
//! concatenated; together they cover every index once.

use std::ops::Range;

/// `values` as ranges of values that rise by one.
pub fn runs(values: &[usize]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for v in values {
        match out.last_mut() {
            Some(r) if r.end == *v => r.end = v.saturating_add(1),
            _ => out.push(*v..v.saturating_add(1)),
        }
    }
    out
}

/// Removes the index `ranges` from `items` in one pass.
pub fn remove<T>(items: &mut Vec<T>, ranges: &[Range<usize>]) {
    let mut next = ranges.iter().peekable();
    let mut i = 0usize;
    items.retain(|_| {
        while next.next_if(|r| r.end <= i).is_some() {}
        let gone = next.peek().is_some_and(|r| r.contains(&i));
        i = i.saturating_add(1);
        !gone
    });
}

/// The span of positions a move changes: positions outside it keep their
/// row. Empty when nothing moved.
pub fn span(order: &[Range<usize>]) -> Range<usize> {
    let mut lo = 0usize;
    let mut head = order.iter();
    for r in head.by_ref() {
        if r.start != lo {
            break;
        }
        lo = r.end;
    }
    let total: usize = order.iter().map(ExactSizeIterator::len).sum();
    let mut hi = total;
    for r in order.iter().rev() {
        if r.end != hi || hi <= lo {
            break;
        }
        hi = r.start;
    }
    lo..hi.max(lo)
}

/// The indices before the move of the rows in `span`, in their new order.
pub fn within(order: &[Range<usize>], span: Range<usize>) -> impl Iterator<Item = usize> {
    order
        .iter()
        .filter(move |r| r.start >= span.start && r.end <= span.end)
        .flat_map(Clone::clone)
}

/// The most ranges [`blocks`] splits a move into.
pub const MAX_RANGES: usize = 128;

/// The blocks of `order` that move: each range of indices before the move,
/// with the index it starts at after it. The other ranges keep their
/// relative order and are the longest such set. Removing every block, then
/// inserting each at its index in the order returned, applies the move.
/// `None` past [`MAX_RANGES`] ranges.
pub fn blocks(order: &[Range<usize>]) -> Option<Vec<(Range<usize>, usize)>> {
    if order.len() > MAX_RANGES {
        return None;
    }
    // The heaviest chain of ranges whose starts rise: O(ranges squared).
    let mut best: Vec<(usize, Option<usize>)> = Vec::with_capacity(order.len());
    for (i, r) in order.iter().enumerate() {
        let mut here = (r.len(), None);
        for (j, (w, _)) in best.iter().enumerate().take(i) {
            let rises = order.get(j).is_some_and(|o| o.start < r.start);
            if rises && w.saturating_add(r.len()) > here.0 {
                here = (w.saturating_add(r.len()), Some(j));
            }
        }
        best.push(here);
    }
    let mut stay = vec![false; order.len()];
    let mut at = best
        .iter()
        .enumerate()
        .max_by_key(|(_, (w, _))| *w)
        .map(|(i, _)| i);
    while let Some(i) = at {
        if let Some(s) = stay.get_mut(i) {
            *s = true;
        }
        at = best.get(i).and_then(|(_, p)| *p);
    }
    let mut pos = 0usize;
    let mut out = Vec::new();
    for (r, s) in order.iter().zip(stay) {
        if !s {
            out.push((r.clone(), pos));
        }
        pos = pos.saturating_add(r.len());
    }
    Some(out)
}

/// Puts `items` in `order` and returns the span that changed, the only
/// positions a view has to redraw. Indices outside `items` are skipped.
pub fn reorder<T>(items: &mut Vec<T>, order: &[Range<usize>]) -> Range<usize> {
    let span = span(order);
    if span.is_empty() || span.end > items.len() {
        return span.start..span.start;
    }
    let start = span.start;
    let mut old: Vec<Option<T>> = items.drain(span.clone()).map(Some).collect();
    let moved: Vec<T> = within(order, span.clone())
        .filter_map(|i| old.get_mut(i.wrapping_sub(start)).and_then(Option::take))
        .collect();
    items.splice(start..start, moved);
    span
}

#[cfg(test)]
#[allow(
    clippy::single_range_in_vec_init,
    reason = "a one-range order or removal is a case under test"
)]
mod tests {
    use super::*;

    #[test]
    fn runs_join_consecutive_values() {
        assert_eq!(runs(&[0, 1, 2, 5, 7, 8, 3]), [0..3, 5..6, 7..9, 3..4]);
        assert!(runs(&[]).is_empty());
    }

    #[test]
    fn remove_drops_every_range_in_one_pass() {
        let mut v: Vec<usize> = (0..10).collect();
        remove(&mut v, &[0..2, 4..5, 8..10]);
        assert_eq!(v, [2, 3, 5, 6, 7]);
        remove(&mut v, &[]);
        assert_eq!(v.len(), 5);
        remove(&mut v, &[3..99]);
        assert_eq!(v, [2, 3, 5]);
    }

    #[test]
    fn blocks_move_the_fewest_rows() {
        let apply = |order: &[Range<usize>]| {
            let mut v: Vec<usize> = (0..10).collect();
            let blocks = blocks(order).unwrap();
            let moving: Vec<Vec<usize>> =
                blocks.iter().map(|(r, _)| v[r.clone()].to_vec()).collect();
            let mut gone: Vec<Range<usize>> = blocks.iter().map(|(r, _)| r.clone()).collect();
            gone.sort_by_key(|r| r.start);
            remove(&mut v, &gone);
            for ((_, at), rows) in blocks.iter().zip(moving) {
                v.splice(*at..*at, rows);
            }
            let mut want: Vec<usize> = (0..10).collect();
            reorder(&mut want, order);
            assert_eq!(v, want);
            blocks
        };
        assert_eq!(apply(&[1..10, 0..1]), [(0..1, 9)]);
        assert_eq!(apply(&[9..10, 0..9]), [(9..10, 0)]);
        assert_eq!(apply(&[0..2, 4..5, 2..4, 5..10]), [(4..5, 2)]);
        assert_eq!(apply(&[3..4, 7..8, 0..3, 4..7, 8..10]).len(), 2);
        assert!(apply(&[0..10]).is_empty());
        let many: Vec<Range<usize>> = (0..=MAX_RANGES).rev().map(|i| i..i + 1).collect();
        assert!(blocks(&many).is_none());
    }

    #[test]
    fn reorder_rebuilds_only_the_changed_span() {
        let mut v: Vec<usize> = (0..6).collect();
        assert_eq!(reorder(&mut v, &[0..1, 3..4, 1..3, 4..6]), 1..4);
        assert_eq!(v, [0, 3, 1, 2, 4, 5]);
        assert_eq!(reorder(&mut v, &[1..6, 0..1]), 0..6);
        assert_eq!(v, [3, 1, 2, 4, 5, 0]);
        assert!(reorder(&mut v, &[0..6]).is_empty());
        assert!(reorder(&mut v, &[]).is_empty());
        assert_eq!(v.len(), 6);
    }
}
