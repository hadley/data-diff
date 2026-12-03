import { cleanup, fireEvent, render, screen, within } from "@testing-library/preact";
import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(cleanup);
import type { Page, SessionSummary } from "../types";
import { Caveats } from "./Caveats";
import { ProcrustesView } from "./ProcrustesView";
import { BAND_WIDTH, RowMappingView } from "./RowMappingView";
import { Sidebar, viewApplies } from "./Sidebar";
import { SideBySideView } from "./SideBySideView";
import { Swatch } from "./Swatch";
import { TextOutput } from "./TextOutput";
import { Toggle } from "./Toggle";
import { changeDelta, ChangeTooltip, ValueText } from "./ValueText";
import { ROW_HEIGHT, usePages, VirtualTable } from "./VirtualTable";

describe("ValueText", () => {
  it("keeps null, NaN, and the empty string visibly distinct", () => {
    render(
      <>
        <ValueText value={{ kind: "null", text: "null" }} />
        <ValueText value={{ kind: "double", text: "NaN" }} />
        <ValueText value={{ kind: "string", text: "" }} />
      </>,
    );
    expect(document.querySelector(".value.null")).not.toBeNull();
    expect(document.querySelector(".value.nan")).not.toBeNull();
    expect(document.querySelector(".value.empty")).not.toBeNull();
  });
});

describe("changeDelta", () => {
  it("formats the signed difference for numerics, null otherwise", () => {
    expect(changeDelta({ kind: "double", text: "9.99" }, { kind: "double", text: "12.99" })).toBe(
      "+3",
    );
    expect(changeDelta({ kind: "int64", text: "10" }, { kind: "int64", text: "7" })).toBe("-3");
    // No difference across non-numeric kinds, or when a side is NaN.
    expect(
      changeDelta({ kind: "string", text: "A-100" }, { kind: "string", text: "A-100X" }),
    ).toBeNull();
    expect(changeDelta({ kind: "double", text: "NaN" }, { kind: "double", text: "1.00" })).toBeNull();
  });
});

describe("ChangeTooltip", () => {
  it("renders both sides and the difference as a hover tooltip", () => {
    render(
      <ChangeTooltip
        old={{ kind: "double", text: "9.99" }}
        newValue={{ kind: "double", text: "12.99" }}
      >
        <ValueText value={{ kind: "double", text: "9.99" }} />
      </ChangeTooltip>,
    );
    const tip = document.querySelector(".tip")!;
    expect(tip.getAttribute("role")).toBe("tooltip");
    expect(tip.querySelector(".tip-values")!.textContent).toBe("9.99→12.99");
    expect(tip.querySelector(".tip-delta")!.textContent).toBe("Δ +3");
  });

  it("omits the difference line for non-numeric values", () => {
    render(
      <ChangeTooltip
        old={{ kind: "string", text: "A-100" }}
        newValue={{ kind: "string", text: "A-100X" }}
      >
        <ValueText value={{ kind: "string", text: "A-100" }} />
      </ChangeTooltip>,
    );
    expect(document.querySelector(".tip-delta")).toBeNull();
  });
});

describe("Swatch", () => {
  it("renders the three change kinds", () => {
    render(
      <>
        <Swatch kind="added" />
        <Swatch kind="edited" />
        <Swatch kind="deleted" />
      </>,
    );
    expect(document.querySelector(".swatch.added")).not.toBeNull();
    expect(document.querySelector(".swatch.edited")).not.toBeNull();
    expect(document.querySelector(".swatch.deleted")).not.toBeNull();
  });
});

describe("Toggle", () => {
  it("renders both states as segments and reports clicks", () => {
    const clicks: boolean[] = [];
    const { rerender } = render(
      <Toggle off="changed rows" on="all rows" checked={false} onChange={(v) => clicks.push(v)} />,
    );
    const [changed, all] = screen.getAllByRole("button");
    expect(changed.className).toBe("on");
    expect(all.className).toBe("");
    // The raised segment is the pressed one, for readers that cannot see it.
    expect(changed.getAttribute("aria-pressed")).toBe("true");
    expect(all.getAttribute("aria-pressed")).toBe("false");

    fireEvent.click(all);
    expect(clicks).toEqual([true]);

    rerender(
      <Toggle off="changed rows" on="all rows" checked={true} onChange={(v) => clicks.push(v)} />,
    );
    const segments = screen.getAllByRole("button");
    expect(segments[1].className).toBe("on");
    expect(segments[1].getAttribute("aria-pressed")).toBe("true");
    expect(segments[0].getAttribute("aria-pressed")).toBe("false");

    // Clicking the active segment flips to the other state.
    fireEvent.click(segments[1]);
    expect(clicks).toEqual([true, false]);
  });
});

