//! The Procrustes alignment: both files laid out in the old file's order.
//!
//! Nothing here is inferred. The row and column permutations are the
//! bijections the diff already holds, and `Diff::order` only marks which
//! members of them the diff reports as moved. The alignment is built from the
//! complete bijections rather than from the moved sets, because a moved set is
//! one minimum explanation chosen by a tie-break, and a layout built from it
//! would inherit that arbitrariness.

use std::collections::BTreeSet;

use crate::{Coordinate, Diff};

/// Both files' rows and columns in the old file's order, every position on
/// each side appearing exactly once. Positions are one-based, as everywhere in
/// the public model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alignment {
    pub rows: Vec<AlignedRow>,
    pub columns: Vec<AlignedColumn>,
}

/// One slot of the aligned row sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlignedRow {
    /// A one-to-one matched row at its old position. `moved` is membership in
    /// `Diff::order.rows`.
    Matched { row: Coordinate, moved: bool },
    /// An old row with no new counterpart, at its old position.
    Dropped { old: usize },
    /// A new row with no old counterpart, placed by the anchoring rule.
    Added { new: usize },
    /// An old row and the several new rows sharing its key, at the old row's
    /// position. Fanout ordering stays inside the event, so nothing in it is
    /// marked as moved.
    Fanout { old: usize, new: Vec<usize> },
}

/// One slot of the aligned column sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlignedColumn {
    /// An identity at its old position. `moved` is membership in
    /// `Diff::order.columns`.
    Identified { column: Coordinate, moved: bool },
    /// An old column with no new counterpart, at its old position.
    Dropped { old: usize },
    /// A new column with no old counterpart, placed by the anchoring rule.
    Added { new: usize },
}

impl Diff {
    /// Lay both files out in the old file's order.
    ///
    /// Every old position takes its own slot in old order. A new position
    /// with no old counterpart has no old position to take, so it is anchored:
    /// it goes immediately before the slot of the nearest following new
    /// position that does belong to an old slot, and an addition following
    /// every such position goes last. Additions sharing an anchor keep their
    /// new order. Anchoring forward is what keeps appended rows at the end,
    /// appending being far commoner than prepending. The rule is the same for
    /// rows and columns, and the layout is a pure function of the diff.
    pub fn aligned(&self) -> Alignment {
        let moved_rows: BTreeSet<(usize, usize)> =
            self.order.rows.iter().map(Coordinate::positions).collect();
        let moved_columns: BTreeSet<(usize, usize)> = self
            .order
            .columns
            .iter()
            .map(Coordinate::positions)
            .collect();

        let mut rows = Placement::default();
        for row in &self.rows.matched {
            let (old, new) = row.positions();
            rows.slot(
                old,
                &[new],
                AlignedRow::Matched {
                    row: row.clone(),
                    moved: moved_rows.contains(&(old, new)),
                },
            );
        }
        for &old in &self.rows.dropped {
            rows.slot(old, &[], AlignedRow::Dropped { old });
        }
        for event in &self.rows.fanout {
            rows.slot(
                event.old,
                &event.new,
                AlignedRow::Fanout {
                    old: event.old,
                    new: event.new.clone(),
                },
            );
        }

        let mut columns = Placement::default();
        for identity in &self.columns.identities {
            let (old, new) = identity.column.positions();
            columns.slot(
                old,
                &[new],
                AlignedColumn::Identified {
                    column: identity.column.clone(),
                    moved: moved_columns.contains(&(old, new)),
                },
            );
        }
        for &old in &self.columns.dropped {
            columns.slot(old, &[], AlignedColumn::Dropped { old });
        }

        Alignment {
            rows: rows.finish(&self.rows.added, |new| AlignedRow::Added { new }),
            columns: columns.finish(&self.columns.added, |new| AlignedColumn::Added { new }),
        }
    }
}

/// The old-position slots of one axis and the new positions each one holds.
struct Placement<T> {
    /// `(old, item)`, one per old position, in any order.
    slots: Vec<(usize, T)>,
    /// `(new, old)` for every new position that belongs to an old slot.
    anchors: Vec<(usize, usize)>,
}

