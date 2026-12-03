use std::path::Path;

use data_diff::ui::commands;
use data_diff::ui::session::Session;
use data_diff::{DiffOptions, Side, diff_tables};
use test_support::table;

/// A session over in-memory tables; the paths are display strings here,
/// nothing reading them in the command layer.
fn session(old: arrow_array::RecordBatch, new: arrow_array::RecordBatch, key: &str) -> Session {
    let diff = diff_tables(
        &old,
        &new,
        &DiffOptions {
            key: vec![key.to_owned()],
            ..DiffOptions::default()
        },
    )
    .unwrap();
    Session::new(
        Path::new("old.parquet"),
        Path::new("new.parquet"),
        vec![key.to_owned()],
        Vec::new(),
        old,
        new,
        diff,
    )
}

/// One fixture exercising every panel at once: edits in two columns, a
/// rename, a drop, an add, an added row, a dropped row.
fn fixture() -> Session {
    let old = table! {
        "id" => [1, 2, 3, 4, 6],
        "price" => [9, 14, 20, 7, 1],
        "name" => ["a", "b", "c", "d", "x"],
        "qty" => [1, 2, 3, 4, 5],
    };
    let new = table! {
        "id" => [1, 2, 3, 4, 5],
        "price" => [9, 16, 21, 8, 2],
        "label" => ["a", "b", "c", "d", "w"],
        "sku" => ["x", "y", "z", "w", "v"],
    };
    session(old, new, "id")
}

#[test]
fn schema_panel_marks_keys_renames_types_and_events() {
    let session = fixture();

    let changed = commands::schema_panel(&session, true);
    insta::assert_json_snapshot!(changed);

    let all = commands::schema_panel(&session, false);
    // The toggle fills in the unchanged identities: id joins the changed rows.
    assert!(all.len() > changed.len());
    assert!(
        all.iter()
            .any(|row| row.old_name.as_deref() == Some("id") && row.key)
    );
}

#[test]
fn cells_page_paginates_in_key_order() {
    let session = fixture();

    let first = commands::cells_page(&session, "key", false, 0, 2);
    insta::assert_json_snapshot!(first);
    assert_eq!(first.items.len(), 2);
    assert!(first.total > 2);

    let rest = commands::cells_page(&session, "key", false, 1, 2);
    assert_eq!(first.page, 0);
    assert_eq!(rest.page, 1);
    assert_ne!(first.items, rest.items);

    // Column order groups by column, then row.
    let by_column = commands::cells_page(&session, "column", false, 0, 50);
    let columns: Vec<&str> = by_column
        .items
        .iter()
        .map(|item| item.column.as_str())
        .collect();
    let mut sorted = columns.clone();
    sorted.sort_unstable();
    assert_eq!(columns, sorted);
}

/// The fixture has one added row (id 5) and one dropped row (id 6). With
/// the flag off the cell view is exactly the changed cells; with it on,
/// each such row contributes one line per non-key column on its own side,
/// the other side absent.
#[test]
fn cells_page_joins_added_and_dropped_rows_on_request() {
    let session = fixture();

    let changed_only = commands::cells_page(&session, "key", false, 0, 50);
    let joined = commands::cells_page(&session, "key", true, 0, 50);

    // Three non-key columns a side: price/label/sku for the added row,
    // price/name/qty for the dropped one.
    assert_eq!(joined.total, changed_only.total + 6);

    let added: Vec<_> = joined
        .items
        .iter()
        .filter(|item| item.old.is_none())
        .collect();
    assert_eq!(added.len(), 3);
    assert!(
        added
            .iter()
            .all(|item| item.key[0].text == "5" && item.new.is_some() && item.delta.is_none())
    );

    let dropped: Vec<_> = joined
        .items
        .iter()
        .filter(|item| item.new.is_none())
        .collect();
    assert_eq!(dropped.len(), 3);
    assert!(
        dropped
            .iter()
            .all(|item| item.key[0].text == "6" && item.old.is_some() && item.delta.is_none())
    );

    // The changed lines keep both sides and interleave in key order: the
    // added row's lines follow id 4's edits, the dropped row's close out.
    let keys: Vec<&str> = joined
        .items
        .iter()
        .map(|item| item.key[0].text.as_str())
        .collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted);

    // Column sort groups the one-sided lines under their column names too.
    let by_column = commands::cells_page(&session, "column", true, 0, 50);
    let columns: Vec<&str> = by_column
        .items
        .iter()
        .map(|item| item.column.as_str())
        .collect();
    let mut sorted = columns.clone();
    sorted.sort_unstable();
    assert_eq!(columns, sorted);

    // Repeated runs are byte-identical.
    assert_eq!(
        serde_json::to_string(&joined).unwrap(),
        serde_json::to_string(&commands::cells_page(&session, "key", true, 0, 50)).unwrap()
    );
}

