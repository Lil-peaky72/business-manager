import { useContext, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ReceiptText } from "lucide-react";
import { Letterhead } from "../print";
import { Dialog, Segmented, longDate } from "../ui";
import { methodName } from "./shared";
import type { Sale } from "./api";
import { t } from "../i18n";

type Width = "80" | "58";
const REMEMBERED = "receipt-width";
function remembered(): Width { try { return localStorage.getItem(REMEMBERED) === "58" ? "58" : "80"; } catch { return "80"; } }

/** Prints a narrow receipt on the roll of a small printer. */
export function ReceiptButton({ sale }: { sale: Sale }) {
  const [open, setOpen] = useState(false);
  const [width, setWidth] = useState<Width>(remembered);
  const paper = useRef<HTMLDivElement>(null);
  function choose(next: Width) { setWidth(next); try { localStorage.setItem(REMEMBERED, next); } catch { /* only a convenience */ } }
  function print() {
    if (!paper.current) return;
    // A roll has no pages: the paper is as long as the receipt.
    const pixelsPerMm = 96 / 25.4;
    const length = Math.ceil(paper.current.scrollHeight / pixelsPerMm) + 8;
    const page = new CSSStyleSheet();
    page.replaceSync(`@page { size: ${width}mm ${Math.max(length, 60)}mm; margin: 0; }`);
    const [sheets, title] = [document.adoptedStyleSheets, document.title];
    document.adoptedStyleSheets = [...sheets, page];
    document.body.classList.add("printing-receipt");
    document.title = `Receipt ${sale.number ?? ""}`;
    window.print();
    document.title = title;
    document.body.classList.remove("printing-receipt");
    document.adoptedStyleSheets = sheets;
  }
  return <><button type="button" className="button secondary no-print" onClick={() => setOpen(true)}><ReceiptText size={16} aria-hidden="true" />{" "}{t("Receipt")}</button>
    {open && <Dialog label={t("Print receipt")} onClose={() => setOpen(false)} className="receipt-dialog"><div className="form-stack"><div><h3>{t("Print receipt")}</h3><p>{t("For a small receipt printer. Choose that printer in the next window.")}</p></div>
      <Segmented label={t("Paper width")} options={[["80", t("80 mm paper")], ["58", t("58 mm paper")]]} value={width} onChange={choose} />
      <div className="receipt-preview"><Receipt sale={sale} width={width} /></div>
      <div className="form-actions"><button type="button" className="button secondary" onClick={() => setOpen(false)}>{t("Close")}</button><button type="button" className="button primary" autoFocus onClick={print}>{t("Print")}</button></div></div></Dialog>}
    {open && createPortal(<div className="receipt-paper" aria-hidden="true"><div ref={paper}><Receipt sale={sale} width={width} /></div></div>, document.body)}</>;
}

export function Receipt({ sale, width }: { sale: Sale; width: Width }) {
  const head = useContext(Letterhead);
  const paid = sale.payments.filter((payment) => payment.direction === "in" && !payment.isReversed);
  return <div className={`receipt w${width}`}>
    <header><strong>{head?.business.name}</strong>{[head?.business.address, head?.business.phone].filter(Boolean).map((text) => <span key={text}>{text}</span>)}{head?.business.taxNumber && <span>{t("TIN {0}", head.business.taxNumber)}</span>}</header>
    <dl><div><dt>{t("Number")}</dt><dd>{sale.number}</dd></div><div><dt>{t("Date")}</dt><dd>{longDate(sale.businessDate)}</dd></div><div><dt>{t("Customer")}</dt><dd>{sale.customerName ?? t("Walk-in customer")}</dd></div><div><dt>{t("Served by")}</dt><dd>{sale.postedByName ?? sale.createdByName}</dd></div></dl>
    <ul>{sale.lines.map((line) => <li key={line.id}><span>{line.productName}</span><div><span>{line.quantity} {line.unitName} × {line.unitPrice}{line.discount !== "0" && ` − ${line.discount}`}</span><b>{line.total}</b></div></li>)}</ul>
    <dl className="receipt-sum">{sale.discount !== "0" && <div><dt>{t("Discount given")}</dt><dd>{sale.discount}</dd></div>}<div className="grand"><dt>{t("Total {0}", sale.currency)}</dt><dd>{sale.total}</dd></div>
      {paid.map((payment) => <div key={payment.id}><dt>{methodName(payment.method)}</dt><dd>{payment.allocations.find((part) => part.saleId === sale.id)?.amount ?? payment.amount}</dd></div>)}
      {sale.returned !== "0" && <div><dt>{t("Returned")}</dt><dd>{sale.returned}</dd></div>}{sale.outstanding !== "0" && <div><dt>{t("Still owed")}</dt><dd>{sale.outstanding}</dd></div>}</dl>
    <footer><span>{t("Thank you. Asante.")}</span><span>{t("Internal record. Not a fiscal receipt or a tax invoice.")}</span></footer>
  </div>;
}
