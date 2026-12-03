import { Fragment } from "preact";
import { useEffect, useState } from "preact/hooks";
import { columnGroups, editedGroups } from "../api";
import type { ColumnGroupSummary, EditedGroupSummary, Selection, SessionSummary } from "../types";

type View = Selection["view"];

/**
 * One top-level sidebar entry: its view, label, count, and the reason shown
 * when the count is zero and the view does not apply.
 */
interface EntrySpec {
  view: View;
  label: string;
  /** Shown on hover and focus when the view does not apply. */
  reason: string;
  /**
   * The entry's count. An entry without one shows the inputs rather than a
   * kind of change, so it has nothing to count and always applies.
   */
  count?: (summary: SessionSummary) => number;
  /**
   * A reason the view does not apply to this diff even with a count, or
   * null when it does; the reason shown in place of `reason`.
   */
  blocked?: (summary: SessionSummary) => string | null;
}

/**
 * Every view, in its fixed sidebar order. Every diff shows the same list; a
 * view with nothing in it is greyed out rather than hidden, so "nothing of
 * this kind happened" is an explicit answer.
 */
const ENTRIES: EntrySpec[] = [
  { view: "schema", label: "Schema", reason: "", count: schemaChanges },
  {
    view: "columns",
    label: "Columns edited",
    reason: "No columns edited",
    count: (s) => s.cover_columns,
  },
  { view: "edited", label: "Rows edited", reason: "No rows edited", count: (s) => s.cover_rows },
  { view: "added", label: "Rows added", reason: "No rows added", count: (s) => s.added_rows },
  {
    view: "dropped",
    label: "Rows dropped",
    reason: "No rows dropped",
    count: (s) => s.dropped_rows,
  },
  { view: "moved", label: "Rows moved", reason: "No rows moved", count: (s) => s.moved_rows },
  {
    view: "procrustes",
    label: "Procrustes view",
    reason: "No rows or columns reordered",
    count: (s) => s.moved_rows + s.moved_columns,
  },
  // The pairing of old to new row positions. Under a positional key every
  // row is paired with its own position, so every line would be level.
  {
    view: "row-mapping",
    label: "Row mapping",
    reason: "Every row is in its original position",
    count: (s) => s.moved_rows + s.added_rows + s.dropped_rows + s.fanout_groups,
    blocked: (s) => (s.key_positional ? "Rows are matched by position" : null),
  },
  // Both files exactly as written: it states nothing the diff inferred, so
  // it applies to every diff, unchanged and regenerated ones included.
  { view: "side-by-side", label: "Side by side", reason: "" },
  { view: "fanout", label: "Fanout", reason: "No fanout groups", count: (s) => s.fanout_groups },
  { view: "cells", label: "Cells edited", reason: "No cells edited", count: (s) => s.cells },
];

// The summary's schema rows are the changed-only alignment, but key columns
// show even unchanged — they are not changes and don't count.
function schemaChanges(summary: SessionSummary): number {
  return summary.schema.filter(
    (row) => row.status !== "identity" || row.moved || row.type_change !== null || row.basis !== null,
  ).length;
}

/**
 * Whether a view applies to this diff. The schema always does — it is the
 * reader's orientation and shows the key even when nothing changed — and so
 * does the side-by-side view of the inputs, which has no count; every other
 * view applies when it has something in it and nothing blocks it.
 */
export function viewApplies(summary: SessionSummary, view: View): boolean {
  if (view === "schema") return true;
  const spec = ENTRIES.find((entry) => entry.view === view);
  return (
    spec !== undefined &&
    (spec.count === undefined || spec.count(summary) > 0) &&
    (spec.blocked?.(summary) ?? null) === null
  );
}

/** The selection a view opens with from its sidebar entry. */
function selectionFor(view: View): Selection {
  return view === "columns" || view === "edited" ? { view, group: null } : ({ view } as Selection);
}

/**
 * The component list: every category of change with its count, in a fixed
 * order, the ones that don't apply greyed out. "Rows edited" expands to one
 * sub-entry per edited group — the shared changed-column sets — and "Columns
 * edited" to one per multi-column group of a shared changed-row set, the
 * CLI's granularity.
 */
export function Sidebar({ summary, selection, onSelect }: SidebarProps) {
  const [groups, setGroups] = useState<EditedGroupSummary[] | null>(null);
  const [columnGroupList, setColumnGroups] = useState<ColumnGroupSummary[] | null>(null);

  useEffect(() => {
    if (summary.cover_rows > 0) {
      editedGroups().then((data) => setGroups(data.groups), () => {});
    }
    if (summary.cover_columns > 0) {
      columnGroups().then((data) => setColumnGroups(data.groups), () => {});
    }
  }, [summary]);

  // Sub-entries only ever appear under an applicable parent.
  const subEntries: Partial<Record<View, { columns: string[]; rows: number }[] | null>> = {
    columns: columnGroupList,
    edited: groups,
  };

  return (
    <nav class="sidebar" aria-label="diff components">
      {ENTRIES.map((spec) => {
        const applies = viewApplies(summary, spec.view);
        const subs = applies ? subEntries[spec.view] : null;
        return (
          <Fragment key={spec.view}>
            <Entry
              view={spec.view}
              label={spec.label}
              count={spec.count?.(summary) ?? null}
              reason={applies ? null : (spec.blocked?.(summary) ?? spec.reason)}
              active={
                selection.view === spec.view &&
                (!("group" in selection) || selection.group === null)
              }
              onClick={() => onSelect(selectionFor(spec.view))}
            />
            {subs?.map((group, index) => (
              <button
                key={`${spec.view}-${index}`}
                class={`entry sub ${
                  selection.view === spec.view && "group" in selection && selection.group === index
                    ? "active"
                    : ""
                }`}
                onClick={() => onSelect({ view: spec.view, group: index } as Selection)}
              >
                <span class="entry-label">{group.columns.join(", ")}</span>
                <span class="count">{group.rows}</span>
              </button>
            ))}
          </Fragment>
        );
      })}
    </nav>
  );
}

interface SidebarProps {
  summary: SessionSummary;
  selection: Selection;
  onSelect: (selection: Selection) => void;
}

/**
 * A top-level entry. One that doesn't apply (`reason` set) stays in the tab
 * order but is marked `aria-disabled`, ignores clicks, and shows its reason
 * as a tooltip on hover or focus — announced too, through
 * `aria-describedby` — so keyboard and screen-reader users can find out why.
 */
function Entry({
  view,
  label,
  count,
  reason,
  active,
  onClick,
}: {
  view: View;
  label: string;
  count: number | null;
  reason: string | null;
  active: boolean;
  onClick: () => void;
}) {
  if (reason !== null) {
    const id = `entry-reason-${view}`;
    return (
      <div class="entry-host">
        <button class="entry unavailable" aria-disabled="true" aria-describedby={id}>
          <span class="entry-label">{label}</span>
          <span class="count">{count}</span>
        </button>
        <span class="entry-reason" id={id} role="tooltip">
          {reason}
        </span>
      </div>
    );
  }
  return (
    <button class={`entry ${active ? "active" : ""}`} onClick={onClick}>
      <span class="entry-label">{label}</span>
      {count !== null && <span class="count">{count}</span>}
    </button>
  );
}