function summary(overrides: Partial<SessionSummary>): SessionSummary {
  return {
    old_path: "old.parquet",
    new_path: "new.parquet",
    cells: 0,
    optimal: true,
    cover_columns: 0,
    cover_rows: 0,
    added_rows: 0,
    dropped_rows: 0,
    moved_rows: 0,
    moved_columns: 0,
    fanout_groups: 0,
    key_columns: ["id"],
    key_basis: "declared",
    key_positional: false,
    key_overlap: null,
    problems: [],
    regenerated: false,
    schema: [],
    text_output: "table_key([id], basis: declared)\nno_changes()",
    ...overrides,
  };
}

describe("Caveats", () => {
  it("stays quiet for a declared key with nothing wrong", () => {
    const { container } = render(<Caveats summary={summary({})} />);
    expect(container.textContent).toBe("Key: id (declared)");
    expect(container.querySelector(".warn")).toBeNull();
  });

  it("flags a guessed key with its overlap", () => {
    const { container } = render(
      <Caveats summary={summary({ key_basis: "guessed", key_overlap: "1.00" })} />,
    );
    expect(container.querySelector(".warn")?.textContent).toBe("Key: id (guessed, overlap 1.00)");
  });

  it("names row position, lists problems, and warns of a regeneration", () => {
    const { container } = render(
      <Caveats
        summary={summary({
          key_basis: "fallback",
          key_positional: true,
          key_columns: ["row"],
          problems: ["key_invalid(nope, reason: missing)", "incomplete_summary()"],
          regenerated: true,
        })}
      />,
    );
    expect(container.textContent).toContain("Key: row position (fallback)");
    expect(container.textContent).toContain("may not describe real edits");
    expect(screen.getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "key_invalid(nope, reason: missing)",
      "incomplete_summary()",
    ]);
  });
});

