import { createContext, useContext } from "react";
import { Printer } from "lucide-react";
import type { BusinessDetails } from "./operations/api";
import { longDate } from "./ui";
import { t } from "./i18n";

/** Whose records these are, for printed pages. */
export const Letterhead = createContext<{ business: BusinessDetails; today: string } | null>(null);

/** Prints the page that is open. Menus, buttons and search are left out by styles.css. */
export function PrintButton({ title }: { title: string }) {
  function print() {
    // Windows offers the title as the file name when saving as PDF.
    const before = document.title;
    document.title = title;
    window.print();
    document.title = before;
  }
  return <button type="button" className="button secondary no-print" onClick={print}><Printer size={16} aria-hidden="true" />{" "}{t("Print")}</button>;
}
/** Seen only on paper. The note keeps an internal record from passing as a fiscal document. */
export function PrintHeader() {
  const head = useContext(Letterhead);
  if (!head) return null;
  const { business, today } = head;
  return <div className="print-header"><div><strong>{business.name}</strong><span>{[business.address, business.phone, business.email].filter(Boolean).join(" · ")}</span>{business.taxNumber && <span>{t("TIN {0}", business.taxNumber)}</span>}</div><div><span>{t("Printed {0}", longDate(today))}</span><span>{t("Internal record. Not a fiscal receipt or a tax invoice.")}</span></div></div>;
}
