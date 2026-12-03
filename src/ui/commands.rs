//! The command logic behind the HTTP API.
//!
//! These are plain functions over `&Session`; the routes in `http.rs` are
//! thin wrappers, so the whole surface is testable without a server. Every
//! list is paginated and every value is fetched through the session's
//! `Lookup` only for the page being returned.

use std::collections::{BTreeMap, BTreeSet};

use crate::human::{problem_lines, write_human};
use crate::{AlignedColumn, AlignedRow, Diff, KeyBasis, Side};

use crate::ui::dto::{
    self, CellRowDto, ColumnCellDto, ColumnGroupSummaryDto, ColumnGroupsDto, ColumnHeaderDto,
    ColumnRowDto, ColumnViewDto, EditedGroupSummaryDto, EditedGroupsDto, FanoutGroupDto, PageDto,
    ProcrustesColumnDto, ProcrustesRowDto, ProcrustesViewDto, RowLineDto, RowMappingDto,
    RowMappingRowDto, RowViewDto, SchemaRowDto, SessionSummaryDto, SideBySideDto, SideColumnDto,
    SideRowDto, ValueDto,
};
use crate::ui::session::Session;

/// One identity pair, zero-based positions converted once.
#[derive(Clone, Copy)]
struct Pair {
    old: usize,
    new: usize,
}

fn identities(diff: &Diff) -> Vec<Pair> {
    diff.columns
        .identities
        .iter()
        .map(|identity| {
            let (old, new) = identity.column.positions();
            Pair {
                old: old - 1,
                new: new - 1,
            }
        })
        .collect()
}

fn key_positions(diff: &Diff, side: Side) -> Vec<usize> {
    diff.key
        .columns
        .iter()
        .map(|column| {
            let (old, new) = column.positions();
            match side {
                Side::Old => old - 1,
                Side::New => new - 1,
            }
        })
        .collect()
}

/// The key values of one row as values, or the row's own position when the
/// key is positional — a positional key's identity is the position.
fn raw_key_values(session: &Session, side: Side, row: usize) -> Vec<crate::Value> {
    let positions = key_positions(&session.diff, side);
    if positions.is_empty() {
        return vec![crate::Value::Int64(row as i64 + 1)];
    }
    positions
        .iter()
        .map(|&column| {
            session
                .lookup()
                .value(side, row as u32 + 1, column as u32 + 1)
                .expect("model positions are in range")
        })
        .collect()
}

/// The key values of one row, as the frontend renders them.
fn key_values(session: &Session, side: Side, row: usize) -> Vec<ValueDto> {
    raw_key_values(session, side, row)
        .iter()
        .map(dto::value)
        .collect()
}

fn value_at(session: &Session, side: Side, row: usize, column: usize) -> ValueDto {
    dto::value(
        &session
            .lookup()
            .value(side, row as u32 + 1, column as u32 + 1)
            .expect("model positions are in range"),
    )
}

pub fn schema_panel(session: &Session, changed_only: bool) -> Vec<SchemaRowDto> {
    let diff = &session.diff;
    let key_pairs: BTreeSet<(usize, usize)> = diff
        .key
        .columns
        .iter()
        .map(|column| column.positions())
        .collect();

    // Rows sort by new-file position; a drop has none and interleaves at its
    // old position, ordered just after the row that held it.
    let mut rows: Vec<(f64, SchemaRowDto)> = Vec::new();
    for identity in &diff.columns.identities {
        let (old_pos, new_pos) = identity.column.positions();
        let old_schema = &diff.schemas.old[old_pos - 1];
        let new_schema = &diff.schemas.new[new_pos - 1];
        let renamed = old_schema.name != new_schema.name;
        let type_changed = old_schema.source_type != new_schema.source_type;
        let moved = old_pos != new_pos;
        let is_key = key_pairs.contains(&(old_pos, new_pos));
        // The key shows even in the changed-only view: it is the reader's
        // orientation for every other panel.
        if changed_only && !renamed && !type_changed && !moved && !is_key {
            continue;
        }
        rows.push((
            new_pos as f64,
            SchemaRowDto {
                status: "identity".to_owned(),
                key: is_key,
                old_pos: Some(old_pos as u32),
                old_name: Some(old_schema.name.clone()),
                new_pos: Some(new_pos as u32),
                new_name: Some(new_schema.name.clone()),
                moved,
                basis: renamed.then(|| identity.basis.name().to_owned()),
                type_change: type_changed.then(|| {
                    (
                        old_schema.source_type.clone(),
                        new_schema.source_type.clone(),
                    )
                }),
                source_type: Some(new_schema.source_type.clone()),
            },
        ));
    }
    for &added in &diff.columns.added {
        rows.push((
            added as f64,
            SchemaRowDto {
                status: "added".to_owned(),
                key: false,
                old_pos: None,
                old_name: None,
                new_pos: Some(added as u32),
                new_name: Some(diff.schemas.new[added - 1].name.clone()),
                moved: false,
                basis: None,
                type_change: None,
                source_type: Some(diff.schemas.new[added - 1].source_type.clone()),
            },
        ));
    }
    for &dropped in &diff.columns.dropped {
        rows.push((
            dropped as f64 + 0.5,
            SchemaRowDto {
                status: "dropped".to_owned(),
                key: false,
                old_pos: Some(dropped as u32),
                old_name: Some(diff.schemas.old[dropped - 1].name.clone()),
                new_pos: None,
                new_name: None,
                moved: false,
                basis: None,
                type_change: None,
                source_type: Some(diff.schemas.old[dropped - 1].source_type.clone()),
            },
        ));
    }
    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("positions are finite"));
    rows.into_iter().map(|(_, row)| row).collect()
}

