import { cleanup, fireEvent, render, screen } from "@testing-library/preact";
import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(cleanup);
import type { Page, SessionSummary } from "../types";
import { Caveats } from "./Caveats";
import { Sidebar } from "./Sidebar";
import { Swatch } from "./Swatch";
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
    fanout_groups: 0,
    key_columns: ["id"],
    key_basis: "declared",
    key_positional: false,
    key_overlap: null,
    problems: [],
    regenerated: false,
    schema: [],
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
  it("lists categories with counts and hides empty ones", () => {
    render(
      <Sidebar
        summary={summary({ cells: 87, cover_columns: 3, added_rows: 12 })}
        selection={{ view: "cells" }}
        onSelect={() => {}}
      />,
    );
    expect(screen.getByText("Schema")).toBeTruthy();
    expect(screen.getByText("Columns").nextSibling?.textContent).toBe("3");
    expect(screen.getByText("Cells").nextSibling?.textContent).toBe("87");
    expect(screen.getByText("Rows added").nextSibling?.textContent).toBe("12");
    // Empty categories are hidden.
    expect(screen.queryByText("Rows dropped")).toBeNull();
    expect(screen.queryByText("Rows moved")).toBeNull();
    expect(screen.queryByText("Fanout")).toBeNull();
    expect(screen.queryByText("Rows edited")).toBeNull();
  });

  it("reports selections", () => {
    const selections: unknown[] = [];
    render(
      <Sidebar
        summary={summary({ cells: 87 })}
        selection={{ view: "schema" }}
        onSelect={(s) => selections.push(s)}
      />,
    );
    fireEvent.click(screen.getByText("Cells"));
    expect(selections).toEqual([{ view: "cells" }]);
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
    fireEvent.click(screen.getByText("Columns"));
    expect(selections[1]).toEqual({ view: "columns", group: null });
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