#[test]
fn cells_sort_keys_numerically_not_textually() {
    // Twenty rows each with one edit; the key sort must read the keys as
    // numbers — 1, 2, …, 20 — not as text, which would give 1, 10, 11, ….
    let old = table! {
        "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        "v" => [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    };
    let new = table! {
        "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        "v" => [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    };
    let session = session(old, new, "id");

    let page = commands::cells_page(&session, "key", false, 0, 50);
    let keys: Vec<&str> = page
        .items
        .iter()
        .map(|item| item.key[0].text.as_str())
        .collect();
    assert_eq!(
        keys,
        [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
            "17", "18", "19", "20"
        ]
    );
}

#[test]
fn column_view_aligns_edits_and_joins_context() {
    let session = fixture();

    let view = commands::column_view(&session, false, false, false, None, 0, 50);
    insta::assert_json_snapshot!(view);
    // Every edited column is a pair; changed rows only.
    assert!(view.columns.iter().all(|column| column.span == "pair"));
    assert!(
        view.rows
            .items
            .iter()
            .any(|row| row.cells.iter().any(|cell| cell.changed))
    );

    let everything = commands::column_view(&session, true, true, true, None, 0, 50);
    // Unchanged identities and the added/dropped columns join as singles —
    // except the key, which is already frozen at the left edge of every row.
    assert!(
        everything
            .columns
            .iter()
            .any(|column| column.span == "single")
    );
    assert!(everything.columns.iter().all(|column| column.name != "id"));
    assert!(everything.rows.total > view.rows.total);
}

#[test]
fn edited_columns_group_by_changed_row_set() {
    // "a" and "b" change in exactly the same rows, "c" in a row of its own,
    // and hints force the column description the optimizer would not choose
    // for so small a rectangle.
    let old = table! {
        "id" => [1, 2, 3, 4, 5],
        "a" => [10, 20, 30, 40, 50],
        "b" => [60, 70, 80, 90, 100],
        "c" => [110, 120, 130, 140, 150],
    };
    let new = table! {
        "id" => [1, 2, 3, 4, 5],
        "a" => [11, 22, 30, 40, 50],
        "b" => [61, 72, 80, 90, 100],
        "c" => [110, 120, 131, 140, 150],
    };
    let hints = vec![
        "col_edit(a)".to_owned(),
        "col_edit(b)".to_owned(),
        "col_edit(c)".to_owned(),
    ];
    let diff = diff_tables(
        &old,
        &new,
        &DiffOptions {
            key: vec!["id".to_owned()],
            hints: hints.clone(),
            ..DiffOptions::default()
        },
    )
    .unwrap();
    let session = Session::new(
        Path::new("old.parquet"),
        Path::new("new.parquet"),
        vec!["id".to_owned()],
        hints,
        old,
        new,
        diff,
    );

    // One multi-column sub-entry, titled by the members and counted in the
    // shared rows; "c" is a singleton and stays with the parent entry.
    let groups = commands::edited_column_groups(&session).groups;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].columns, ["a", "b"]);
    assert_eq!(groups[0].rows, 2);

    // The parent entry shows every edited column; the sub-entry narrows to
    // the group's columns and rows.
    let all = commands::column_view(&session, false, false, false, None, 0, 50);
    assert_eq!(
        all.columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
    assert_eq!(all.rows.total, 3);
    let one = commands::column_view(&session, false, false, false, Some(0), 0, 50);
    assert_eq!(
        one.columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(one.rows.total, 2);

    // An unknown group index is empty rather than an error.
    let none = commands::column_view(&session, false, false, false, Some(9), 0, 50);
    assert!(none.columns.is_empty());
    assert_eq!(none.rows.total, 0);
}

#[test]
fn row_view_sections_read_their_rows() {
    let session = fixture();

    let edited = commands::row_view_section(&session, "edited", false, None, None, 0, 50);
    insta::assert_json_snapshot!(edited);
    // The fixture's changed cells are all in `price`, which the summary
    // covers as a column edit — so the row view's edited section is empty,
    // each event shown in exactly one place.
    assert_eq!(edited.rows.unwrap().total, 0);

    let added = commands::row_view_section(&session, "added", false, None, None, 0, 50);
    assert_eq!(added.rows.unwrap().total, 1);
    // The key is frozen at the left edge, not repeated among the values.
    assert!(added.columns.iter().all(|column| column != "id"));
    let dropped = commands::row_view_section(&session, "dropped", false, None, None, 0, 50);
    assert_eq!(dropped.rows.unwrap().total, 1);
    assert!(dropped.columns.iter().all(|column| column != "id"));

    let moved = commands::row_view_section(&session, "moved", false, None, None, 0, 50);
    assert_eq!(moved.rows.unwrap().total, 0);
}

#[test]
fn edited_rows_group_by_changed_column_set() {
    // Twenty rows, so that naming a changed row is cheap and the cover
    // describes the rectangle by its rows rather than its columns.
    let old = table! {
        "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        "a" => [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200],
        "b" => [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200],
        "c" => [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200],
    };
    let new = table! {
        "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        "a" => [11, 21, 31, 40, 50, 61, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200],
        "b" => [11, 21, 31, 40, 50, 61, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200],
        "c" => [10, 20, 30, 40, 51, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200],
    };
    let session = session(old, new, "id");

    // A rectangle over "a" and "b", a singleton changed in "c" interrupting
    // it, then one more rectangle row: two sidebar sub-entries, one per
    // distinct column set.
    let groups = commands::edited_groups(&session).groups;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].columns, ["a", "b"]);
    assert_eq!(groups[0].rows, 4);
    assert_eq!(groups[1].columns, ["c"]);
    assert_eq!(groups[1].rows, 1);

    // The parent entry: every edited row as old/new line pairs over the
    // section's changed columns, paginated by line.
    let all = commands::row_view_section(&session, "edited", false, None, None, 0, 50);
    assert_eq!(all.columns, ["a", "b", "c"]);
    let lines = all.rows.unwrap();
    assert_eq!(lines.total, 10);
    assert_eq!(lines.items.len(), 10);
    assert_eq!(lines.items[0].label, "old");
    assert_eq!(lines.items[1].label, "new");
    let page = commands::row_view_section(&session, "edited", false, None, None, 1, 4);
    let page = page.rows.unwrap();
    assert_eq!(page.total, 10);
    assert_eq!(page.items.len(), 4);

    // A sub-entry: one group's rows, the column set narrowing to the
    // group's changed columns.
    let one = commands::row_view_section(&session, "edited", false, Some(1), None, 0, 50);
    assert_eq!(one.columns, ["c"]);
    let lines = one.rows.unwrap();
    assert_eq!(lines.total, 2);
    assert_eq!(lines.items[0].key[0].text, "5");

    // The all-columns toggle fills in every identity instead.
    let wide = commands::row_view_section(&session, "edited", true, Some(1), None, 0, 50);
    assert_eq!(wide.columns, ["id", "a", "b", "c"]);

    // The side toggle: one line per edited row, on the requested side only.
    let old_only = commands::row_view_section(
        &session,
        "edited",
        false,
        None,
        Some(data_diff::Side::Old),
        0,
        50,
    );
    let lines = old_only.rows.unwrap();
    assert_eq!(lines.total, 5);
    assert!(lines.items.iter().all(|line| line.label == "old"));
    assert_eq!(lines.items[0].values[0].text, "10");
    // The hidden side rides along, so a changed cell's tooltip can say
    // old → new without a second fetch.
    assert_eq!(lines.items[0].alt.as_ref().unwrap()[0].text, "11");
    let new_only = commands::row_view_section(
        &session,
        "edited",
        false,
        None,
        Some(data_diff::Side::New),
        0,
        50,
    );
    let lines = new_only.rows.unwrap();
    assert_eq!(lines.total, 5);
    assert!(lines.items.iter().all(|line| line.label == "new"));
    assert_eq!(lines.items[0].values[0].text, "11");
    assert_eq!(lines.items[0].alt.as_ref().unwrap()[0].text, "10");
}