describe("Sidebar", () => {
  it("lists every view in a fixed order, greying out the ones that don't apply", () => {
    render(
      <Sidebar
        summary={summary({ cells: 87, cover_columns: 3, added_rows: 12 })}
        selection={{ view: "cells" }}
        onSelect={() => {}}
      />,
    );
    const labels = [...document.querySelectorAll(".sidebar > * .entry-label, .sidebar > .entry > .entry-label")]
      .map((label) => label.textContent);
    expect(labels).toEqual([
      "Schema",
      "Columns edited",
      "Rows edited",
      "Rows added",
      "Rows dropped",
      "Rows moved",
      "Procrustes view",
      "Row mapping",
      "Side by side",
      "Fanout",
      "Cells edited",
    ]);
    expect(screen.getByText("Columns edited").nextSibling?.textContent).toBe("3");
    expect(screen.getByText("Cells edited").nextSibling?.textContent).toBe("87");
    expect(screen.getByText("Rows added").nextSibling?.textContent).toBe("12");
    // Empty categories are shown, greyed, with a count of zero.
    const moved = screen.getByText("Rows moved").closest("button")!;
    expect(moved.classList.contains("unavailable")).toBe(true);
    expect(moved.getAttribute("aria-disabled")).toBe("true");
    expect(moved.textContent).toContain("0");
    for (const label of ["Rows edited", "Rows dropped", "Fanout"]) {
      expect(screen.getByText(label).closest("button")!.getAttribute("aria-disabled")).toBe("true");
    }
  });

  it("gives a greyed entry a reason, announced and not selectable", () => {
    const selections: unknown[] = [];
    render(
      <Sidebar
        summary={summary({ cells: 87 })}
        selection={{ view: "schema" }}
        onSelect={(s) => selections.push(s)}
      />,
    );
    const moved = screen.getByText("Rows moved").closest("button")!;
    const reason = document.getElementById(moved.getAttribute("aria-describedby")!)!;
    expect(reason.textContent).toBe("No rows moved");
    expect(reason.getAttribute("role")).toBe("tooltip");
    // It stays focusable so keyboard users can reach its reason.
    expect(moved.hasAttribute("disabled")).toBe(false);
    fireEvent.click(moved);
    expect(selections).toEqual([]);
  });

  it("keeps the schema selectable even when nothing changed", () => {
    const selections: unknown[] = [];
    render(
      <Sidebar summary={summary({})} selection={{ view: "cells" }} onSelect={(s) => selections.push(s)} />,
    );
    const schema = screen.getByText("Schema").closest("button")!;
    expect(schema.hasAttribute("aria-disabled")).toBe(false);
    expect(schema.textContent).toBe("Schema0");
    fireEvent.click(schema);
    expect(selections).toEqual([{ view: "schema" }]);
    // Everything else is greyed but the side-by-side view of the inputs.
    expect(document.querySelectorAll(".entry.unavailable").length).toBe(9);
  });

  it("greys out the row mapping when no row left its place, or rows pair by position", () => {
    const reasonOf = (overrides: Partial<SessionSummary>) => {
      cleanup();
      render(<Sidebar summary={summary(overrides)} selection={{ view: "schema" }} onSelect={() => {}} />);
      const entry = screen.getByText("Row mapping").closest("button")!;
      const id = entry.getAttribute("aria-describedby");
      return id === null ? null : document.getElementById(id)!.textContent;
    };
    // Edits alone leave every row where it was.
    const edits = { cells: 4, cover_rows: 2, cover_columns: 1 };
    expect(viewApplies(summary(edits), "row-mapping")).toBe(false);
    expect(reasonOf(edits)).toBe("Every row is in its original position");
    // Moves, additions, drops and fanouts each make it apply.
    for (const field of ["moved_rows", "added_rows", "dropped_rows", "fanout_groups"] as const) {
      expect(viewApplies(summary({ [field]: 1 }), "row-mapping")).toBe(true);
    }
    expect(reasonOf({ added_rows: 2 })).toBe(null);
    // Under a positional key every line would be level.
    const positional = { added_rows: 2, key_positional: true };
    expect(viewApplies(summary(positional), "row-mapping")).toBe(false);
    expect(reasonOf(positional)).toBe("Rows are matched by position");
  });

  it("never greys out the side-by-side view, which shows no count", () => {
    for (const overrides of [{}, { regenerated: true }, { key_positional: true }]) {
      expect(viewApplies(summary(overrides), "side-by-side")).toBe(true);
    }
    const selections: unknown[] = [];
    render(
      <Sidebar summary={summary({})} selection={{ view: "schema" }} onSelect={(s) => selections.push(s)} />,
    );
    const entry = screen.getByText("Side by side").closest("button")!;
    expect(entry.classList.contains("unavailable")).toBe(false);
    expect(entry.getAttribute("aria-disabled")).toBe(null);
    expect(entry.textContent).toBe("Side by side");
    fireEvent.click(entry);
    expect(selections).toEqual([{ view: "side-by-side" }]);
  });

  it("reports selections", () => {
    const selections: unknown[] = [];
    render(
      <Sidebar
        summary={summary({ cells: 87, cover_rows: 2 })}
        selection={{ view: "schema" }}
        onSelect={(s) => selections.push(s)}
      />,
    );
    fireEvent.click(screen.getByText("Cells edited"));
    fireEvent.click(screen.getByText("Rows edited"));
    expect(selections).toEqual([{ view: "cells" }, { view: "edited", group: null }]);
  });

  it("decides which views apply from their counts", () => {
    const s = summary({ moved_rows: 4 });
    expect(viewApplies(s, "schema")).toBe(true);
    expect(viewApplies(s, "moved")).toBe(true);
    expect(viewApplies(s, "added")).toBe(false);
    expect(viewApplies(summary({}), "schema")).toBe(true);
  });

  it("offers the Procrustes view for any reordering, columns alone included", () => {
    expect(viewApplies(summary({ moved_rows: 2 }), "procrustes")).toBe(true);
    expect(viewApplies(summary({ moved_columns: 1 }), "procrustes")).toBe(true);
    expect(viewApplies(summary({ cells: 5 }), "procrustes")).toBe(false);
    render(
      <Sidebar summary={summary({ moved_columns: 1 })} selection={{ view: "schema" }} onSelect={() => {}} />,
    );
    const entry = screen.getByText("Procrustes view").closest("button")!;
    expect(entry.getAttribute("aria-disabled")).toBe(null);
    expect(entry.textContent).toContain("1");
    // The rows-moved list stays greyed: no row moved.
    expect(screen.getByText("Rows moved").closest("button")!.getAttribute("aria-disabled")).toBe("true");
  });

  it("expands rows edited into one sub-entry per group", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() =>
        Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              groups: [
                { columns: ["a", "b"], rows: 4 },
                { columns: ["c"], rows: 1 },
              ],
            }),
        }),
      ),
    );
    const selections: unknown[] = [];
    render(
      <Sidebar
        summary={summary({ cover_rows: 5 })}
        selection={{ view: "schema" }}
        onSelect={(s) => selections.push(s)}
      />,
    );
    const entry = await screen.findByText("a, b");
    expect(screen.getByText("c")).toBeTruthy();
    fireEvent.click(entry);
    expect(selections).toEqual([{ view: "edited", group: 0 }]);
    vi.unstubAllGlobals();
  });

  it("expands columns into one sub-entry per shared-row-set group", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() =>
        Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              groups: [{ columns: ["price", "cost"], rows: 3 }],
            }),
        }),
      ),
    );
    const selections: unknown[] = [];
    render(
      <Sidebar
        summary={summary({ cover_columns: 3 })}
        selection={{ view: "schema" }}
        onSelect={(s) => selections.push(s)}
      />,
    );
    const entry = await screen.findByText("price, cost");
    expect(entry.nextSibling?.textContent).toBe("3");
    fireEvent.click(entry);
    expect(selections).toEqual([{ view: "columns", group: 0 }]);
    // The parent entry still selects every edited column.
    fireEvent.click(screen.getByText("Columns edited"));
    expect(selections[1]).toEqual({ view: "columns", group: null });
    vi.unstubAllGlobals();
  });
});

