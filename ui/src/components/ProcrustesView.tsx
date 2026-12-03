import { useState } from "preact/hooks";
import { procrustesView } from "../api";
import type { ProcrustesColumn, ProcrustesRow, Side } from "../types";
import { FrozenTd, FrozenTh } from "./PagedTable";
import { Swatch } from "./Swatch";
import { ChangeTooltip, ValueText } from "./ValueText";
import { usePages, VirtualTable } from "./VirtualTable";

/**
 * Both files laid out in the old file's order: every row and column paired
 * by the identities the diff holds, so a cell's old and new values sit at
 * its original coordinates. Flipping the toolbar's side shows the old file
 * as written, then the new file realigned onto it — only real value
 * differences change. Moved rows and columns carry their two positions.
 */
export function ProcrustesView({ keyColumns, side }: { keyColumns: string[]; side: Side }) {
  const [columns, setColumns] = useState<ProcrustesColumn[]>([]);
  const [withheld, setWithheld] = useState(false);
  const list = usePages(
    (page, pageSize) =>
      procrustesView(page, pageSize).then((data) => {
        setColumns(data.columns);
        setWithheld(data.rows_withheld);
        return data.rows;
      }),
    [],
  );

  const colSpan = 2 + keyColumns.length + columns.length;

  return (
    <div class="procrustes-view">
      {withheld && (
        <p class="procrustes-note" role="note">
          Rows are not realigned: most of the data differs under a key the tool chose, so the row
          matching is not trustworthy. The columns are aligned by identity.
        </p>
      )}
      <VirtualTable
        total={list.total}
        colSpan={colSpan}
        ensure={list.ensure}
        version={list.version}
        marker
        head={
          <tr>
            <th class="marker" />
            <th />
            {keyColumns.map((name, i) => (
              <FrozenTh index={i}>{name}</FrozenTh>
            ))}
            {columns.map((column) => (
              <ColumnHead column={column} />
            ))}
          </tr>
        }
        renderRow={(index) => {
          const row = list.item(index);
          if (!row) {
            return (
              <tr key={index} class="pending">
                <td colSpan={colSpan} />
              </tr>
            );
          }
          const kind = rowKind(row);
          return (
            <tr key={index} class={row.moved ? "moved" : ""}>
              <td class="marker">{kind && <Swatch kind={kind} />}</td>
              <td class="line-label">{rowLabel(row)}</td>
              {row.key.map((value, i) => (
                <FrozenTd index={i}>
                  <ValueText value={value} />
                </FrozenTd>
              ))}
              {row.cells.map((cell, i) => {
                const column = columns[i];
                const value = side === "old" ? cell.old : cell.new;
                const tip = cell.changed && cell.old && cell.new;
                const classes = [
                  column?.status === "added" ? "single added" : "",
                  column?.status === "dropped" ? "single dropped" : "",
                  cell.changed ? "changed" : "",
                  value ? "" : "absent",
                ]
                  .filter(Boolean)
                  .join(" ");
                return (
                  <td class={classes}>
                    {value === null ? (
                      // The row or column does not exist on this side.
                      "—"
                    ) : tip ? (
                      <ChangeTooltip old={cell.old!} newValue={cell.new!}>
                        <ValueText value={value} />
                      </ChangeTooltip>
                    ) : (
                      <ValueText value={value} />
                    )}
                  </td>
                );
              })}
            </tr>
          );
        }}
      />
    </div>
  );
}

function ColumnHead({ column }: { column: ProcrustesColumn }) {
  const classes = [
    column.status === "identity" ? "" : `single ${column.status}`,
    column.moved ? "moved" : "",
  ]
    .filter(Boolean)
    .join(" ");
  const title = column.moved
    ? `moved: column ${column.old_pos} in old, ${column.new_pos} in new`
    : undefined;
  return (
    <th class={classes} title={title}>
      {column.old_name ? `${column.old_name} → ${column.name}` : column.name}
      {column.moved && (
        <span class="moved-mark">
          {" "}↕ {column.old_pos} → {column.new_pos}
        </span>
      )}
    </th>
  );
}

/** The marker swatch: the row's change kind, if it has one. */
function rowKind(row: ProcrustesRow): "added" | "edited" | "deleted" | null {
  switch (row.status) {
    case "added":
      return "added";
    case "dropped":
      return "deleted";
    default:
      return row.cells.some((cell) => cell.changed) ? "edited" : null;
  }
}

/** The label column: a moved row's two positions, or the fanout's lines. */
function rowLabel(row: ProcrustesRow): string {
  if (row.moved) return `↕ ${row.old_pos} → ${row.new_pos}`;
  if (row.status === "fanout") return "fanout old";
  if (row.status === "fanout-new") return "fanout new";
  return "";
}