pub fn session_summary(session: &Session) -> SessionSummaryDto {
    let diff = &session.diff;
    SessionSummaryDto {
        old_path: session.old_path.display().to_string(),
        new_path: session.new_path.display().to_string(),
        cells: diff.cells.len(),
        optimal: diff.summary.optimal,
        cover_columns: diff.summary.columns.len(),
        cover_rows: diff.summary.rows.len(),
        key_columns: {
            let positions = key_positions(diff, Side::New);
            if positions.is_empty() {
                vec!["row".to_owned()]
            } else {
                positions
                    .iter()
                    .map(|&column| diff.schemas.new[column].name.clone())
                    .collect()
            }
        },
        key_basis: match diff.key.basis {
            KeyBasis::Declared => "declared",
            KeyBasis::Guessed => "guessed",
            KeyBasis::Fallback => "fallback",
        }
        .to_owned(),
        key_positional: diff.key.columns.is_empty(),
        key_overlap: diff
            .key
            .overlap
            .map(|overlap| format!("{:.2}", overlap.ratio())),
        problems: problem_lines(diff),
        regenerated: diff.regeneration.is_some(),
        added_rows: diff.rows.added.len(),
        dropped_rows: diff.rows.dropped.len(),
        moved_rows: diff.order.rows.len(),
        moved_columns: diff.order.columns.len(),
        fanout_groups: diff.rows.fanout.len(),
        schema: schema_panel(session, true),
        text_output: text_output(diff),
    }
}

/// The diff's text output, rendered by the CLI's own formatter so the two
/// cannot drift apart.
fn text_output(diff: &Diff) -> String {
    let mut output = Vec::new();
    write_human(&mut output, diff).expect("writing to a Vec cannot fail");
    String::from_utf8(output).expect("the text output is UTF-8")
}

/// Compare two key values as values, for the cell view's key sort:
/// numerically where both are numeric — so 9 sorts before 10 — and by
/// kind then display text across variants, which a type-changed key
/// column can produce.
fn value_cmp(a: &crate::Value, b: &crate::Value) -> std::cmp::Ordering {
    use crate::Value;
    use std::cmp::Ordering;
    match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Boolean(x), Value::Boolean(y)) => x.cmp(y),
        (Value::Int64(x), Value::Int64(y)) => x.cmp(y),
        (Value::Double(x), Value::Double(y)) => x.total_cmp(y),
        (Value::String(x), Value::String(y)) => x.cmp(y),
        (Value::Timestamp { value: x, .. }, Value::Timestamp { value: y, .. }) => x.cmp(y),
        (Value::Date32(x), Value::Date32(y)) => x.cmp(y),
        (Value::Date64(x), Value::Date64(y)) => x.cmp(y),
        (
            Value::Decimal128 {
                value: x,
                scale: sx,
                ..
            },
            Value::Decimal128 {
                value: y,
                scale: sy,
                ..
            },
        ) if sx == sy => x.cmp(y),
        (Value::Opaque(x), Value::Opaque(y)) => x.cmp(y),
        _ => {
            let (a, b) = (dto::value(a), dto::value(b));
            a.kind.cmp(&b.kind).then_with(|| a.text.cmp(&b.text))
        }
    }
}

/// Lexicographic order over compound keys.
fn key_cmp(a: &[crate::Value], b: &[crate::Value]) -> std::cmp::Ordering {
    a.iter()
        .zip(b)
        .map(|(x, y)| value_cmp(x, y))
        .find(|&order| order != std::cmp::Ordering::Equal)
        .unwrap_or_else(|| a.len().cmp(&b.len()))
}

/// One line of the cell view, before its values are looked up.
enum CellEntry {
    /// A changed cell: `(new_row, new_col)` and its `(old_row, old_col)`,
    /// all zero-based.
    Changed((usize, usize), (usize, usize)),
    /// A non-key cell of an added row: `(new_row, new_col)`.
    Added(usize, usize),
    /// A non-key cell of a dropped row: `(old_row, old_col)`.
    Dropped(usize, usize),
}

impl CellEntry {
    /// Changed lines first, then added, then dropped, within one key or
    /// column group: the evidence before the one-sided context.
    fn kind(&self) -> usize {
        match self {
            CellEntry::Changed(..) => 0,
            CellEntry::Added(..) => 1,
            CellEntry::Dropped(..) => 2,
        }
    }

    /// The row's position on the side it exists on.
    fn row(&self) -> usize {
        match *self {
            CellEntry::Changed((row, _), _) | CellEntry::Added(row, _) => row,
            CellEntry::Dropped(row, _) => row,
        }
    }

    /// The row's key values, from the side the row exists on.
    fn key(&self, session: &Session) -> Vec<crate::Value> {
        match *self {
            CellEntry::Changed((row, _), _) | CellEntry::Added(row, _) => {
                raw_key_values(session, Side::New, row)
            }
            CellEntry::Dropped(row, _) => raw_key_values(session, Side::Old, row),
        }
    }

    /// The column's display name: the new-side name where the column has
    /// one, the old-side name for a dropped row's old-only column.
    fn column(&self, session: &Session) -> String {
        let diff = &session.diff;
        match *self {
            CellEntry::Changed((_, col), _) | CellEntry::Added(_, col) => {
                diff.schemas.new[col].name.clone()
            }
            CellEntry::Dropped(_, col) => diff.schemas.old[col].name.clone(),
        }
    }
}