#[test]
fn fanout_groups_expand_to_aligned_lines() {
    let old = table! {
        "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        "qty" => [0, 0, 0, 10, 0, 0, 0, 0, 0, 0],
    };
    let new = table! {
        "id" => [1, 2, 3, 4, 4, 5, 6, 7, 8, 9, 10],
        "qty" => [0, 0, 0, 10, 4, 0, 0, 0, 0, 0, 0],
    };
    let session = session(old, new, "id");

    let view = commands::row_view_section(&session, "fanout", false, None, None, 0, 50);
    let groups = view.groups.unwrap();
    assert_eq!(groups.total, 1);
    let group = &groups.items[0];
    insta::assert_json_snapshot!(group);
    // The old row on top, each new row below, the changed cell flagged.
    assert_eq!(group.lines.len(), 3);
    assert!(group.lines[2].changed.iter().any(|&changed| changed));
}

#[test]
fn repeated_commands_are_byte_identical() {
    let session = fixture();
    // The summary carries the text output; this one opens with problem lines.
    let problems = problem_session();
    // A reorder, for the row mapping's moved and shifted lines.
    let order = demo("order-edit");
    let run = || {
        serde_json::to_string(&commands::session_summary(&session)).unwrap()
            + &serde_json::to_string(&commands::session_summary(&problems)).unwrap()
            + &serde_json::to_string(&commands::cells_page(&session, "key", false, 0, 10)).unwrap()
            + &serde_json::to_string(&commands::column_view(
                &session, true, true, true, None, 0, 10,
            ))
            .unwrap()
            + &serde_json::to_string(&commands::row_view_section(
                &session, "edited", true, None, None, 0, 10,
            ))
            .unwrap()
            + &serde_json::to_string(&commands::edited_groups(&session)).unwrap()
            + &serde_json::to_string(&commands::edited_column_groups(&session)).unwrap()
            + &serde_json::to_string(&commands::procrustes_view(&session, 0, 10)).unwrap()
            + &serde_json::to_string(&commands::side_by_side(&session, Side::Old, 0, 10)).unwrap()
            + &serde_json::to_string(&commands::side_by_side(&session, Side::New, 0, 10)).unwrap()
            + &serde_json::to_string(&commands::row_mapping(&session, 0, 10)).unwrap()
            + &serde_json::to_string(&commands::row_mapping(&order, 2, 6)).unwrap()
    };
    assert_eq!(run(), run());
}

