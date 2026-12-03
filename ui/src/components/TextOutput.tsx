import { useEffect, useState } from "preact/hooks";

const STORAGE_KEY = "dd-text-output-open";

function remembered(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === "open";
  } catch {
    return false;
  }
}

function remember(open: boolean) {
  try {
    if (open) localStorage.setItem(STORAGE_KEY, "open");
    else localStorage.removeItem(STORAGE_KEY);
  } catch {}
}

/**
 * The CLI's text output, verbatim: the server renders it with the same
 * formatter, so the two cannot drift. Collapsed by default; whether it is
 * open is remembered per viewer.
 */
export function TextOutput({ text }: { text: string }) {
  const [open, setOpen] = useState(remembered);
  const [copied, setCopied] = useState(false);
  const lines = text === "" ? 0 : text.split("\n").length;
  const canCopy = typeof navigator !== "undefined" && !!navigator.clipboard?.writeText;

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);

  const copy = () => {
    if (!canCopy) return;
    navigator.clipboard.writeText(text).then(
      () => setCopied(true),
      () => {},
    );
  };

  return (
    <details
      class="text-output"
      open={open}
      onToggle={(event) => {
        const now = (event.currentTarget as HTMLDetailsElement).open;
        setOpen(now);
        remember(now);
      }}
    >
      <summary>
        Text output ({lines} {lines === 1 ? "line" : "lines"})
      </summary>
      <div class="text-output-body">
        <pre>{text}</pre>
        {canCopy && (
          <button type="button" class="copy" onClick={copy}>
            {copied ? "Copied" : "Copy"}
          </button>
        )}
      </div>
    </details>
  );
}