/// The flat evidence table, one page: exactly `Diff::cells`, ordered by the
/// rows' key values so a row's cells stay together under its identity. On
/// request (`added_dropped`) every non-key cell of each added and dropped
/// row joins the table, present on its own side and absent on the other —
/// the row views' lines flattened into evidence, the key columns staying
/// out as they already head every line.
pub fn cells_page(
    session: &Session,
    sort: &str,
    added_dropped: bool,
    page: usize,
    page_size: usize,
) -> PageDto<CellRowDto> {
    let diff = &session.diff;

    if !added_dropped {
        let mut entries: Vec<((usize, usize), (usize, usize))> = session
            .cells
            .iter()
            .map(|(&cell, &at)| (cell, at))
            .collect();

        match sort {
            "column" => entries.sort_by_key(|((row, col), _)| (*col, *row)),
            // By the row's key values, then the column, so a row's cells
            // stay together under its identity.
            _ => {
                let mut keys: BTreeMap<usize, Vec<crate::Value>> = BTreeMap::new();
                for &((new_row, _), _) in &entries {
                    keys.entry(new_row)
                        .or_insert_with(|| raw_key_values(session, Side::New, new_row));
                }
                entries.sort_by(|((row_a, col_a), _), ((row_b, col_b), _)| {
                    key_cmp(&keys[row_a], &keys[row_b]).then(col_a.cmp(col_b))
                });
            }
        }

        let total = entries.len();
        let items = entries
            .into_iter()
            .skip(page * page_size)
            .take(page_size)
            .map(|((new_row, new_col), (old_row, old_col))| {
                changed_line(session, (new_row, new_col), (old_row, old_col))
            })
            .collect();
        return dto::page(items, total, page, page_size);
    }

    let mut entries: Vec<CellEntry> = session
        .cells
        .iter()
        .map(|(&cell, &at)| CellEntry::Changed(cell, at))
        .collect();
    // Every non-key column on the row's own side, as the added/dropped row
    // views show them.
    let key_new: BTreeSet<usize> = key_positions(diff, Side::New).into_iter().collect();
    for &added in &diff.rows.added {
        for col in 0..diff.schemas.new.len() {
            if !key_new.contains(&col) {
                entries.push(CellEntry::Added(added - 1, col));
            }
        }
    }
    let key_old: BTreeSet<usize> = key_positions(diff, Side::Old).into_iter().collect();
    for &dropped in &diff.rows.dropped {
        for col in 0..diff.schemas.old.len() {
            if !key_old.contains(&col) {
                entries.push(CellEntry::Dropped(dropped - 1, col));
            }
        }
    }

    // Keys and column names computed once per entry: the mixed set has no
    // shared column index to sort on, a dropped row's columns having no
    // new-side positions, so the display name stands in for it.
    let mut keyed: Vec<(String, Vec<crate::Value>, CellEntry)> = entries
        .into_iter()
        .map(|entry| (entry.column(session), entry.key(session), entry))
        .collect();
    match sort {
        "column" => keyed.sort_by(|(col_a, _, a), (col_b, _, b)| {
            col_a
                .cmp(col_b)
                .then(a.kind().cmp(&b.kind()))
                .then(a.row().cmp(&b.row()))
        }),
        _ => keyed.sort_by(|(col_a, key_a, a), (col_b, key_b, b)| {
            key_cmp(key_a, key_b)
                .then(a.kind().cmp(&b.kind()))
                .then(col_a.cmp(col_b))
        }),
    }

    let total = keyed.len();
    let items = keyed
        .into_iter()
        .skip(page * page_size)
        .take(page_size)
        .map(|(_, _, entry)| match entry {
            CellEntry::Changed(cell, at) => changed_line(session, cell, at),
            CellEntry::Added(row, col) => CellRowDto {
                key: key_values(session, Side::New, row),
                column: diff.schemas.new[col].name.clone(),
                old: None,
                new: Some(value_at(session, Side::New, row, col)),
                delta: None,
            },
            CellEntry::Dropped(row, col) => CellRowDto {
                key: key_values(session, Side::Old, row),
                column: diff.schemas.old[col].name.clone(),
                old: Some(value_at(session, Side::Old, row, col)),
                new: None,
                delta: None,
            },
        })
        .collect();
    dto::page(items, total, page, page_size)
}

/// One changed cell's line, values looked up for the page being returned.
fn changed_line(
    session: &Session,
    (new_row, new_col): (usize, usize),
    (old_row, old_col): (usize, usize),
) -> CellRowDto {
    // Values, not DTOs, until the delta has had its look at them.
    let old = session
        .lookup()
        .value(Side::Old, old_row as u32 + 1, old_col as u32 + 1)
        .expect("model positions are in range");
    let new = session
        .lookup()
        .value(Side::New, new_row as u32 + 1, new_col as u32 + 1)
        .expect("model positions are in range");
    CellRowDto {
        key: key_values(session, Side::New, new_row),
        column: session.diff.schemas.new[new_col].name.clone(),
        delta: dto::delta(&old, &new),
        old: Some(dto::value(&old)),
        new: Some(dto::value(&new)),
    }
}

