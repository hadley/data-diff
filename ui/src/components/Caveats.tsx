import type { SessionSummary } from "../types";

/**
 * What to know before reading the findings: how rows were matched, what went
 * wrong, and whether the row and cell findings are credible. Visible in every
 * view; a declared key with nothing wrong stays quiet.
 */
export function Caveats({ summary }: { summary: SessionSummary }) {
  const key = summary.key_positional ? "row position" : summary.key_columns.join(", ");
  const detail = summary.key_overlap === null ? "" : `, overlap ${summary.key_overlap}`;
  return (
    <section class="caveats" aria-label="caveats">
      <p class={summary.key_basis === "declared" ? "key-line" : "key-line warn"}>
        Key: <strong>{key}</strong> ({summary.key_basis}
        {detail})
      </p>
      {summary.regenerated && (
        <p class="warn">
          Most data differs under this {summary.key_basis === "guessed" ? "guessed" : "fallback"} key.
          Row and cell findings may not describe real edits.
        </p>
      )}
      {summary.problems.length > 0 && (
        <ul class="problems">
          {summary.problems.map((problem, index) => (
            <li key={index}>{problem}</li>
          ))}
        </ul>
      )}
    </section>
  );
}