describe("ProcrustesView", () => {
  const value = (text: string) => ({ kind: "string", text });
  const data = (rowsWithheld: boolean) => ({
    columns: [
      { name: "full_name", old_name: "name", status: "identity", old_pos: 2, new_pos: 3, moved: false, basis: "exact" },
      { name: "city", old_name: null, status: "identity", old_pos: 3, new_pos: 2, moved: true, basis: null },
      { name: "email", old_name: null, status: "added", old_pos: null, new_pos: 4, moved: false, basis: null },
    ],
    rows: {
      items: rowsWithheld
        ? []
        : [
            {
              status: "matched",
              old_pos: 1,
              new_pos: 2,
              moved: true,
              key: [value("a")],
              cells: [
                { old: value("ann"), new: value("ann"), changed: false },
                { old: value("oslo"), new: value("rome"), changed: true },
                { old: null, new: value("a@"), changed: false },
              ],
            },
            {
              status: "dropped",
              old_pos: 2,
              new_pos: null,
              moved: false,
              key: [value("b")],
              cells: [
                { old: value("bob"), new: null, changed: false },
                { old: value("kyiv"), new: null, changed: false },
                { old: null, new: null, changed: false },
              ],
            },
          ],
      total: rowsWithheld ? 0 : 2,
      page: 0,
      page_size: 50,
    },
    rows_withheld: rowsWithheld,
  });

  function stub(rowsWithheld: boolean) {
    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve(data(rowsWithheld)) })),
    );
  }

  it("marks moves, renames, and added columns, showing the chosen side", async () => {
    stub(false);
    const { rerender } = render(<ProcrustesView keyColumns={["id"]} side="old" />);
    expect(await screen.findByText("↕ 1 → 2")).toBeTruthy();
    expect(screen.getByText("name → full_name")).toBeTruthy();
    expect(screen.getByText(/↕ 3 → 2/)).toBeTruthy();
    expect(screen.getByText("email").className).toContain("added");
    // The old side: the old values, an absent added column shown as a dash.
    // (The changed cell's tooltip holds both sides; its shown value leads.)
    const changed = () => document.querySelector("td.changed")!.textContent!;
    expect(changed().startsWith("oslo")).toBe(true);
    // The new side realigned onto the same coordinates: only the change moves.
    rerender(<ProcrustesView keyColumns={["id"]} side="new" />);
    expect(changed().startsWith("rome")).toBe(true);
    expect(screen.getAllByText("ann").length).toBeGreaterThan(0);
    // A dropped row has no new side.
    expect(screen.getAllByText("—").length).toBeGreaterThan(0);
    vi.unstubAllGlobals();
  });

  it("explains withheld rows on a regenerated table", async () => {
    stub(true);
    render(<ProcrustesView keyColumns={["id"]} side="old" />);
    expect(await screen.findByRole("note")).toBeTruthy();
    vi.unstubAllGlobals();
  });
});

