//! which parts of the frame to copy to the canvas
//!
//! the renderer reports the damage as disjoint rectangles. copying each one costs a call and an `ImageData`,
//! copying the box around all of them costs every pixel in it, so close rectangles are joined and far ones are not

/// a rectangle in physical pixels, `x0 y0 x1 y1`, empty rectangles are never kept
pub(crate) type Span = [i32; 4];

/// what one more copy costs, in pixels it could have copied instead. a copy is a call into the browser, an
/// `ImageData` and an upload, measured at about this many pixels of the copy itself
pub(crate) const CALL_COST: i64 = 16_384;

/// more rectangles than this are copied as their bounding box, joining them costs more than it saves
const LIMIT: usize = 96;

fn area([x0, y0, x1, y1]: Span) -> i64 {
    i64::from(x1 - x0) * i64::from(y1 - y0)
}

fn union(a: Span, b: Span) -> Span {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// joins rectangles in place until a join would copy more than it saves
///
/// two are joined while the pixels their union adds over the two cost less than the call it saves, the
/// cheapest join first. what is left is disjoint where the damage was
pub(crate) fn merge(spans: &mut Vec<Span>, call_cost: i64) {
    if spans.len() > LIMIT {
        let all = spans.iter().copied().reduce(union);
        spans.clear();
        spans.extend(all);
        return;
    }
    loop {
        let mut best: Option<(i64, usize, usize)> = None;
        for i in 0..spans.len() {
            for j in i + 1..spans.len() {
                let cost = area(union(spans[i], spans[j])) - area(spans[i]) - area(spans[j]);
                if cost < call_cost && best.is_none_or(|(least, ..)| cost < least) {
                    best = Some((cost, i, j));
                }
            }
        }
        let Some((_, i, j)) = best else { return };
        spans[i] = union(spans[i], spans[j]);
        spans.swap_remove(j);
    }
}

/// the pixels a set of rectangles covers, counting overlaps twice
pub(crate) fn pixels(spans: &[Span]) -> u64 {
    spans.iter().map(|&span| area(span) as u64).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(mut spans: Vec<Span>) -> Vec<Span> {
        merge(&mut spans, CALL_COST);
        spans.sort();
        spans
    }

    #[test]
    fn a_lone_rectangle_stays() {
        assert_eq!(merged(vec![[10, 10, 50, 40]]), [[10, 10, 50, 40]]);
        assert!(merged(vec![]).is_empty());
    }

    #[test]
    fn far_rectangles_are_copied_apart() {
        // a spinner at the top of the screen and a skeleton at the bottom: the box around them is a screen
        let spans = vec![[100, 20, 164, 84], [1100, 700, 1180, 780]];
        assert_eq!(merged(spans.clone()), {
            let mut spans = spans;
            spans.sort();
            spans
        });
    }

    #[test]
    fn near_rectangles_are_one_copy() {
        // two lines of a text, a few rows apart
        let spans = vec![[10, 10, 200, 24], [10, 28, 180, 42]];
        assert_eq!(merged(spans), [[10, 10, 200, 42]]);
    }

    #[test]
    fn joins_chain_until_the_cost_is_too_high() {
        let spans = vec![[0, 0, 32, 32], [40, 0, 72, 32], [80, 0, 112, 32], [2000, 0, 2032, 32]];
        assert_eq!(merged(spans), [[0, 0, 112, 32], [2000, 0, 2032, 32]]);
    }

    #[test]
    fn a_swarm_is_its_bounding_box() {
        let spans = (0..200)
            .map(|i| [i * 100, i * 7, i * 100 + 4, i * 7 + 4])
            .collect::<Vec<_>>();
        assert_eq!(merged(spans), [[0, 0, 19904, 1397]]);
    }

    #[test]
    fn merging_never_copies_less_than_the_damage() {
        let spans = vec![[0, 0, 10, 10], [5, 5, 30, 12], [300, 300, 340, 360]];
        let merged = merged(spans.clone());
        assert!(pixels(&merged) >= pixels(&spans) - 25);
        for span in spans {
            assert!(
                merged
                    .iter()
                    .any(|m| m[0] <= span[0] && m[1] <= span[1] && m[2] >= span[2] && m[3] >= span[3])
            );
        }
    }
}
