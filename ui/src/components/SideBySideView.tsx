import { useRef, useState } from "preact/hooks";
import type { RefObject } from "preact";
import { sideBySide } from "../api";
import type { Side, SideColumn, SideRow, SideRowStatus } from "../types";
import { Swatch } from "./Swatch";
import { ValueText } from "./ValueText";
import { usePages, VirtualTable } from "./VirtualTable";

/**
 * Both files exactly as written, old on the left and new on the right: each
 * file's own row order, column order and names, and every value untouched.
 * The panes scroll together vertically by row number, so row i of old sits
 * beside row i of new; each scrolls horizontally on its own, the files being
 * free to have different columns. The only interpretation shown is each
 * row's status on its side, beside its row number — never on the values.
 */
export function SideBySideView({ oldPath, newPath }: { oldPath: string; newPath: string }) {
  const old = usePane("old");
  const neu = usePane("new");
  const oldScroll = useRef<HTMLDivElement>(null);
  const newScroll = useRef<HTMLDivElement>(null);

  // Both tables are padded to the longer file's height, so the two scroll
  // ranges are equal and mirroring one pane's scrollTop onto the other never
  // clamps. The mirrored assignment fires the other pane's scroll event,
  // which finds the two already level and stops there.
  const padTo = Math.max(old.list.total ?? 0, neu.list.total ?? 0);
  const follow = (from: RefObject<HTMLDivElement>, to: RefObject<HTMLDivElement>) => () => {
    const source = from.current;
    const target = to.current;
    if (source && target && Math.abs(source.scrollTop - target.scrollTop) >= 1) {
      target.scrollTop = source.scrollTop;
    }
  };

  return (
    <div class="side-by-side">
      {(old.withheld || neu.withheld) && (
        <p class="procrustes-note" role="note">
          Row statuses are not shown: most of the data differs under a key the tool chose, so the
          row matching is not trustworthy. Both files show exactly as written.
        </p>
      )}
      <div class="side-panes">
        <Pane
          side="old"
          path={oldPath}
          pane={old}
          padTo={padTo}
          scrollRef={oldScroll}
          onScroll={follow(oldScroll, newScroll)}
        />
        <Pane
          side="new"
          path={newPath}
          pane={neu}
          padTo={padTo}
          scrollRef={newScroll}
          onScroll={follow(newScroll, oldScroll)}
        />
      </div>
    </div>
  );
}

/** One side's page cache and the columns its pages carry. */
function usePane(side: Side) {
  const [columns, setColumns] = useState<SideColumn[]>([]);
  const [withheld, setWithheld] = useState(false);
  const list = usePages(
    (page, pageSize) =>
      sideBySide(side, page, pageSize).then((data) => {
        setColumns(data.columns);
        setWithheld(data.statuses_withheld);
        return data.rows;
      }),
    [],
  );
  return { columns, withheld, list };
}

function Pane({
  side,
  path,
  pane,
  padTo,
  scrollRef,
  onScroll,
}: {
  side: Side;
  path: string;
  pane: ReturnType<typeof usePane>;
  padTo: number;
  scrollRef: RefObject<HTMLDivElement>;
  onScroll: () => void;
}) {
  const { columns, list } = pane;
  const colSpan = 1 + columns.length;
  return (
    <section class="side-pane" aria-label={`${side} file`}>
      <div class="side-pane-head">
        <span class="line-label">{side}</span>
        <span class="side-path" title={path}>
          {path}
        </span>
      </div>
      <VirtualTable
        total={list.total}
        colSpan={colSpan}
        ensure={list.ensure}
        version={list.version}
        padTo={padTo}
        scrollRef={scrollRef}
        onScroll={onScroll}
        head={
          <tr>
            <th class="row-number">#</th>
            {columns.map((column) => (
              <th title={column.source_type}>
                {column.name} <span class="col-type">{column.source_type}</span>
              </th>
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
          return (
            <tr key={index}>
              <RowNumber row={row} />
              {row.values.map((value) => (
                <td>
                  <ValueText value={value} />
                </td>
              ))}
            </tr>
          );
        }}
      />
    </section>
  );
}

const STATUS_TITLES: Record<SideRowStatus, string> = {
  matched: "matched",
  moved: "moved: at a different position in the other file",
  dropped: "dropped: not in the new file",
  added: "added: not in the old file",
  fanout: "fanout: one old row, several new rows",
};

/** The row's one-based position, with its status on this side beside it. */
function RowNumber({ row }: { row: SideRow }) {
  const status = row.status;
  return (
    <td class="row-number" title={status ? STATUS_TITLES[status] : undefined}>
      <span class="row-status" data-status={status ?? undefined}>
        {status === "added" && <Swatch kind="added" />}
        {status === "dropped" && <Swatch kind="deleted" />}
        {status === "moved" && <span class="moved-mark">↕</span>}
        {status === "fanout" && <span class="line-label">fan</span>}
      </span>
      {row.pos}
    </td>
  );
}