describe("SideBySideView", () => {
  const value = (text: string) => ({ kind: "string", text });
  const data = (side: string, withheld: boolean) =>
    side === "old"
      ? {
          side,
          columns: [
            { name: "id", source_type: "Int64" },
            { name: "price", source_type: "Int64" },
            { name: "cost", source_type: "Int64" },
          ],
          rows: {
            items: [
              { pos: 1, status: withheld ? null : "moved", values: [value("1"), value("10"), value("1000")] },
              { pos: 2, status: withheld ? null : "dropped", values: [value("2"), value("20"), value("2000")] },
            ],
            total: 2,
            page: 0,
            page_size: 50,
          },
          statuses_withheld: withheld,
        }
      : {
          side,
          columns: [
            { name: "id", source_type: "Int64" },
            { name: "cost", source_type: "Utf8" },
          ],
          rows: {
            items: [
              { pos: 1, status: withheld ? null : "added", values: [value("9"), value("ninety")] },
              { pos: 2, status: withheld ? null : "matched", values: [value("1"), value("ten")] },
              { pos: 3, status: withheld ? null : "moved", values: [value("2"), value("twenty")] },
            ],
            total: 3,
            page: 0,
            page_size: 50,
          },
          statuses_withheld: withheld,
        };

  function stub(withheld: boolean) {
    vi.stubGlobal(
      "fetch",
      vi.fn((url: string) => {
        const side = new URL(url, "http://localhost").searchParams.get("side")!;
        return Promise.resolve({ ok: true, json: () => Promise.resolve(data(side, withheld)) });
      }),
    );
  }

  it("shows each file under its own path with its own column headers", async () => {
    stub(false);
    render(<SideBySideView oldPath="a/old.parquet" newPath="b/new.parquet" />);
    const oldPane = screen.getByRole("region", { name: "old file" });
    const newPane = screen.getByRole("region", { name: "new file" });
    expect(oldPane.textContent).toContain("a/old.parquet");
    expect(newPane.textContent).toContain("b/new.parquet");
    expect(await within(newPane).findByText("ninety")).toBeTruthy();
    expect(await within(oldPane).findByText("1000")).toBeTruthy();
    const heads = (pane: HTMLElement) =>
      [...pane.querySelectorAll("thead th")].map((th) => th.firstChild?.textContent?.trim());
    expect(heads(oldPane)).toEqual(["#", "id", "price", "cost"]);
    expect(heads(newPane)).toEqual(["#", "id", "cost"]);
    expect(within(newPane).getByText("Utf8")).toBeTruthy();
    // Statuses sit by the row number; values are never marked.
    const status = (pane: HTMLElement) =>
      [...pane.querySelectorAll("tbody .row-status")].map((s) => s.getAttribute("data-status"));
    expect(status(oldPane)).toEqual(["moved", "dropped"]);
    expect(status(newPane)).toEqual(["added", "matched", "moved"]);
    expect(oldPane.querySelector("tbody .swatch.deleted")).toBeTruthy();
    expect(newPane.querySelector("tbody .swatch.added")).toBeTruthy();
    expect(document.querySelector("td.changed, td.added, td.deleted")).toBe(null);
    expect(screen.queryByRole("note")).toBe(null);
    vi.unstubAllGlobals();
  });

  it("explains withheld statuses on a regenerated table, still showing the rows", async () => {
    stub(true);
    render(<SideBySideView oldPath="old.parquet" newPath="new.parquet" />);
    expect(await screen.findByRole("note")).toBeTruthy();
    expect(await screen.findByText("twenty")).toBeTruthy();
    expect(document.querySelectorAll("tbody .row-status[data-status]").length).toBe(0);
    vi.unstubAllGlobals();
  });
});