#[test]
fn procrustes_view_lays_both_files_out_in_old_order() {
    // Rows: c moves to the top, d is dropped, x is added; one value edit.
    // Columns: name is renamed full_name, city moves, email is added.
    let old = table! {
        "id" => ["a", "b", "c", "d"],
        "name" => ["ann", "bob", "cy", "di"],
        "score" => [1, 2, 3, 4],
        "city" => ["oslo", "rome", "kyiv", "lima"],
    };
    let new = table! {
        "id" => ["c", "a", "b", "x"],
        "city" => ["kyiv", "oslo", "rome", "pune"],
        "full_name" => ["cy", "ann", "bob", "xu"],
        "score" => [3, 1, 20, 9],
        "email" => ["c@", "a@", "b@", "x@"],
    };
    let session = session(old, new, "id");
    let summary = commands::session_summary(&session);
    assert_eq!((summary.moved_rows, summary.moved_columns), (1, 1));

    let view = commands::procrustes_view(&session, 0, 50);
    insta::assert_json_snapshot!(view);

    // Old order, key frozen out of the values; the addition goes last.
    let names: Vec<&str> = view.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["full_name", "score", "city", "email"]);
    assert_eq!(view.columns[0].old_name.as_deref(), Some("name"));
    assert!(view.columns[2].moved);
    let rows: Vec<(&str, Option<u32>, Option<u32>, bool)> = view
        .rows
        .items
        .iter()
        .map(|r| (r.status.as_str(), r.old_pos, r.new_pos, r.moved))
        .collect();
    assert_eq!(
        rows,
        [
            ("matched", Some(1), Some(2), false),
            ("matched", Some(2), Some(3), false),
            ("matched", Some(3), Some(1), true),
            ("dropped", Some(4), None, false),
            ("added", None, Some(4), false),
        ]
    );
    // b's score is the one edit, and it sits at b's old coordinates.
    let b = &view.rows.items[1];
    assert!(b.cells[1].changed);
    assert_eq!(b.cells[1].old.as_ref().unwrap().text, "2");
    assert_eq!(b.cells[1].new.as_ref().unwrap().text, "20");
    assert_eq!(
        view.rows
            .items
            .iter()
            .flat_map(|r| &r.cells)
            .filter(|c| c.changed)
            .count(),
        1
    );

    // Paging is by line.
    let second = commands::procrustes_view(&session, 1, 2);
    assert_eq!(second.rows.total, 5);
    assert_eq!(second.rows.items[0].old_pos, Some(3));
}

#[test]
fn procrustes_view_shows_a_reorder_alone_as_no_change() {
    let old = table! { "id" => [1, 2, 3], "v" => ["x", "y", "z"] };
    let new = table! { "id" => [3, 1, 2], "v" => ["z", "x", "y"] };
    let session = session(old, new, "id");

    let view = commands::procrustes_view(&session, 0, 50);

    assert_eq!(view.rows.total, 3);
    assert!(view.rows.items.iter().all(|row| row.status == "matched"));
    // Realigned, every cell's two sides agree.
    for row in &view.rows.items {
        assert_eq!(row.cells[0].old, row.cells[0].new);
        assert!(!row.cells[0].changed);
    }
}

#[test]
fn procrustes_view_withholds_rows_of_a_regenerated_table() {
    let old = table! { "batch" => ["a", "a", "b", "b"], "reading" => [1, 2, 3, 4] };
    let new = table! { "batch" => ["c", "c", "d", "d"], "reading" => [5, 6, 7, 8] };
    let (session, summary) = caveats(old, new, DiffOptions::default());
    assert!(summary.regenerated);

    let view = commands::procrustes_view(&session, 0, 50);

    assert!(view.rows_withheld);
    assert_eq!(view.rows.total, 0);
    assert_eq!(view.columns.len(), 2);
}

