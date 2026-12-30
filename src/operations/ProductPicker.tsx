import { useId, useState } from "react";
import type { ProductOption } from "./api";
import { t } from "../i18n";

const labelOf = (product: ProductOption) => `${product.sku} · ${product.name}`;

/** Type to search by SKU or name, or scan a barcode; suitable for catalogues too long for a menu. */
export function ProductPicker({ label, options, value, onChange }: { label: string; options: ProductOption[]; value: ProductOption | null; onChange: (product: ProductOption | null) => void }) {
  const list = useId();
  const [text, setText] = useState(value ? labelOf(value) : "");
  function change(next: string) {
    setText(next);
    const typed = next.trim().toLowerCase();
    const match = options.find((product) => labelOf(product).toLowerCase() === typed) ?? options.find((product) => product.sku.toLowerCase() === typed)
      ?? (typed ? options.find((product) => product.units.some((unit) => unit.barcode?.toLowerCase() === typed)) : undefined) ?? null;
    if (match?.id !== value?.id) onChange(match);
  }
  return <><input aria-label={label} list={list} value={text} placeholder={t("Type a name or SKU…")} autoComplete="off" onChange={(event) => change(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter") event.preventDefault(); }} />
    <datalist id={list}>{options.map((product) => <option key={product.id} value={labelOf(product)} />)}</datalist></>;
}