describe("RowMappingView", () => {
  const key = (text: string) => [{ kind: "int64", text }];
  type Row = { pos: number; key: { kind: string; text: string }[]; status: string | null; partners: number[] };

  /**
   * A stub server over whole axes: each request gets the rows in its window.
   * By default, order-edit's shape: old row 5 moves to the top, the other
   * four shift down by one, new row 6 is appended; old row 6 is dropped in
   * a sixth-row variant below.
   */
  function stub(old: Row[], neu: Row[], withheld = false) {
    const requests: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn((url: string) => {
        requests.push(url);
        const params = new URL(url, "http://localhost").searchParams;
        const height = Math.max(old.length, neu.length);
        const to = Math.min(Number(params.get("to")), height);
        const from = Math.min(Number(params.get("from")), to);
        const inWindow = (row: Row) => row.pos - 1 >= from && row.pos - 1 < to;
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              from,
              to,
              old_rows: old.length,
              new_rows: neu.length,
              old: old.filter(inWindow),
              new: neu.filter(inWindow),
              links_withheld: withheld,
            }),
        });
      }),
    );
    return requests;
  }

  const orderEdit = () => {
    const old: Row[] = [101, 102, 103, 104].map((id, i) => ({
      pos: i + 1,
      key: key(String(id)),
      status: "matched",
      partners: [i + 2],
    }));
    old.push({ pos: 5, key: key("105"), status: "moved", partners: [1] });
    old.push({ pos: 6, key: key("107"), status: "dropped", partners: [] });
    const neu: Row[] = [{ pos: 1, key: key("105"), status: "moved", partners: [5] }];
    [101, 102, 103, 104].forEach((id, i) =>
      neu.push({ pos: i + 2, key: key(String(id)), status: "matched", partners: [i + 1] }),
    );
    neu.push({ pos: 6, key: key("106"), status: "added", partners: [] });
    return { old, neu };
  };

  const links = () => [...document.querySelectorAll(".mapping-link")];

  it("draws the move in the accent, on top of the rows it shifted", async () => {
    const { old, neu } = orderEdit();
    const requests = stub(old, neu);
    render(<RowMappingView keyColumns={["id"]} onlyMoved={false} />);
    expect(await screen.findByText("106")).toBeTruthy();
    expect(requests).toEqual(["/api/row-mapping?from=0&to=50"]);

    const kinds = links().map((link) => [...link.classList].find((c) => c !== "mapping-link"));
    // Four muted shifts first, then the stubs, the move last.
    expect(kinds).toEqual(["matched", "matched", "matched", "matched", "dropped", "added", "moved"]);
    const moved = links().at(-1)!;
    expect(moved.classList.contains("moved")).toBe(true);
    expect(moved.querySelector("title")!.textContent).toBe("105: old row 5 → new row 1 (moved)");
    const stroke = moved.querySelector("line.stroke")!;
    // From old row 5 to new row 1, across the band, row centres on one scale.
    expect(stroke.getAttribute("x1")).toBe("0");
    expect(stroke.getAttribute("x2")).toBe(String(BAND_WIDTH));
    expect(Number(stroke.getAttribute("y1"))).toBe(4 * ROW_HEIGHT + ROW_HEIGHT / 2);
    expect(Number(stroke.getAttribute("y2"))).toBe(ROW_HEIGHT / 2);
    // Each axis lists its own rows, key then number on the old side.
    const oldAxis = screen.getByLabelText("old rows");
    expect(oldAxis.querySelector(".mapping-row")!.textContent).toBe("1011");
    const newAxis = screen.getByLabelText("new rows");
    expect(newAxis.querySelector(".mapping-row")!.textContent).toBe("1105");
    expect(newAxis.querySelector(".mapping-row")!.getAttribute("data-status")).toBe("moved");
    expect(screen.queryByRole("note")).toBe(null);
    vi.unstubAllGlobals();
  });

  it("stubs an added row into the new axis and a dropped row off the old one", async () => {
    const { old, neu } = orderEdit();
    stub(old, neu);
    render(<RowMappingView keyColumns={["id"]} onlyMoved={false} />);
    await screen.findByText("106");
    const dropped = document.querySelector(".mapping-link.dropped line.stroke")!;
    expect(dropped.getAttribute("x1")).toBe("0");
    expect(Number(dropped.getAttribute("x2"))).toBeLessThan(BAND_WIDTH / 2);
    expect(dropped.getAttribute("y1")).toBe(dropped.getAttribute("y2"));
    expect(Number(dropped.getAttribute("y1"))).toBe(5 * ROW_HEIGHT + ROW_HEIGHT / 2);
    const added = document.querySelector(".mapping-link.added line.stroke")!;
    expect(added.getAttribute("x2")).toBe(String(BAND_WIDTH));
    expect(Number(added.getAttribute("x1"))).toBeGreaterThan(BAND_WIDTH / 2);
    expect(document.querySelector(".mapping-link.added title")!.textContent).toBe(
      "106: not in old → new row 6 (added: not in the old file)",
    );
    vi.unstubAllGlobals();
  });

  it("hides the shifted rows' lines when only moves are asked for", async () => {
    const { old, neu } = orderEdit();
    stub(old, neu);
    render(<RowMappingView keyColumns={["id"]} onlyMoved={true} />);
    await screen.findByText("106");
    const kinds = links().map((link) => [...link.classList].find((c) => c !== "mapping-link"));
    expect(kinds).toEqual(["dropped", "added", "moved"]);
    // The axes keep every row.
    expect(screen.getByLabelText("old rows").querySelectorAll(".mapping-row").length).toBe(6);
    vi.unstubAllGlobals();
  });

  it("highlights a hovered line and its two rows, drawing it last", async () => {
    const { old, neu } = orderEdit();
    stub(old, neu);
    render(<RowMappingView keyColumns={["id"]} onlyMoved={false} />);
    await screen.findByText("106");
    fireEvent.mouseEnter(document.querySelector('[data-link="1-2"]')!);
    const hovered = links().at(-1)!;
    expect(hovered.getAttribute("data-link")).toBe("1-2");
    expect(hovered.classList.contains("hovered")).toBe(true);
    const lit = [...document.querySelectorAll(".mapping-row.hovered")].map((row) => row.textContent);
    expect(lit).toEqual(["1011", "2101"]);
    fireEvent.mouseLeave(hovered);
    expect(document.querySelector(".mapping-link.hovered")).toBe(null);
    vi.unstubAllGlobals();
  });

  it("runs a line to an off-window partner out through the window's edge", async () => {
    // A 100-row table whose last row moved to the top: only the first
    // window renders, so the move's old end lies far below it.
    const old: Row[] = [];
    const neu: Row[] = [{ pos: 1, key: key("100"), status: "moved", partners: [100] }];
    for (let i = 1; i <= 100; i++) {
      old.push(
        i === 100
          ? { pos: 100, key: key("100"), status: "moved", partners: [1] }
          : { pos: i, key: key(String(i)), status: "matched", partners: [i + 1] },
      );
      if (i < 100) neu.push({ pos: i + 1, key: key(String(i)), status: "matched", partners: [i] });
    }
    stub(old, neu);
    render(<RowMappingView keyColumns={["id"]} onlyMoved={false} />);
    await vi.waitFor(() => expect(document.querySelector(".mapping-link.moved")).not.toBe(null));
    const svg = document.querySelector("svg.mapping-lines")!;
    const height = Number(svg.getAttribute("height"));
    expect(height).toBeGreaterThan(0);
    expect(height).toBeLessThan(100 * ROW_HEIGHT);
    // Old row 100 is outside the window, but the move is drawn from it.
    const moved = document.querySelector(".mapping-link.moved line.stroke")!;
    expect(Number(moved.getAttribute("y1"))).toBe(99 * ROW_HEIGHT + ROW_HEIGHT / 2);
    expect(Number(moved.getAttribute("y1"))).toBeGreaterThan(height);
    expect(Number(moved.getAttribute("y2"))).toBe(ROW_HEIGHT / 2);
    vi.unstubAllGlobals();
  });

  it("explains withheld links on a regenerated table, still showing both axes", async () => {
    const rows = (prefix: string): Row[] =>
      [1, 2].map((pos) => ({ pos, key: key(`${prefix}${pos}`), status: null, partners: [] }));
    stub(rows("1"), rows("2"), true);
    render(<RowMappingView keyColumns={["id"]} onlyMoved={false} />);
    expect(await screen.findByRole("note")).toBeTruthy();
    expect(await screen.findByText("22")).toBeTruthy();
    expect(links().length).toBe(0);
    vi.unstubAllGlobals();
  });
});

