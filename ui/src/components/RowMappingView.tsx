import { Fragment } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { rowMapping } from "../api";
import type { RowMappingRow, ValueDto } from "../types";
import { ValueText } from "./ValueText";
import { ROW_HEIGHT, usePages } from "./VirtualTable";

/** The width of the band the lines cross, in pixels. */
export const BAND_WIDTH = 240;
/** The length of an added or dropped row's stub off its axis. */
const STUB = 28;
const OVERSCAN = 12;

/** Both files' rows at one vertical position: row y + 1 of each file. */
interface Slot {
  old: RowMappingRow | null;
  new: RowMappingRow | null;
}

type LinkKind = "matched" | "moved" | "fanout" | "added" | "dropped";

/** One line or stub of the band. Positions are one-based. */
interface Link {
  id: string;
  kind: LinkKind;
  old: number | null;
  new: number | null;
  key: ValueDto[];
}

// Draw order, bottom to top: the muted shifts, then the fanouts, then the
// stubs, and the moves last so nothing covers them.
const RANK: Record<LinkKind, number> = { matched: 0, fanout: 1, dropped: 2, added: 3, moved: 4 };

/**
 * The row mapping: the old file's rows on a left axis and the new file's on
 * a right one, on one vertical scale so row i sits at the same height on
 * both, and a line from each matched row's old position to its new one.
 * Rows the diff reports as moved (`row_order()`) are drawn in the accent and
 * on top; every other matched row is a muted line, however far it shifted
 * around the moves, additions and drops. A dropped row is a stub off the old
 * axis, an added row a stub into the new one, and a fanout draws a line to
 * each of its new rows.
 *
 * Only a window of positions is rendered (and loaded), as in VirtualTable.
 * The SVG spans exactly that window and each line runs to its partner's true
 * position, so a line whose other end lies outside the window leaves through
 * the top or bottom edge at the angle its two positions give, clipped there.
 */
export function RowMappingView({
  keyColumns,
  onlyMoved,
}: {
  keyColumns: string[];
  onlyMoved: boolean;
}) {
  const [withheld, setWithheld] = useState(false);
  const [hovered, setHovered] = useState<string | null>(null);
  const list = usePages<Slot>(
    (page, pageSize) =>
      rowMapping(page * pageSize, (page + 1) * pageSize).then((data) => {
        setWithheld(data.links_withheld);
        const items: Slot[] = [];
        for (let y = data.from; y < data.to; y++) {
          items.push({ old: data.old[y - data.from] ?? null, new: data.new[y - data.from] ?? null });
        }
        return {
          items,
          total: Math.max(data.old_rows, data.new_rows),
          page,
          page_size: pageSize,
        };
      }),
    [],
  );
  const total = list.total;

  // The window, as VirtualTable computes it.
  const scroll = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState({ start: 0, end: OVERSCAN });
  const update = () => {
    const el = scroll.current;
    if (!el || total === null) return;
    const first = Math.max(0, Math.floor(el.scrollTop / ROW_HEIGHT) - OVERSCAN);
    const visible = Math.ceil(el.clientHeight / ROW_HEIGHT) + 2 * OVERSCAN;
    const start = Math.min(first, total);
    const end = Math.min(first + visible, total);
    setRange((current) =>
      current.start === start && current.end === end ? current : { start, end },
    );
  };
  useEffect(update, [total]);
  useEffect(() => {
    list.ensure(range.start, range.end);
  }, [range, total, list.version]);

  const { start } = range;
  const end = total === null ? start : Math.min(range.end, total);
  const slots: (Slot | undefined)[] = [];
  for (let y = start; y < end; y++) slots.push(list.item(y));

  const links = collectLinks(slots).filter((link) => !onlyMoved || link.kind !== "matched");
  // The hovered link is drawn last, over everything.
  const ordered = [
    ...links.filter((link) => link.id !== hovered),
    ...links.filter((link) => link.id === hovered),
  ];
  const active = links.find((link) => link.id === hovered) ?? null;

  // The vertical centre of a one-based position, in the window's frame.
  const y = (pos: number) => (pos - 1 - start) * ROW_HEIGHT + ROW_HEIGHT / 2;
  const keyLabel = keyColumns.join(", ");

  return (
    <div class="row-mapping">
      {withheld && (
        <p class="procrustes-note" role="note">
          Row links are not shown: most of the data differs under a key the tool chose, so the row
          matching is not trustworthy. Both files' rows show in their own order.
        </p>
      )}
      <div class="table-scroll mapping-scroll" ref={scroll} onScroll={update}>
        <div class="mapping-grid mapping-head">
          <div class="mapping-axis-head old">
            <span class="mapping-key">{keyLabel}</span>
            <span class="mapping-pos">old</span>
          </div>
          <div />
          <div class="mapping-axis-head new">
            <span class="mapping-pos">new</span>
            <span class="mapping-key">{keyLabel}</span>
          </div>
        </div>
        <div class="mapping-grid" style={{ height: (total ?? 0) * ROW_HEIGHT }}>
          <Axis side="old" slots={slots} start={start} active={active} />
          <div class="mapping-band">
            <svg
              class="mapping-lines"
              width={BAND_WIDTH}
              height={(end - start) * ROW_HEIGHT}
              style={{ top: start * ROW_HEIGHT }}
              aria-label="row mapping lines"
            >
              {ordered.map((link) => {
                const [x1, y1, x2, y2] =
                  link.kind === "dropped"
                    ? [0, y(link.old!), STUB, y(link.old!)]
                    : link.kind === "added"
                      ? [BAND_WIDTH - STUB, y(link.new!), BAND_WIDTH, y(link.new!)]
                      : [0, y(link.old!), BAND_WIDTH, y(link.new!)];
                return (
                  <g
                    key={link.id}
                    class={`mapping-link ${link.kind} ${link.id === hovered ? "hovered" : ""}`}
                    data-link={link.id}
                    onMouseEnter={() => setHovered(link.id)}
                    onMouseLeave={() => setHovered((current) => (current === link.id ? null : current))}
                  >
                    <title>{describe(link)}</title>
                    {/* A wide transparent stroke under the visible one, so a
                        thin line is easy to hover. */}
                    <line class="hit" x1={x1} y1={y1} x2={x2} y2={y2} />
                    <line class="stroke" x1={x1} y1={y1} x2={x2} y2={y2} />
                  </g>
                );
              })}
            </svg>
          </div>
          <Axis side="new" slots={slots} start={start} active={active} />
        </div>
      </div>
    </div>
  );
}

