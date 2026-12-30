/** What differs on an Android phone. The records and rules are the same: they are in Rust. */
import { invoke } from "@tauri-apps/api/core";

export const onPhone = typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
/** Below this width a table is shown as cards and the menu moves to the bottom. The Windows window is never so narrow. */
export const narrow = () => typeof window.matchMedia === "function" && window.matchMedia("(max-width: 720px)").matches;

/** Prints the open page. Windows does it from the page; a phone needs its print service. */
export async function printPage(title: string) {
  // Windows offers the title as the file name when saving as PDF.
  const before = document.title;
  document.title = title;
  try {
    if (!onPhone) { window.print(); return; }
    await invoke("print_page", { title });
    // The phone reads the page while its print window is open, and says nothing when it is done.
    await new Promise<void>((done) => { const back = () => { if (document.visibilityState === "visible") { clearTimeout(timer); document.removeEventListener("visibilitychange", back); done(); } }; const timer = setTimeout(back, 60_000); document.addEventListener("visibilitychange", back); });
  } finally { document.title = before; }
}
/** Offers a file that the program made to WhatsApp, Drive, email and the like. */
export const shareFile = (path: string) => invoke<void>("share_file", { path });

/** Gives every cell the heading of its column, so that a row reads as a card. */
function labelTables(root: ParentNode) {
  for (const table of root.querySelectorAll("table")) {
    const heads = [...(table.tHead?.rows[table.tHead.rows.length - 1]?.cells ?? [])].map((cell) => cell.textContent?.trim() ?? "");
    for (const row of table.querySelectorAll<HTMLTableRowElement>("tbody tr, tfoot tr")) {
      let column = 0;
      for (const cell of row.cells) {
        const label = cell.colSpan > 1 ? "" : heads[column] ?? "";
        if (cell.dataset.label !== label) cell.dataset.label = label;
        column += cell.colSpan;
      }
    }
  }
}
export function watchTables(root: HTMLElement = document.body) {
  if (!narrow()) return;
  labelTables(root);
  new MutationObserver(() => labelTables(root)).observe(root, { childList: true, subtree: true });
}