/// A session over one of the demo pairs, read from its Parquet files.
fn demo(name: &str) -> Session {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo");
    Session::open(
        &dir.join(format!("{name}-old.parquet")),
        &dir.join(format!("{name}-new.parquet")),
        vec!["id".to_owned()],
        Vec::new(),
    )
    .unwrap()
}

/// One side-by-side pane, whole: its column names and each row's position,
/// status, and values as text.
type Pane = (Vec<String>, Vec<(u32, Option<String>, Vec<String>)>);

fn pane(session: &Session, side: Side) -> Pane {
    let view = commands::side_by_side(session, side, 0, 1000);
    assert_eq!(view.rows.items.len(), view.rows.total);
    (
        view.columns.iter().map(|c| c.name.clone()).collect(),
        view.rows
            .items
            .iter()
            .map(|row| {
                (
                    row.pos,
                    row.status.clone(),
                    row.values.iter().map(|v| v.text.clone()).collect(),
                )
            })
            .collect(),
    )
}

fn texts(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_owned()).collect()
}

#[test]
fn side_by_side_shows_each_file_in_its_own_row_order() {
    // row_order(5 -> 1), one added row, two edited cells.
    let session = demo("order-edit");

    let old = commands::side_by_side(&session, Side::Old, 0, 50);
    let new = commands::side_by_side(&session, Side::New, 0, 50);
    insta::assert_json_snapshot!(new);

    let types: Vec<(&str, &str)> = old
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.source_type.as_str()))
        .collect();
    assert_eq!(
        types,
        [("id", "Int64"), ("product", "Utf8"), ("price", "Float64")]
    );
    assert!(!old.statuses_withheld);

    let (_, rows) = pane(&session, Side::Old);
    let status = |s: &str| Some(s.to_owned());
    assert_eq!(
        rows,
        [
            (1, status("matched"), texts(&["101", "apple", "10.00"])),
            (2, status("matched"), texts(&["102", "bread", "20.00"])),
            (3, status("matched"), texts(&["103", "coffee", "30.00"])),
            (4, status("matched"), texts(&["104", "dates", "40.00"])),
            (5, status("moved"), texts(&["105", "eggs", "50.00"])),
        ]
    );
    // The new file as written: the moved row first, the edits as plain
    // values, the addition last.
    let (_, rows) = pane(&session, Side::New);
    assert_eq!(
        rows,
        [
            (1, status("moved"), texts(&["105", "eggs", "50.00"])),
            (2, status("matched"), texts(&["101", "apple", "10.00"])),
            (3, status("matched"), texts(&["102", "bread", "22.00"])),
            (4, status("matched"), texts(&["103", "coffee", "30.00"])),
            (
                5,
                status("matched"),
                texts(&["104", "dried dates", "40.00"])
            ),
            (6, status("added"), texts(&["106", "flour", "60.00"])),
        ]
    );

    // Paging is by row of the file.
    let second = commands::side_by_side(&session, Side::New, 1, 4);
    assert_eq!(second.rows.total, 6);
    let positions: Vec<u32> = second.rows.items.iter().map(|row| row.pos).collect();
    assert_eq!(positions, [5, 6]);
    assert!(
        commands::side_by_side(&session, Side::New, 9, 4)
            .rows
            .items
            .is_empty()
    );
}

#[test]
fn side_by_side_keeps_each_files_own_columns_through_a_swap() {
    // col_rename(price -> cost), col_rename(cost -> price), col_order.
    let session = demo("swap");

    let (old_columns, old_rows) = pane(&session, Side::Old);
    let (new_columns, new_rows) = pane(&session, Side::New);

    // Each file's own names in its own order: no rename or realignment.
    assert_eq!(old_columns, ["id", "price", "cost"]);
    assert_eq!(new_columns, ["id", "price", "cost"]);
    assert_eq!(old_rows[0].2, ["1", "10", "1000"]);
    assert_eq!(new_rows[0].2, ["1", "1000", "10"]);
    assert!(
        old_rows
            .iter()
            .chain(&new_rows)
            .all(|row| row.1.as_deref() == Some("matched"))
    );
}