/** One axis: each row in the window, its key and its row number. */
function Axis({
  side,
  slots,
  start,
  active,
}: {
  side: "old" | "new";
  slots: (Slot | undefined)[];
  start: number;
  active: Link | null;
}) {
  const highlight = active?.[side] ?? null;
  return (
    <div class={`mapping-axis ${side}`} aria-label={`${side} rows`}>
      <div class="mapping-window" style={{ top: start * ROW_HEIGHT }}>
        {slots.map((slot, index) => {
          const row = slot?.[side] ?? null;
          if (!row) return <div key={start + index} class="mapping-row" />;
          const key = (
            <span class="mapping-key">
              {row.key.map((value, i) => (
                <Fragment key={i}>
                  {i > 0 && ", "}
                  <ValueText value={value} />
                </Fragment>
              ))}
            </span>
          );
          const pos = <span class="mapping-pos">{row.pos}</span>;
          return (
            <div
              key={start + index}
              class={`mapping-row ${row.pos === highlight ? "hovered" : ""}`}
              data-status={row.status ?? undefined}
            >
              {side === "old" ? key : pos}
              {side === "old" ? pos : key}
            </div>
          );
        })}
      </div>
    </div>
  );
}

/**
 * Every line and stub with at least one end in the window, each once: a
 * line is found from its old row when that is in the window, and from its
 * new row otherwise. Sorted into draw order, positions breaking ties.
 */
function collectLinks(slots: (Slot | undefined)[]): Link[] {
  const links = new Map<string, Link>();
  for (const slot of slots) {
    const old = slot?.old;
    if (old?.status) {
      if (old.status === "dropped") {
        links.set(`d${old.pos}`, { id: `d${old.pos}`, kind: "dropped", old: old.pos, new: null, key: old.key });
      } else {
        for (const partner of old.partners) {
          const id = `${old.pos}-${partner}`;
          links.set(id, { id, kind: old.status as LinkKind, old: old.pos, new: partner, key: old.key });
        }
      }
    }
    const neu = slot?.new;
    if (neu?.status) {
      if (neu.status === "added") {
        links.set(`a${neu.pos}`, { id: `a${neu.pos}`, kind: "added", old: null, new: neu.pos, key: neu.key });
      } else {
        for (const partner of neu.partners) {
          const id = `${partner}-${neu.pos}`;
          if (!links.has(id)) {
            links.set(id, { id, kind: neu.status as LinkKind, old: partner, new: neu.pos, key: neu.key });
          }
        }
      }
    }
  }
  return [...links.values()].sort(
    (a, b) =>
      RANK[a.kind] - RANK[b.kind] ||
      (a.old ?? 0) - (b.old ?? 0) ||
      (a.new ?? 0) - (b.new ?? 0),
  );
}

const KIND_WORDS: Record<LinkKind, string> = {
  matched: "matched",
  moved: "moved",
  fanout: "fanout",
  added: "added: not in the old file",
  dropped: "dropped: not in the new file",
};

/** The hover text: the row's key, both positions, and its status. */
function describe(link: Link): string {
  const key = link.key.map((value) => value.text).join(", ");
  const old = link.old === null ? "not in old" : `old row ${link.old}`;
  const neu = link.new === null ? "not in new" : `new row ${link.new}`;
  return `${key}: ${old} → ${neu} (${KIND_WORDS[link.kind]})`;
}