describe("VirtualTable", () => {
  it("renders only a window of the rows", () => {
    const ensured: [number, number][] = [];
    render(
      <VirtualTable
        total={1000}
        colSpan={1}
        ensure={(start, end) => ensured.push([start, end])}
        head={<tr><th>v</th></tr>}
        renderRow={(i) => (
          <tr key={i}>
            <td>row {i}</td>
          </tr>
        )}
      />,
    );
    // A small window around the top, not a thousand rows.
    expect(screen.getByText("row 0")).toBeTruthy();
    expect(screen.queryByText("row 999")).toBeNull();
    expect(document.querySelectorAll("tbody tr").length).toBeLessThan(50);
    expect(ensured[0]).toEqual([0, expect.any(Number)]);
  });

  it("moves the window on scroll", () => {
    const ensured: [number, number][] = [];
    render(
      <VirtualTable
        total={1000}
        colSpan={1}
        ensure={(start, end) => ensured.push([start, end])}
        head={<tr><th>v</th></tr>}
        renderRow={(i) => (
          <tr key={i}>
            <td>row {i}</td>
          </tr>
        )}
      />,
    );
    const scroller = document.querySelector(".table-scroll")!;
    Object.defineProperty(scroller, "scrollTop", { value: 100 * ROW_HEIGHT, configurable: true });
    Object.defineProperty(scroller, "clientHeight", { value: 10 * ROW_HEIGHT, configurable: true });
    fireEvent.scroll(scroller);
    expect(screen.getByText("row 100")).toBeTruthy();
    expect(ensured.at(-1)![0]).toBeGreaterThan(0);
  });
});