#[test]
fn side_by_side_marks_dropped_added_and_fanout_rows_on_their_own_side() {
    // Row 6 is dropped and row 5 added; columns are renamed and replaced.
    let edits = fixture();
    let (columns, rows) = pane(&edits, Side::Old);
    assert_eq!(columns, ["id", "price", "name", "qty"]);
    let statuses: Vec<Option<&str>> = rows.iter().map(|row| row.1.as_deref()).collect();
    assert_eq!(
        statuses,
        [
            Some("matched"),
            Some("matched"),
            Some("matched"),
            Some("matched"),
            Some("dropped")
        ]
    );
    let (columns, rows) = pane(&edits, Side::New);
    assert_eq!(columns, ["id", "price", "label", "sku"]);
    assert_eq!(rows[4].1.as_deref(), Some("added"));
    assert_eq!(rows[4].2, ["5", "2", "w", "v"]);

    // A fanout: old row 4 shares its key with new rows 4 and 5.
    let old = table! {
        "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        "qty" => [0, 0, 0, 10, 0, 0, 0, 0, 0, 0],
    };
    let new = table! {
        "id" => [1, 2, 3, 4, 4, 5, 6, 7, 8, 9, 10],
        "qty" => [0, 0, 0, 10, 4, 0, 0, 0, 0, 0, 0],
    };
    let session = session(old, new, "id");
    let fanout = |side| -> Vec<u32> {
        pane(&session, side)
            .1
            .iter()
            .filter(|row| row.1.as_deref() == Some("fanout"))
            .map(|row| row.0)
            .collect()
    };
    assert_eq!(fanout(Side::Old), [4]);
    assert_eq!(fanout(Side::New), [4, 5]);
}

#[test]
fn side_by_side_still_shows_a_regenerated_tables_rows() {
    let old = table! { "batch" => ["a", "a", "b", "b"], "reading" => [1, 2, 3, 4] };
    let new = table! { "batch" => ["c", "c", "d", "d"], "reading" => [5, 6, 7, 8] };
    let (session, summary) = caveats(old, new, DiffOptions::default());
    assert!(summary.regenerated);

    for (side, readings) in [
        (Side::Old, ["1", "2", "3", "4"]),
        (Side::New, ["5", "6", "7", "8"]),
    ] {
        let view = commands::side_by_side(&session, side, 0, 50);
        // The row matching is untrustworthy, so no status shows, but the
        // file does.
        assert!(view.statuses_withheld);
        assert_eq!(view.rows.total, 4);
        assert!(view.rows.items.iter().all(|row| row.status.is_none()));
        let shown: Vec<&str> = view
            .rows
            .items
            .iter()
            .map(|r| r.values[1].text.as_str())
            .collect();
        assert_eq!(shown, readings);
    }
}

/// One axis of a row-mapping window: each row's position, key text, status
/// and partner positions.
type Axis = Vec<(u32, String, Option<String>, Vec<u32>)>;

