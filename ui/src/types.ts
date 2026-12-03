/** The file a value comes from; the toolbar's old/new toggle picks one. */
export type Side = "old" | "new";

export interface ValueDto {
  kind: string;
  text: string;
}

export interface SchemaRow {
  status: "identity" | "added" | "dropped";
  key: boolean;
  old_pos: number | null;
  old_name: string | null;
  new_pos: number | null;
  new_name: string | null;
  moved: boolean;
  basis: string | null;
  type_change: [string, string] | null;
  source_type: string | null;
}

export interface SessionSummary {
  old_path: string;
  new_path: string;
  cells: number;
  optimal: boolean;
  cover_columns: number;
  cover_rows: number;
  added_rows: number;
  dropped_rows: number;
  moved_rows: number;
  /** Columns `col_order()` reports as moved. */
  moved_columns: number;
  fanout_groups: number;
  key_columns: string[];
  key_basis: "declared" | "guessed" | "fallback";
  /** True when rows are matched by position rather than by columns. */
  key_positional: boolean;
  /** A guessed key's shared-value ratio; null otherwise. */
  key_overlap: string | null;
  /** The text output's problem lines, in its order. */
  problems: string[];
  /** True when the text output would write `table_regenerate()`. */
  regenerated: boolean;
  schema: SchemaRow[];
  /** The CLI's text output for this diff, byte for byte. */
  text_output: string;
}

export interface Page<T> {
  items: T[];
  total: number;
  page: number;
  page_size: number;
}

export interface CellRow {
  key: ValueDto[];
  column: string;
  /** Null for a cell of an added row: the old side does not exist. */
  old: ValueDto | null;
  /** Null for a cell of a dropped row: the new side does not exist. */
  new: ValueDto | null;
  delta: ValueDto | null;
}

export interface ColumnHeader {
  name: string;
  span: "pair" | "single";
  side: "old" | "new" | null;
  origin: "edited" | "context" | "added" | "dropped";
}

export interface ColumnCell {
  old: ValueDto | null;
  new: ValueDto | null;
  changed: boolean;
}

export interface ColumnRow {
  key: ValueDto[];
  cells: ColumnCell[];
}

export interface ColumnViewData {
  columns: ColumnHeader[];
  rows: Page<ColumnRow>;
}

export interface RowLine {
  label: string;
  key: ValueDto[];
  values: ValueDto[];
  changed: boolean[];
  /** The hidden side's values on a single-side edited line; null otherwise. */
  alt: ValueDto[] | null;
}

export interface FanoutGroup {
  old_row: number;
  new_rows: number[];
  lines: RowLine[];
}

/** One "rows edited" sub-entry in the sidebar: its changed columns and row count. */
export interface EditedGroupSummary {
  columns: string[];
  rows: number;
}

/** One "columns" sub-entry in the sidebar: the group's columns and shared row count. */
export interface ColumnGroupSummary {
  columns: string[];
  rows: number;
}

export interface RowViewData {
  columns: string[];
  rows: Page<RowLine> | null;
  groups: Page<FanoutGroup> | null;
}

/** One Procrustes-view column, in the old file's order. */
export interface ProcrustesColumn {
  name: string;
  /** The old-side name, when the two names differ. */
  old_name: string | null;
  status: "identity" | "added" | "dropped";
  old_pos: number | null;
  new_pos: number | null;
  moved: boolean;
  basis: string | null;
}

/** One Procrustes-view line, in the old file's order. */
export interface ProcrustesRow {
  status: "matched" | "added" | "dropped" | "fanout" | "fanout-new";
  old_pos: number | null;
  new_pos: number | null;
  moved: boolean;
  key: ValueDto[];
  /** One per column; a side the row or column does not exist on is null. */
  cells: ColumnCell[];
}

export interface ProcrustesViewData {
  columns: ProcrustesColumn[];
  rows: Page<ProcrustesRow>;
  /** True for a regenerated table: only the columns are realigned. */
  rows_withheld: boolean;
}

/** One column of a file as written, in that file's own order. */
export interface SideColumn {
  name: string;
  source_type: string;
}

/** A row's status on its own side, from the diff's alignment. */
export type SideRowStatus = "matched" | "moved" | "dropped" | "added" | "fanout";

/** One row of a file as written. */
export interface SideRow {
  /** One-based position in the file. */
  pos: number;
  /** Null when the diff is regenerated and statuses are withheld. */
  status: SideRowStatus | null;
  values: ValueDto[];
}

/** One pane of the side-by-side view: one file exactly as written. */
export interface SideBySideData {
  side: Side;
  columns: SideColumn[];
  rows: Page<SideRow>;
  /** True for a regenerated table: the rows show without statuses. */
  statuses_withheld: boolean;
}

/** One row on one axis of the row mapping. */
export interface RowMappingRow {
  /** One-based position in its own file. */
  pos: number;
  key: ValueDto[];
  /** Null when the diff is regenerated and links are withheld. */
  status: SideRowStatus | null;
  /** One-based positions of the row's counterparts in the other file. */
  partners: number[];
}

/** A window of zero-based positions [from, to) of the row mapping. */
export interface RowMappingData {
  from: number;
  to: number;
  old_rows: number;
  new_rows: number;
  old: RowMappingRow[];
  new: RowMappingRow[];
  /** True for a regenerated table: the axes show without links. */
  links_withheld: boolean;
}

/** The sidebar's selection: which component the main panel shows. */
export type Selection =
  | { view: "schema" }
  | { view: "columns"; group: number | null }
  | { view: "edited"; group: number | null }
  | { view: "added" }
  | { view: "dropped" }
  | { view: "moved" }
  | { view: "procrustes" }
  | { view: "row-mapping" }
  | { view: "side-by-side" }
  | { view: "fanout" }
  | { view: "cells" };