describe("usePages", () => {
  function Harness({
    fetcher,
    dep,
  }: {
    fetcher: (page: number, size: number) => Promise<Page<string>>;
    dep?: unknown;
  }) {
    const list = usePages(fetcher, [dep]);
    return (
      <VirtualTable
        total={list.total}
        colSpan={1}
        ensure={list.ensure}
        version={list.version}
        head={<tr><th>v</th></tr>}
        renderRow={(i) => (
          <tr key={i}>
            <td>{list.item(i) ?? ""}</td>
          </tr>
        )}
      />
    );
  }

  it("fetches pages as the window asks for them", async () => {
    const fetcher = vi.fn((page: number, size: number) =>
      Promise.resolve({
        items: Array.from({ length: size }, (_, i) => `value ${page * size + i}`),
        total: 120,
        page,
        page_size: size,
      }),
    );
    render(<Harness fetcher={fetcher} />);
    // The first page loads on mount and its rows render.
    expect(await screen.findByText("value 0")).toBeTruthy();
    expect(fetcher).toHaveBeenCalledWith(0, 50);
    expect(fetcher).toHaveBeenCalledTimes(1);

    // Scrolling into the next page fetches it.
    const scroller = document.querySelector(".table-scroll")!;
    Object.defineProperty(scroller, "scrollTop", { value: 60 * ROW_HEIGHT, configurable: true });
    Object.defineProperty(scroller, "clientHeight", { value: 10 * ROW_HEIGHT, configurable: true });
    fireEvent.scroll(scroller);
    expect(await screen.findByText("value 60")).toBeTruthy();
    expect(fetcher).toHaveBeenCalledWith(1, 50);
  });

  it("refetches the visible window when the deps change", async () => {
    // The by-key/by-column toggle's regression: the reset cache must reload
    // without waiting for a scroll.
    const fetcher = vi.fn((page: number, size: number) =>
      Promise.resolve({
        items: Array.from({ length: size }, (_, i) => `value ${page * size + i}`),
        total: 120,
        page,
        page_size: size,
      }),
    );
    const { rerender } = render(<Harness fetcher={fetcher} dep="key" />);
    expect(await screen.findByText("value 0")).toBeTruthy();
    const calls = fetcher.mock.calls.length;

    rerender(<Harness fetcher={fetcher} dep="column" />);
    await vi.waitFor(() => expect(fetcher.mock.calls.length).toBeGreaterThan(calls));
  });
});

describe("TextOutput", () => {
  const text =
    "hint_ignored(col_rename(value -> absent), missing: absent)\n----\ntable_key([id], basis: declared)\nno_changes()";

  afterEach(() => {
    vi.unstubAllGlobals();
    try {
      localStorage.clear();
    } catch {}
  });

  it("renders collapsed, counting the lines", () => {
    render(<TextOutput text={text} />);
    const details = document.querySelector("details.text-output") as HTMLDetailsElement;
    expect(details.open).toBe(false);
    expect(details.querySelector("summary")!.textContent).toBe("Text output (4 lines)");
  });

  it("shows every line verbatim when expanded", () => {
    render(<TextOutput text={text} />);
    const details = document.querySelector("details.text-output") as HTMLDetailsElement;
    fireEvent.click(details.querySelector("summary")!);
    expect(details.open).toBe(true);
    const shown = details.querySelector("pre")!.textContent!;
    expect(shown).toBe(text);
    expect(shown.split("\n")).toHaveLength(4);
  });

  it("copies the text to the clipboard", async () => {
    const writeText = vi.fn(() => Promise.resolve());
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
    render(<TextOutput text={text} />);
    fireEvent.click(screen.getByText("Copy"));
    expect(writeText).toHaveBeenCalledWith(text);
    expect(await screen.findByText("Copied")).not.toBeNull();
  });
});