fn axis(rows: &[data_diff::ui::dto::RowMappingRowDto]) -> Axis {
    rows.iter()
        .map(|row| {
            (
                row.pos,
                row.key
                    .iter()
                    .map(|v| v.text.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
                row.status.clone(),
                row.partners.clone(),
            )
        })
        .collect()
}

#[test]
fn row_mapping_separates_the_one_move_from_the_rows_it_shifted() {
    // row_order(5 -> 1) and one appended row: rows 101-104 each sit one
    // position lower in new, but only 105 moved.
    let session = demo("order-edit");

    let view = commands::row_mapping(&session, 0, 50);
    insta::assert_json_snapshot!(view);

    assert_eq!((view.from, view.to), (0, 6));
    assert_eq!((view.old_rows, view.new_rows), (5, 6));
    assert!(!view.links_withheld);
    let s = |s: &str| Some(s.to_owned());
    assert_eq!(
        axis(&view.old),
        [
            (1, "101".to_owned(), s("matched"), vec![2]),
            (2, "102".to_owned(), s("matched"), vec![3]),
            (3, "103".to_owned(), s("matched"), vec![4]),
            (4, "104".to_owned(), s("matched"), vec![5]),
            (5, "105".to_owned(), s("moved"), vec![1]),
        ]
    );
    assert_eq!(
        axis(&view.new),
        [
            (1, "105".to_owned(), s("moved"), vec![5]),
            (2, "101".to_owned(), s("matched"), vec![1]),
            (3, "102".to_owned(), s("matched"), vec![2]),
            (4, "103".to_owned(), s("matched"), vec![3]),
            (5, "104".to_owned(), s("matched"), vec![4]),
            // The appended row has no old partner.
            (6, "106".to_owned(), s("added"), vec![]),
        ]
    );

    // `moved` is exactly membership in `Diff::order.rows`.
    let moved: Vec<(usize, usize)> = session
        .diff
        .order
        .rows
        .iter()
        .map(|row| row.positions())
        .collect();
    let marked: Vec<(usize, usize)> = view
        .old
        .iter()
        .filter(|row| row.status.as_deref() == Some("moved"))
        .map(|row| (row.pos as usize, row.partners[0] as usize))
        .collect();
    assert_eq!(marked, moved);
}

#[test]
fn row_mapping_windows_end_part_way_and_clamp_to_the_taller_file() {
    let session = demo("order-edit");

    // A window in the middle: each axis lists its own rows there, and a
    // row's partner may lie outside the window.
    let view = commands::row_mapping(&session, 3, 5);
    assert_eq!((view.from, view.to), (3, 5));
    let positions = |rows: &Axis| rows.iter().map(|row| row.0).collect::<Vec<_>>();
    assert_eq!(positions(&axis(&view.old)), [4, 5]);
    assert_eq!(positions(&axis(&view.new)), [4, 5]);
    assert_eq!(view.old[1].partners, [1]);

    // Past the shorter file only the taller one has rows; past both, none.
    let tail = commands::row_mapping(&session, 5, 50);
    assert_eq!((tail.from, tail.to), (5, 6));
    assert!(tail.old.is_empty());
    assert_eq!(positions(&axis(&tail.new)), [6]);
    let beyond = commands::row_mapping(&session, 40, 50);
    assert_eq!((beyond.from, beyond.to), (6, 6));
    assert!(beyond.old.is_empty() && beyond.new.is_empty());
    assert_eq!((beyond.old_rows, beyond.new_rows), (5, 6));
}

#[test]
fn row_mapping_links_a_fanout_to_each_new_row_and_stubs_drops() {
    let old = table! {
        "id" => [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        "qty" => [0, 0, 0, 10, 0, 0, 0, 0, 0, 0],
    };
    let new = table! {
        "id" => [1, 2, 3, 4, 4, 5, 6, 7, 8, 9, 10],
        "qty" => [0, 0, 0, 10, 4, 0, 0, 0, 0, 0, 0],
    };
    let session = session(old, new, "id");
    let view = commands::row_mapping(&session, 0, 100);
    let fanout = |rows: &Axis| -> Vec<(u32, Vec<u32>)> {
        rows.iter()
            .filter(|row| row.2.as_deref() == Some("fanout"))
            .map(|row| (row.0, row.3.clone()))
            .collect()
    };
    assert_eq!(fanout(&axis(&view.old)), [(4, vec![4, 5])]);
    assert_eq!(fanout(&axis(&view.new)), [(4, vec![4]), (5, vec![4])]);
    // The rows after the fanout shift down by one without moving.
    assert!(
        view.old
            .iter()
            .all(|row| row.status.as_deref() != Some("moved"))
    );
    assert_eq!(view.old[4].partners, [6]);

    // A dropped row has no partner.
    let edits = fixture();
    let view = commands::row_mapping(&edits, 0, 100);
    assert_eq!(view.old[4].status.as_deref(), Some("dropped"));
    assert!(view.old[4].partners.is_empty());
    assert_eq!(view.new[4].status.as_deref(), Some("added"));
}

#[test]
fn row_mapping_withholds_links_of_a_regenerated_table() {
    let old = table! { "batch" => ["a", "a", "b", "b"], "reading" => [1, 2, 3, 4] };
    let new = table! { "batch" => ["c", "c", "d", "d"], "reading" => [5, 6, 7, 8] };
    let (session, summary) = caveats(old, new, DiffOptions::default());
    assert!(summary.regenerated);

    let view = commands::row_mapping(&session, 0, 50);

    // Both axes keep every row; no row carries a status or a link.
    assert!(view.links_withheld);
    assert_eq!((view.old.len(), view.new.len()), (4, 4));
    assert!(
        view.old
            .iter()
            .chain(&view.new)
            .all(|row| row.status.is_none() && row.partners.is_empty())
    );
}

/// The session summary for a pair compared under the given options.
fn caveats(
    old: arrow_array::RecordBatch,
    new: arrow_array::RecordBatch,
    options: DiffOptions,
) -> (Session, data_diff::ui::dto::SessionSummaryDto) {
    let diff = diff_tables(&old, &new, &options).unwrap();
    let session = Session::new(
        Path::new("old.parquet"),
        Path::new("new.parquet"),
        options.key,
        options.hints,
        old,
        new,
        diff,
    );
    let summary = commands::session_summary(&session);
    (session, summary)
}

/// Every problem line the UI shows is the text output's own, in its order,
/// above the separator.
fn assert_problems_match_the_text(session: &Session, problems: &[String]) {
    let mut text = Vec::new();
    data_diff::write_human(&mut text, &session.diff).unwrap();
    let text = String::from_utf8(text).unwrap();
    let written: Vec<&str> = match text.split_once("\n----\n") {
        Some((above, _)) => above.lines().collect(),
        None => Vec::new(),
    };
    assert_eq!(problems, written);
}

#[test]
fn a_declared_key_with_nothing_wrong_has_no_caveats() {
    let summary = commands::session_summary(&fixture());

    assert_eq!(summary.key_basis, "declared");
    assert!(!summary.key_positional);
    assert_eq!(summary.key_overlap, None);
    assert!(summary.problems.is_empty());
    assert!(!summary.regenerated);
}

#[test]
fn a_guessed_key_reports_its_basis_and_overlap() {
    let old = table! { "id" => [1, 2, 3], "v" => [7, 7, 7] };
    let new = table! { "id" => [1, 2, 4], "v" => [7, 7, 7] };

    let (_, summary) = caveats(old, new, DiffOptions::default());

    assert_eq!(summary.key_basis, "guessed");
    assert!(!summary.key_positional);
    assert_eq!(summary.key_overlap.as_deref(), Some("0.67"));
}

#[test]
fn a_regenerated_table_is_flagged_under_the_fallback_key() {
    let old = table! { "batch" => ["a", "a", "b", "b"], "reading" => [1, 2, 3, 4] };
    let new = table! { "batch" => ["c", "c", "d", "d"], "reading" => [5, 6, 7, 8] };

    let (_, summary) = caveats(old, new, DiffOptions::default());

    assert_eq!(summary.key_basis, "fallback");
    assert!(summary.key_positional);
    assert!(summary.regenerated);
    // The evidence stays: the flag withholds nothing from the views.
    assert_eq!(summary.cover_columns + summary.cover_rows, 2);
}

#[test]
fn a_rejected_key_and_a_declined_hint_are_listed_as_the_text_words_them() {
    let old = table! { "id" => [1, 2, 3], "v" => [1, 2, 3] };
    let new = table! { "id" => [1, 2, 3], "v" => [1, 2, 4] };

    let (session, summary) = caveats(
        old,
        new,
        DiffOptions {
            key: vec!["nope".to_owned()],
            hints: vec!["col_edit(absent)".to_owned()],
            ..DiffOptions::default()
        },
    );

    assert_eq!(summary.problems.len(), 2, "{:?}", summary.problems);
    assert!(summary.problems[0].starts_with("key_invalid("));
    assert!(summary.problems[1].starts_with("hint_ignored("));
    assert_problems_match_the_text(&session, &summary.problems);
}

#[test]
fn a_retracted_key_is_listed() {
    let old = table! { "a" => [1, 2, 3, 4], "b" => [10, 20, 30, 40], "x" => [5, 6, 7, 8] };
    let new = table! { "a" => [4, 3, 2, 1], "b" => [10, 20, 30, 40], "x" => [5, 6, 7, 8] };

    let (session, summary) = caveats(old, new, DiffOptions::default());

    assert_eq!(
        summary.problems,
        ["key_retracted([a], reason: excessive_change)"]
    );
    assert_problems_match_the_text(&session, &summary.problems);
}

#[test]
fn an_incomplete_stage_is_listed() {
    let old = table! { "id" => [1, 2, 3], "v" => [1, 2, 3] };
    let new = table! { "id" => [1, 2, 3], "v" => [1, 2, 4] };
    let mut options = DiffOptions {
        key: vec!["id".to_owned()],
        ..DiffOptions::default()
    };
    options.budgets.summary_cells = 0;

    let (session, summary) = caveats(old, new, options);

    assert_eq!(summary.problems, ["incomplete_summary()"]);
    assert_problems_match_the_text(&session, &summary.problems);
}

/// What the CLI's formatter writes for the session's diff.
fn written_text(session: &Session) -> String {
    let mut text = Vec::new();
    data_diff::write_human(&mut text, &session.diff).unwrap();
    String::from_utf8(text).unwrap()
}

/// A rejected key and a declined hint, so the text opens with problem lines
/// and a separator.
fn problem_session() -> Session {
    let old = table! { "id" => [1, 2, 3], "v" => [1, 2, 3] };
    let new = table! { "id" => [1, 2, 3], "v" => [1, 2, 4] };
    caveats(
        old,
        new,
        DiffOptions {
            key: vec!["nope".to_owned()],
            hints: vec!["col_edit(absent)".to_owned()],
            ..DiffOptions::default()
        },
    )
    .0
}

#[test]
fn the_text_output_is_the_cli_text_with_its_problem_lines() {
    let session = problem_session();
    let summary = commands::session_summary(&session);

    assert_eq!(summary.text_output, written_text(&session));
    assert!(summary.text_output.contains("\n----\n"));
    assert!(summary.text_output.starts_with("key_invalid("));
}

#[test]
fn the_text_output_of_an_unchanged_pair_says_so() {
    let table = table! { "id" => [1, 2], "v" => [10, 20] };
    let session = session(table.clone(), table, "id");
    let summary = commands::session_summary(&session);

    assert_eq!(summary.text_output, written_text(&session));
    assert_eq!(
        summary.text_output,
        "table_key([id], basis: declared)\nno_changes()"
    );
}