impl<T> Default for Placement<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            anchors: Vec::new(),
        }
    }
}

impl<T> Placement<T> {
    fn slot(&mut self, old: usize, new: &[usize], item: T) {
        self.slots.push((old, item));
        self.anchors.extend(new.iter().map(|&new| (new, old)));
    }

    /// The slots in old order, each preceded by the additions anchored to it
    /// and the unanchored additions last.
    fn finish(mut self, added: &[usize], make: impl Fn(usize) -> T) -> Vec<T> {
        self.slots.sort_unstable_by_key(|&(old, _)| old);
        debug_assert!(self.slots.windows(2).all(|pair| pair[0].0 < pair[1].0));
        self.anchors.sort_unstable();

        // Each addition's anchor is the old slot of the first anchored new
        // position after it; `None` is "after every old slot".
        let mut anchored: Vec<(Option<usize>, usize)> = added
            .iter()
            .map(|&new| {
                let next = self
                    .anchors
                    .partition_point(|&(position, _)| position < new);
                (self.anchors.get(next).map(|&(_, old)| old), new)
            })
            .collect();
        // Grouped by anchor with the unanchored last, in new order within
        // each group.
        anchored.sort_unstable_by_key(|&(anchor, new)| (anchor.is_none(), anchor, new));

        let mut result = Vec::with_capacity(self.slots.len() + anchored.len());
        let mut pending = anchored.into_iter().peekable();
        for (old, item) in self.slots {
            while let Some(&(Some(anchor), new)) = pending.peek() {
                if anchor != old {
                    break;
                }
                result.push(make(new));
                pending.next();
            }
            result.push(item);
        }
        for (anchor, new) in pending {
            debug_assert!(anchor.is_none(), "every anchor is an old slot");
            result.push(make(new));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use arrow_array::RecordBatch;
    use test_support::table;

    use super::{AlignedColumn, AlignedRow, Alignment};
    use crate::{Coordinate, Diff, DiffOptions, diff_tables};

    fn diff(old: &RecordBatch, new: &RecordBatch, key: &[&str]) -> Diff {
        let options = DiffOptions {
            key: key.iter().map(|value| (*value).to_owned()).collect(),
            ..DiffOptions::default()
        };
        diff_tables(old, new, &options).unwrap()
    }

    fn matched(old: usize, new: usize, moved: bool) -> AlignedRow {
        AlignedRow::Matched {
            row: Coordinate::from_zero_based(old - 1, new - 1),
            moved,
        }
    }

    fn identified(old: usize, new: usize, moved: bool) -> AlignedColumn {
        AlignedColumn::Identified {
            column: Coordinate::from_zero_based(old - 1, new - 1),
            moved,
        }
    }

    /// Every position of each side appears exactly once, and the moved marks
    /// are exactly the diff's moved sets.
    fn assert_complete(diff: &Diff, alignment: &Alignment, rows: [usize; 2], columns: [usize; 2]) {
        let mut old = Vec::new();
        let mut new = Vec::new();
        let mut moved = Vec::new();
        for row in &alignment.rows {
            match row {
                AlignedRow::Matched { row, moved: flag } => {
                    let (o, n) = row.positions();
                    old.push(o);
                    new.push(n);
                    if *flag {
                        moved.push(row.clone());
                    }
                }
                AlignedRow::Dropped { old: o } => old.push(*o),
                AlignedRow::Added { new: n } => new.push(*n),
                AlignedRow::Fanout { old: o, new: n } => {
                    old.push(*o);
                    new.extend(n);
                }
            }
        }
        new.sort_unstable();
        assert_eq!(old, (1..=rows[0]).collect::<Vec<_>>(), "old rows in order");
        assert_eq!(new, (1..=rows[1]).collect::<Vec<_>>(), "every new row once");
        let mut expected = diff.order.rows.clone();
        expected.sort_by_key(Coordinate::positions);
        assert_eq!(moved, expected);

        let mut old = Vec::new();
        let mut new = Vec::new();
        let mut moved = Vec::new();
        for column in &alignment.columns {
            match column {
                AlignedColumn::Identified {
                    column,
                    moved: flag,
                } => {
                    let (o, n) = column.positions();
                    old.push(o);
                    new.push(n);
                    if *flag {
                        moved.push(column.clone());
                    }
                }
                AlignedColumn::Dropped { old: o } => old.push(*o),
                AlignedColumn::Added { new: n } => new.push(*n),
            }
        }
        new.sort_unstable();
        assert_eq!(old, (1..=columns[0]).collect::<Vec<_>>());
        assert_eq!(new, (1..=columns[1]).collect::<Vec<_>>());
        let mut expected = diff.order.columns.clone();
        expected.sort_by_key(Coordinate::positions);
        assert_eq!(moved, expected);
    }

    #[test]
    fn an_unchanged_table_aligns_to_itself() {
        let old = table! { "id" => [1, 2], "v" => [3, 4] };
        let diff = diff(&old, &old.clone(), &["id"]);

        let alignment = diff.aligned();

        assert_eq!(
            alignment,
            Alignment {
                rows: vec![matched(1, 1, false), matched(2, 2, false)],
                columns: vec![identified(1, 1, false), identified(2, 2, false)],
            }
        );
    }

    #[test]
    fn rows_take_old_order_and_trailing_additions_go_last() {
        // old a, b, c, d; new c, a, b, x: c moved, d dropped, x added.
        let old = table! { "id" => ["a", "b", "c", "d"], "v" => [1, 2, 3, 4] };
        let new = table! { "id" => ["c", "a", "b", "x"], "v" => [3, 1, 2, 9] };
        let diff = diff(&old, &new, &["id"]);

        let alignment = diff.aligned();

        // Nothing matched follows x in new, so it goes last.
        assert_eq!(
            alignment.rows,
            [
                matched(1, 2, false),
                matched(2, 3, false),
                matched(3, 1, true),
                AlignedRow::Dropped { old: 4 },
                AlignedRow::Added { new: 4 },
            ]
        );
        assert_complete(&diff, &alignment, [4, 4], [2, 2]);
    }

    #[test]
    fn additions_precede_their_new_successor_and_trailing_ones_go_last() {
        let old = table! { "id" => [1, 2, 3], "v" => [1, 2, 3] };
        let new = table! { "id" => [8, 9, 1, 2, 5, 3, 6, 7], "v" => [8, 9, 1, 2, 5, 3, 6, 7] };
        let diff = diff(&old, &new, &["id"]);

        let alignment = diff.aligned();

        // 8 and 9 precede 1 in new, and 5 precedes 3; 6 and 7 follow every
        // matched row, so they go last. Each run keeps its new order.
        assert_eq!(
            alignment.rows,
            [
                AlignedRow::Added { new: 1 },
                AlignedRow::Added { new: 2 },
                matched(1, 3, false),
                matched(2, 4, false),
                AlignedRow::Added { new: 5 },
                matched(3, 6, false),
                AlignedRow::Added { new: 7 },
                AlignedRow::Added { new: 8 },
            ]
        );
        assert_complete(&diff, &alignment, [3, 8], [2, 2]);
    }

    #[test]
    fn columns_align_by_identity_through_renames_moves_and_adds() {
        // name is renamed to full_name, city moves, email is added.
        let old = table! {
            "id" => [1, 2],
            "name" => ["ann", "bob"],
            "score" => [10, 20],
            "city" => ["x", "y"],
        };
        let new = table! {
            "id" => [1, 2],
            "city" => ["x", "y"],
            "full_name" => ["ann", "bob"],
            "score" => [10, 20],
            "email" => ["a@", "b@"],
        };
        let diff = diff(&old, &new, &["id"]);

        let alignment = diff.aligned();

        assert_eq!(
            alignment.columns,
            [
                identified(1, 1, false),
                identified(2, 3, false),
                identified(3, 4, false),
                identified(4, 2, true),
                AlignedColumn::Added { new: 5 },
            ]
        );
        assert_complete(&diff, &alignment, [2, 2], [4, 5]);
    }

    #[test]
    fn a_dropped_column_keeps_its_old_slot() {
        let old = table! { "id" => [1, 2], "gone" => [0, 0], "v" => [3, 4] };
        let new = table! { "id" => [1, 2], "v" => [3, 4] };
        let diff = diff(&old, &new, &["id"]);

        assert_eq!(
            diff.aligned().columns,
            [
                identified(1, 1, false),
                AlignedColumn::Dropped { old: 2 },
                identified(3, 2, false),
            ]
        );
    }

    #[test]
    fn a_swap_aligns_each_column_under_its_old_self() {
        let old = table! {
            "id" => [1, 2, 3, 4, 5, 6],
            "a" => ["p", "q", "r", "s", "t", "u"],
            "b" => [10, 20, 30, 40, 50, 60],
        };
        let new = table! {
            "id" => [1, 2, 3, 4, 5, 6],
            "a" => [10, 20, 30, 40, 50, 60],
            "b" => ["p", "q", "r", "s", "t", "u"],
        };
        let diff = diff(&old, &new, &["id"]);

        let alignment = diff.aligned();

        assert_eq!(
            alignment.columns,
            [
                identified(1, 1, false),
                identified(2, 3, false),
                identified(3, 2, true),
            ]
        );
        assert_complete(&diff, &alignment, [6, 6], [3, 3]);
    }

    #[test]
    fn a_fanout_keeps_its_old_slot_and_anchors_what_follows() {
        let old = table! {
            "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            "v" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        };
        let new = table! {
            "id" => [1, 2, 3, 4, 4, 50, 5, 6, 7, 8, 9, 10, 11],
            "v" => [1, 2, 3, 4, 0, 50, 5, 6, 7, 8, 9, 10, 11],
        };
        let diff = diff(&old, &new, &["id"]);

        let alignment = diff.aligned();

        // 50 precedes old row 5 in new, so it sits between the fanout and 5.
        assert_eq!(
            alignment.rows[..6],
            [
                matched(1, 1, false),
                matched(2, 2, false),
                matched(3, 3, false),
                AlignedRow::Fanout {
                    old: 4,
                    new: vec![4, 5],
                },
                AlignedRow::Added { new: 6 },
                matched(5, 7, false),
            ]
        );
        assert_complete(&diff, &alignment, [11, 13], [2, 2]);
    }

    #[test]
    fn positional_matching_aligns_rows_to_themselves() {
        // Matching by position cannot see the reversal: each row pairs with
        // the row at its own position, so nothing moves and the extra new
        // row is an addition at the end.
        let old = table! { "v" => [1, 2, 3] };
        let new = table! { "v" => [3, 2, 1, 4] };
        let diff = diff(&old, &new, &[crate::POSITIONAL_COMPONENT]);

        let alignment = diff.aligned();

        assert!(diff.key.columns.is_empty());
        assert!(diff.order.rows.is_empty());
        assert!(
            alignment
                .rows
                .iter()
                .all(|row| !matches!(row, AlignedRow::Matched { moved: true, .. }))
        );
        assert_complete(&diff, &alignment, [3, 4], [1, 1]);
    }

    #[test]
    fn alignment_is_deterministic() {
        let old = table! { "id" => [5, 4, 3, 2, 1], "v" => [1, 2, 3, 4, 5] };
        let new = table! { "id" => [1, 7, 3, 5, 6, 2], "v" => [5, 0, 3, 1, 0, 4] };
        let diff = diff(&old, &new, &["id"]);

        let first = format!("{:?}", diff.aligned());
        for _ in 0..5 {
            assert_eq!(format!("{:?}", diff.aligned()), first);
        }
        assert_complete(&diff, &diff.aligned(), [5, 6], [2, 2]);
    }
}