pub fn column_view(
    session: &Session,
    all_columns: bool,
    all_rows: bool,
    include_added_dropped: bool,
    group: Option<usize>,
    page: usize,
    page_size: usize,
) -> ColumnViewDto {
    let diff = &session.diff;
    let cells = &session.cells;
    let matched = &session.matched;

    // The column view shows the cover's column edits, not every changed
    // column: a column the summary covers by its rows (a rectangle's r1–r5)
    // is the row view's story, and showing it here too would tell it twice.
    // The sidebar's sub-entries narrow that set to one group of the shared
    // grouping; the parent entry shows every edited column.
    let edited: BTreeSet<usize> = match group {
        Some(index) => column_grouping(session)
            .get(index)
            .map(|group| group.columns.iter().copied().collect())
            .unwrap_or_default(),
        None => diff
            .summary
            .columns
            .iter()
            .map(|edit| edit.column.positions().1 - 1)
            .collect(),
    };

    // Headers: edited identities as old/new pairs, unchanged identities and
    // added/dropped columns joining as singles, each group in schema order.
    let mut headers: Vec<ColumnHeaderDto> = Vec::new();
    enum Source {
        Pair(usize, usize),
        Single(Side, usize),
    }
    // Key columns are frozen at the left edge of every row, so filling in
    // unchanged columns must not repeat them as singles.
    let key_new: BTreeSet<usize> = key_positions(diff, Side::New).into_iter().collect();
    let mut sources: Vec<Source> = Vec::new();
    for pair in identities(diff) {
        if edited.contains(&pair.new) {
            sources.push(Source::Pair(pair.old, pair.new));
        } else if all_columns && !key_new.contains(&pair.new) {
            sources.push(Source::Single(Side::New, pair.new));
        }
    }
    if include_added_dropped {
        for &added in &diff.columns.added {
            sources.push(Source::Single(Side::New, added - 1));
        }
        for &dropped in &diff.columns.dropped {
            sources.push(Source::Single(Side::Old, dropped - 1));
        }
    }
    let added: BTreeSet<usize> = diff.columns.added.iter().map(|&c| c - 1).collect();
    let dropped: BTreeSet<usize> = diff.columns.dropped.iter().map(|&c| c - 1).collect();
    for source in &sources {
        headers.push(match *source {
            Source::Pair(_, new) => ColumnHeaderDto {
                name: diff.schemas.new[new].name.clone(),
                span: "pair".to_owned(),
                side: None,
                origin: "edited".to_owned(),
            },
            Source::Single(Side::New, new) => ColumnHeaderDto {
                name: diff.schemas.new[new].name.clone(),
                span: "single".to_owned(),
                side: Some("new".to_owned()),
                origin: if added.contains(&new) {
                    "added"
                } else {
                    "context"
                }
                .to_owned(),
            },
            Source::Single(Side::Old, old) => ColumnHeaderDto {
                name: diff.schemas.old[old].name.clone(),
                span: "single".to_owned(),
                side: Some("old".to_owned()),
                origin: if dropped.contains(&old) {
                    "dropped"
                } else {
                    "context"
                }
                .to_owned(),
            },
        });
    }

    let mut rows: Vec<usize> = if all_rows {
        matched.keys().copied().collect()
    } else {
        // Rows changed in a shown column; a row whose changes are all covered
        // by row edits has nothing to show here.
        cells
            .keys()
            .filter(|&(_, col)| edited.contains(col))
            .map(|&(row, _)| row)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    rows.sort_unstable();

    let total = rows.len();
    let items = rows
        .into_iter()
        .skip(page * page_size)
        .take(page_size)
        .map(|new_row| {
            let old_row = matched[&new_row];
            ColumnRowDto {
                key: key_values(session, Side::New, new_row),
                cells: sources
                    .iter()
                    .map(|source| match *source {
                        Source::Pair(old_col, new_col) => ColumnCellDto {
                            old: Some(value_at(session, Side::Old, old_row, old_col)),
                            new: Some(value_at(session, Side::New, new_row, new_col)),
                            changed: cells.contains_key(&(new_row, new_col)),
                        },
                        Source::Single(Side::New, new_col) => ColumnCellDto {
                            old: None,
                            new: Some(value_at(session, Side::New, new_row, new_col)),
                            changed: false,
                        },
                        Source::Single(Side::Old, old_col) => ColumnCellDto {
                            old: Some(value_at(session, Side::Old, old_row, old_col)),
                            new: None,
                            changed: false,
                        },
                    })
                    .collect(),
            }
        })
        .collect();
    ColumnViewDto {
        columns: headers,
        rows: dto::page(items, total, page, page_size),
    }
}

/// The columns a row-view section shows: those changed in the given rows, or
/// every identity, as new-side positions and names.
fn section_columns(
    session: &Session,
    rows: &BTreeSet<usize>,
    all_columns: bool,
) -> Vec<(usize, String)> {
    let diff = &session.diff;
    if all_columns {
        identities(diff)
            .into_iter()
            .map(|pair| (pair.new, diff.schemas.new[pair.new].name.clone()))
            .collect()
    } else {
        session
            .cells
            .keys()
            .filter(|&(row, _)| rows.contains(row))
            .map(|&(_, col)| col)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|col| (col, diff.schemas.new[col].name.clone()))
            .collect()
    }
}

/// One edited-row group: rows sharing one changed-column set.
struct EditedGroup {
    /// The shared changed columns, one-based new-side positions, as the
    /// model's `RowEdit` states them.
    columns: Vec<usize>,
    /// The group's rows, zero-based new-side and ascending.
    rows: Vec<usize>,
}

/// The edited-row grouping the sidebar's sub-entries and the edited view
/// both read, so their counts cannot disagree: the cover's row edits
/// ordered by new-side position, and rows with identical changed-column
/// sets collapsed into one group each — the summary's grouped `row_edit()`
/// line. Groups are ordered by where their first row occurs.
fn edited_grouping(session: &Session) -> (Vec<usize>, Vec<EditedGroup>) {
    let diff = &session.diff;
    let mut edits: Vec<&crate::RowEdit> = diff.summary.rows.iter().collect();
    edits.sort_by_key(|edit| edit.row.positions().1);
    let mut order = Vec::new();
    let mut groups: Vec<EditedGroup> = Vec::new();
    let mut by_columns: BTreeMap<&[usize], usize> = BTreeMap::new();
    for edit in edits {
        let new_row = edit.row.positions().1 - 1;
        order.push(new_row);
        let index = *by_columns.entry(&edit.columns).or_insert_with(|| {
            groups.push(EditedGroup {
                columns: edit.columns.clone(),
                rows: Vec::new(),
            });
            groups.len() - 1
        });
        groups[index].rows.push(new_row);
    }
    (order, groups)
}

/// One edited-column group: columns sharing one changed-row set.
struct ColumnGroup {
    /// The member columns, zero-based new-side and ascending.
    columns: Vec<usize>,
    /// The shared changed rows, one-based new-side as the model's
    /// `ColumnEdit` states them.
    rows: Vec<usize>,
}

/// The edited-column grouping the sidebar's sub-entries and the column view
/// both read, so their counts cannot disagree: the cover's value edits
/// ordered by new-side position, and columns with identical changed-row
/// sets collapsed into one group each — the summary's grouped `col_edit()`
/// line. Only multi-column groups are kept, a singleton being the column
/// itself, and groups are ordered by where their first column occurs.
fn column_grouping(session: &Session) -> Vec<ColumnGroup> {
    let diff = &session.diff;
    let mut edits: Vec<&crate::ColumnEdit> = diff
        .summary
        .columns
        .iter()
        .filter(|edit| edit.changes > 0)
        .collect();
    edits.sort_by_key(|edit| edit.column.positions().1);
    let mut groups: Vec<ColumnGroup> = Vec::new();
    let mut by_rows: BTreeMap<&[usize], usize> = BTreeMap::new();
    for edit in edits {
        let index = *by_rows.entry(&edit.rows).or_insert_with(|| {
            groups.push(ColumnGroup {
                columns: Vec::new(),
                rows: edit.rows.clone(),
            });
            groups.len() - 1
        });
        groups[index].columns.push(edit.column.positions().1 - 1);
    }
    groups
        .into_iter()
        .filter(|group| group.columns.len() > 1)
        .collect()
}

/// The sidebar's "columns" sub-entries: one per multi-column group, titled
/// by the member columns' names and counted in the shared changed rows.
/// Cheap — no values are looked up, the grouping being a pure fact of the
/// summary.
pub fn edited_column_groups(session: &Session) -> ColumnGroupsDto {
    ColumnGroupsDto {
        groups: column_grouping(session)
            .into_iter()
            .map(|group| ColumnGroupSummaryDto {
                columns: group
                    .columns
                    .iter()
                    .map(|&column| session.diff.schemas.new[column].name.clone())
                    .collect(),
                rows: group.rows.len(),
            })
            .collect(),
    }
}

/// The sidebar's "rows edited" sub-entries: one per group, titled by the
/// shared changed columns' names and counted in rows. Cheap — no values
/// are looked up, the grouping being a pure fact of the summary.
pub fn edited_groups(session: &Session) -> EditedGroupsDto {
    let (_, groups) = edited_grouping(session);
    EditedGroupsDto {
        groups: groups
            .into_iter()
            .map(|group| EditedGroupSummaryDto {
                columns: group
                    .columns
                    .iter()
                    .map(|&column| session.diff.schemas.new[column - 1].name.clone())
                    .collect(),
                rows: group.rows.len(),
            })
            .collect(),
    }
}

pub fn row_view_section(
    session: &Session,
    kind: &str,
    all_columns: bool,
    group: Option<usize>,
    side: Option<Side>,
    page: usize,
    page_size: usize,
) -> RowViewDto {
    let diff = &session.diff;
    let cells = &session.cells;
    let matched = &session.matched;

    match kind {
        "edited" => {
            // The cover's row edits only: a row whose changes are all covered
            // by a `col_edit()` is the column view's story, and each event is
            // shown in exactly one place.
            let (order, groups) = edited_grouping(session);
            // The sidebar's sub-entries select one group by its index in the
            // shared grouping; the parent entry shows every edited row.
            let rows: &[usize] = match group {
                Some(index) => groups.get(index).map_or(&[], |group| &group.rows),
                None => &order,
            };
            let columns: Vec<(usize, String)> = if all_columns {
                identities(diff)
                    .into_iter()
                    .map(|pair| (pair.new, diff.schemas.new[pair.new].name.clone()))
                    .collect()
            } else if let Some(index) = group {
                groups
                    .get(index)
                    .map(|group| {
                        group
                            .columns
                            .iter()
                            .map(|&column| (column - 1, diff.schemas.new[column - 1].name.clone()))
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                section_columns(session, &rows.iter().copied().collect(), false)
            };
            // New-side column position to its identity pair, for the old line.
            let by_new: BTreeMap<usize, Pair> = identities(diff)
                .into_iter()
                .map(|pair| (pair.new, pair))
                .collect();

            // The table is the edited rows' lines, paginated by line so the
            // windowed frontend sees one flat list. Without a side the lines
            // are stacked old/new pairs, two per row; with one, each row
            // contributes its single old or new line. Values are looked up
            // only for the page's lines.
            let total = if side.is_some() {
                rows.len()
            } else {
                rows.len() * 2
            };
            let items = (page * page_size).min(total)..(page * page_size + page_size).min(total);
            let items = items
                .map(|line| {
                    let new_row = rows[if side.is_some() { line } else { line / 2 }];
                    let old_row = matched[&new_row];
                    let key = key_values(session, Side::New, new_row);
                    let changed: Vec<bool> = columns
                        .iter()
                        .map(|&(col, _)| cells.contains_key(&(new_row, col)))
                        .collect();
                    let show_old = match side {
                        Some(Side::Old) => true,
                        Some(Side::New) => false,
                        None => line % 2 == 0,
                    };
                    // A single-side line still carries the hidden side's
                    // values, so a changed cell's tooltip can say old → new.
                    let alt = |yes: bool| {
                        yes.then(|| {
                            columns
                                .iter()
                                .map(|&(col, _)| {
                                    if show_old {
                                        value_at(session, Side::New, new_row, by_new[&col].new)
                                    } else {
                                        value_at(session, Side::Old, old_row, by_new[&col].old)
                                    }
                                })
                                .collect()
                        })
                    };
                    if show_old {
                        RowLineDto {
                            label: "old".to_owned(),
                            key,
                            values: columns
                                .iter()
                                .map(|&(col, _)| {
                                    value_at(session, Side::Old, old_row, by_new[&col].old)
                                })
                                .collect(),
                            changed,
                            alt: alt(side.is_some()),
                        }
                    } else {
                        RowLineDto {
                            label: "new".to_owned(),
                            key,
                            values: columns
                                .iter()
                                .map(|&(col, _)| {
                                    value_at(session, Side::New, new_row, by_new[&col].new)
                                })
                                .collect(),
                            changed,
                            alt: alt(side.is_some()),
                        }
                    }
                })
                .collect();
            RowViewDto {
                columns: columns.into_iter().map(|(_, name)| name).collect(),
                rows: Some(dto::page(items, total, page, page_size)),
                groups: None,
            }
        }
        "added" | "dropped" => {
            let (side, positions, schemas) = if kind == "added" {
                (Side::New, &diff.rows.added, &diff.schemas.new)
            } else {
                (Side::Old, &diff.rows.dropped, &diff.schemas.old)
            };
            // The key columns are frozen at the left edge of every row;
            // leaving them out of the values keeps them from showing twice.
            let key: BTreeSet<usize> = key_positions(diff, side).into_iter().collect();
            let shown: Vec<usize> = (0..schemas.len()).filter(|c| !key.contains(c)).collect();
            let total = positions.len();
            let items = positions
                .iter()
                .skip(page * page_size)
                .take(page_size)
                .map(|&position| {
                    let row = position - 1;
                    RowLineDto {
                        label: kind.to_owned(),
                        key: key_values(session, side, row),
                        values: shown
                            .iter()
                            .map(|&column| value_at(session, side, row, column))
                            .collect(),
                        changed: vec![false; shown.len()],
                        alt: None,
                    }
                })
                .collect();
            RowViewDto {
                columns: shown
                    .iter()
                    .map(|&column| schemas[column].name.clone())
                    .collect(),
                rows: Some(dto::page(items, total, page, page_size)),
                groups: None,
            }
        }
        "moved" => {
            let total = diff.order.rows.len();
            let items = diff
                .order
                .rows
                .iter()
                .skip(page * page_size)
                .take(page_size)
                .map(|coordinate| {
                    let (old, new) = coordinate.positions();
                    let position = |pos: usize| ValueDto {
                        kind: "int64".to_owned(),
                        text: pos.to_string(),
                    };
                    RowLineDto {
                        label: "moved".to_owned(),
                        key: key_values(session, Side::New, new - 1),
                        values: vec![position(old), position(new)],
                        changed: vec![false, false],
                        alt: None,
                    }
                })
                .collect();
            RowViewDto {
                columns: vec!["old position".to_owned(), "new position".to_owned()],
                rows: Some(dto::page(items, total, page, page_size)),
                groups: None,
            }
        }
        "fanout" => {
            let pairs = identities(diff);
            let by_new: BTreeMap<usize, Pair> =
                pairs.into_iter().map(|pair| (pair.new, pair)).collect();
            let columns: Vec<String> = by_new
                .values()
                .map(|pair| diff.schemas.new[pair.new].name.clone())
                .collect();

            let total = diff.rows.fanout.len();
            let groups = diff
                .rows
                .fanout
                .iter()
                .skip(page * page_size)
                .take(page_size)
                .map(|event| {
                    let changed: BTreeSet<(usize, usize)> = event
                        .cells
                        .iter()
                        .map(|cell| {
                            let (_, new) = cell.positions();
                            (new[0] as usize - 1, new[1] as usize - 1)
                        })
                        .collect();
                    let old_row = event.old - 1;
                    let mut lines = Vec::new();
                    lines.push(RowLineDto {
                        label: "old".to_owned(),
                        key: key_values(session, Side::Old, old_row),
                        values: by_new
                            .values()
                            .map(|pair| value_at(session, Side::Old, old_row, pair.old))
                            .collect(),
                        changed: vec![false; by_new.len()],
                        alt: None,
                    });
                    for (index, &new_position) in event.new.iter().enumerate() {
                        let new_row = new_position - 1;
                        lines.push(RowLineDto {
                            label: format!("new {}", index + 1),
                            key: key_values(session, Side::New, new_row),
                            values: by_new
                                .values()
                                .map(|pair| value_at(session, Side::New, new_row, pair.new))
                                .collect(),
                            changed: by_new
                                .keys()
                                .map(|&col| changed.contains(&(new_row, col)))
                                .collect(),
                            alt: None,
                        });
                    }
                    FanoutGroupDto {
                        old_row: event.old as u32,
                        new_rows: event.new.iter().map(|&row| row as u32).collect(),
                        lines,
                    }
                })
                .collect();
            RowViewDto {
                columns,
                rows: None,
                groups: Some(dto::page(groups, total, page, page_size)),
            }
        }
        _ => panic!("unknown row view section {kind:?}"),
    }
}

/// Where one Procrustes-view column's values come from, zero-based.
#[derive(Clone, Copy)]
enum AlignedSource {
    Pair(usize, usize),
    Old(usize),
    New(usize),
}

/// One line of the Procrustes view before its values are looked up: the
/// alignment's rows with each fanout expanded into its old row and its new
/// rows, so the view pages by line. Positions are zero-based.
#[derive(Clone, Copy)]
enum AlignedLine {
    Matched { old: usize, new: usize, moved: bool },
    Dropped { old: usize },
    Added { new: usize },
    FanoutOld { old: usize },
    FanoutNew { old: usize, new: usize },
}

/// The Procrustes view: both files in the old file's order, every row and
/// column paired by the identities the diff holds, so a cell's two values
/// sit at its original coordinates. Key columns are frozen at the left edge
/// rather than repeated among the values.
pub fn procrustes_view(session: &Session, page: usize, page_size: usize) -> ProcrustesViewDto {
    let diff = &session.diff;
    let key: BTreeSet<(usize, usize)> = diff
        .key
        .columns
        .iter()
        .map(|column| column.positions())
        .collect();
    let bases: BTreeMap<(usize, usize), &str> = diff
        .columns
        .identities
        .iter()
        .map(|identity| (identity.column.positions(), identity.basis.name()))
        .collect();

    let mut sources = Vec::new();
    let mut columns = Vec::new();
    for column in &session.alignment.columns {
        match *column {
            AlignedColumn::Identified { ref column, moved } => {
                let (old, new) = column.positions();
                if key.contains(&(old, new)) {
                    continue;
                }
                let old_name = &diff.schemas.old[old - 1].name;
                let new_name = &diff.schemas.new[new - 1].name;
                let renamed = old_name != new_name;
                sources.push(AlignedSource::Pair(old - 1, new - 1));
                columns.push(ProcrustesColumnDto {
                    name: new_name.clone(),
                    old_name: renamed.then(|| old_name.clone()),
                    status: "identity".to_owned(),
                    old_pos: Some(old as u32),
                    new_pos: Some(new as u32),
                    moved,
                    basis: renamed.then(|| bases[&(old, new)].to_owned()),
                });
            }
            AlignedColumn::Dropped { old } => {
                sources.push(AlignedSource::Old(old - 1));
                columns.push(ProcrustesColumnDto {
                    name: diff.schemas.old[old - 1].name.clone(),
                    old_name: None,
                    status: "dropped".to_owned(),
                    old_pos: Some(old as u32),
                    new_pos: None,
                    moved: false,
                    basis: None,
                });
            }
            AlignedColumn::Added { new } => {
                sources.push(AlignedSource::New(new - 1));
                columns.push(ProcrustesColumnDto {
                    name: diff.schemas.new[new - 1].name.clone(),
                    old_name: None,
                    status: "added".to_owned(),
                    old_pos: None,
                    new_pos: Some(new as u32),
                    moved: false,
                    basis: None,
                });
            }
        }
    }

    // A regenerated diff's row matching is the thing the tool has declared
    // untrustworthy, so only the column alignment is shown.
    let rows_withheld = diff.regeneration.is_some();
    let lines: Vec<AlignedLine> = if rows_withheld {
        Vec::new()
    } else {
        session
            .alignment
            .rows
            .iter()
            .flat_map(|row| -> Vec<AlignedLine> {
                match row {
                    AlignedRow::Matched { row, moved } => {
                        let (old, new) = row.positions();
                        vec![AlignedLine::Matched {
                            old: old - 1,
                            new: new - 1,
                            moved: *moved,
                        }]
                    }
                    AlignedRow::Dropped { old } => vec![AlignedLine::Dropped { old: old - 1 }],
                    AlignedRow::Added { new } => vec![AlignedLine::Added { new: new - 1 }],
                    AlignedRow::Fanout { old, new } => {
                        std::iter::once(AlignedLine::FanoutOld { old: old - 1 })
                            .chain(new.iter().map(|&new| AlignedLine::FanoutNew {
                                old: old - 1,
                                new: new - 1,
                            }))
                            .collect()
                    }
                }
            })
            .collect()
    };

    let total = lines.len();
    let start = (page * page_size).min(total);
    let end = (page * page_size + page_size).min(total);
    let items = lines[start..end]
        .iter()
        .map(|&line| {
            let (status, old_row, new_row, moved) = match line {
                AlignedLine::Matched { old, new, moved } => {
                    ("matched", Some(old), Some(new), moved)
                }
                AlignedLine::Dropped { old } => ("dropped", Some(old), None, false),
                AlignedLine::Added { new } => ("added", None, Some(new), false),
                AlignedLine::FanoutOld { old } => ("fanout", Some(old), None, false),
                AlignedLine::FanoutNew { new, .. } => ("fanout-new", None, Some(new), false),
            };
            // A fanout's changed cells live in its event rather than in
            // `Diff::cells`, as new-side coordinates.
            let fanout_changed: BTreeSet<(usize, usize)> = match line {
                AlignedLine::FanoutNew { old, .. } => diff
                    .rows
                    .fanout
                    .iter()
                    .find(|event| event.old == old + 1)
                    .map(|event| {
                        event
                            .cells
                            .iter()
                            .map(|cell| {
                                let (_, new) = cell.positions();
                                (new[0] as usize - 1, new[1] as usize - 1)
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                _ => BTreeSet::new(),
            };
            let changed = |new_row: usize, new_col: usize| match line {
                AlignedLine::Matched { .. } => session.cells.contains_key(&(new_row, new_col)),
                AlignedLine::FanoutNew { .. } => fanout_changed.contains(&(new_row, new_col)),
                _ => false,
            };
            let key = match new_row {
                Some(row) => key_values(session, Side::New, row),
                None => key_values(session, Side::Old, old_row.expect("a line has a side")),
            };
            ProcrustesRowDto {
                status: status.to_owned(),
                old_pos: old_row.map(|row| row as u32 + 1),
                new_pos: new_row.map(|row| row as u32 + 1),
                moved,
                key,
                cells: sources
                    .iter()
                    .map(|&source| match source {
                        AlignedSource::Pair(old_col, new_col) => ColumnCellDto {
                            old: old_row.map(|row| value_at(session, Side::Old, row, old_col)),
                            new: new_row.map(|row| value_at(session, Side::New, row, new_col)),
                            changed: new_row.is_some_and(|row| changed(row, new_col)),
                        },
                        AlignedSource::Old(old_col) => ColumnCellDto {
                            old: old_row.map(|row| value_at(session, Side::Old, row, old_col)),
                            new: None,
                            changed: false,
                        },
                        AlignedSource::New(new_col) => ColumnCellDto {
                            old: None,
                            new: new_row.map(|row| value_at(session, Side::New, row, new_col)),
                            changed: false,
                        },
                    })
                    .collect(),
            }
        })
        .collect();

    ProcrustesViewDto {
        columns,
        rows: dto::page(items, total, page, page_size),
        rows_withheld,
    }
}

/// Each row's status on one side and its counterparts' one-based positions
/// on the other, indexed by zero-based position, read from the alignment: a
/// matched row is `matched` or `moved` (membership in `Diff::order.rows`)
/// with its one partner, a fanout's old row is `fanout` with each of its new
/// rows and each new row `fanout` with the old one, and a row with no
/// counterpart is `dropped` (old) or `added` (new) with none.
fn side_links(session: &Session, side: Side) -> Vec<Option<(&'static str, Vec<usize>)>> {
    let rows = match side {
        Side::Old => session.old.num_rows(),
        Side::New => session.new.num_rows(),
    };
    let mut links = vec![None; rows];
    let mut set =
        |position: usize, status, partners| links[position - 1] = Some((status, partners));
    for row in &session.alignment.rows {
        match (row, side) {
            (AlignedRow::Matched { row, moved }, _) => {
                let (old, new) = row.positions();
                let status = if *moved { "moved" } else { "matched" };
                match side {
                    Side::Old => set(old, status, vec![new]),
                    Side::New => set(new, status, vec![old]),
                }
            }
            (AlignedRow::Dropped { old }, Side::Old) => set(*old, "dropped", Vec::new()),
            (AlignedRow::Added { new }, Side::New) => set(*new, "added", Vec::new()),
            (AlignedRow::Fanout { old, new }, Side::Old) => set(*old, "fanout", new.clone()),
            (AlignedRow::Fanout { old, new }, Side::New) => {
                for &new in new {
                    set(new, "fanout", vec![*old]);
                }
            }
            (AlignedRow::Dropped { .. } | AlignedRow::Added { .. }, _) => {}
        }
    }
    links
}

/// Each row's status on one side, indexed by zero-based position: the
/// statuses of [`side_links`] without the partners.
fn side_statuses(session: &Session, side: Side) -> Vec<Option<&'static str>> {
    side_links(session, side)
        .into_iter()
        .map(|link| link.map(|(status, _)| status))
        .collect()
}

/// One file exactly as written, for one pane of the side-by-side view: its
/// own columns in its own order and a page of its rows in file order, the
/// values untouched. Nothing the diff inferred reaches the values; the only
/// interpretation is each row's status, which the pane shows beside the row
/// number, and a regenerated diff withholds even that.
pub fn side_by_side(session: &Session, side: Side, page: usize, page_size: usize) -> SideBySideDto {
    let (schemas, rows) = match side {
        Side::Old => (&session.diff.schemas.old, session.old.num_rows()),
        Side::New => (&session.diff.schemas.new, session.new.num_rows()),
    };
    let statuses_withheld = session.diff.regeneration.is_some();
    let statuses = if statuses_withheld {
        vec![None; rows]
    } else {
        side_statuses(session, side)
    };
    let start = (page * page_size).min(rows);
    let end = (page * page_size + page_size).min(rows);
    let items = (start..end)
        .map(|row| SideRowDto {
            pos: row as u32 + 1,
            status: statuses[row].map(str::to_owned),
            values: (0..schemas.len())
                .map(|column| value_at(session, side, row, column))
                .collect(),
        })
        .collect();
    SideBySideDto {
        side: match side {
            Side::Old => "old",
            Side::New => "new",
        }
        .to_owned(),
        columns: schemas
            .iter()
            .map(|column| SideColumnDto {
                name: column.name.clone(),
                source_type: column.source_type.clone(),
            })
            .collect(),
        rows: dto::page(items, rows, page, page_size),
        statuses_withheld,
    }
}

/// A window of the row mapping: the old and new rows at the zero-based
/// positions `from..to`, each with its key, its status and its counterparts'
/// positions on the other side. The two axes share one vertical scale, so the
/// window is clamped to the taller file and each side lists only the rows it
/// has there. Everything comes from the alignment, so `moved` is exactly
/// membership in `Diff::order.rows` — a row that only shifted around the
/// moves, additions and drops is `matched`, whatever its two positions. A
/// regenerated diff withholds statuses and links but keeps both axes.
pub fn row_mapping(session: &Session, from: usize, to: usize) -> RowMappingDto {
    let old_rows = session.old.num_rows();
    let new_rows = session.new.num_rows();
    let to = to.min(old_rows.max(new_rows));
    let from = from.min(to);
    let links_withheld = session.diff.regeneration.is_some();
    let axis = |side: Side, rows: usize| -> Vec<RowMappingRowDto> {
        let links = if links_withheld {
            vec![None; rows]
        } else {
            side_links(session, side)
        };
        (from..to.min(rows))
            .map(|row| {
                let (status, partners) = match &links[row] {
                    Some((status, partners)) => (Some((*status).to_owned()), partners.clone()),
                    None => (None, Vec::new()),
                };
                RowMappingRowDto {
                    pos: row as u32 + 1,
                    key: key_values(session, side, row),
                    status,
                    partners: partners.iter().map(|&p| p as u32).collect(),
                }
            })
            .collect()
    };
    RowMappingDto {
        from,
        to,
        old_rows,
        new_rows,
        old: axis(Side::Old, old_rows),
        new: axis(Side::New, new_rows),
        links_withheld,
    }
}
