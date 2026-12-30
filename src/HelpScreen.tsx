import type { ScreenProps } from "./access";
import type { Route } from "./navigation";
import { PageIntro } from "./ui";

const steps: [string, string, string, Route][] = [
  ["Fill in your business profile", "Your location, phone and email appear on the dashboard.", "Open settings", { page: "settings" }],
  ["Add units and products", "Have a list already? Choose Import from Excel. Otherwise add units first, for example Piece and Carton, then products and how many pieces a carton holds.", "Open products", { page: "sales", tab: "products" }],
  ["Set your prices", "Each selling unit has a default price. You can add a lower price from a larger quantity.", "Open prices", { page: "sales", tab: "prices" }],
  ["Add a warehouse or shop", "Stock is always kept at a location.", "Open locations", { page: "inventory", tab: "locations" }],
  ["Record opening stock", "Enter what you have today, once for each product and location.", "Open stock", { page: "inventory" }],
  ["Enter old debts", "Open a customer or supplier and choose Add opening debt, or import them all from Excel.", "Open customers", { page: "customers" }],
  ["Set up backups", "Make your recovery code and choose a USB drive. Then a lost computer does not mean lost records.", "Set up backups", { page: "settings", tab: "backup" }],
  ["Make a sale", "Choose products and how the customer pays. Stock goes down by itself.", "New sale", { page: "sales", tab: "new" }],
];
const answers: [string, string][] = [
  ["I made a mistake. Can I edit it?", "Completed sales, payments and stock entries are never edited, so your history can be trusted. Record a return for a sale, reverse a payment from the sale's page, or reverse a stock entry under Inventory, Entries & approvals."],
  ["A customer wants to pay later.", "Add them under Customers, then allow credit in Credit terms. When selling, choose the customer and pick Part payment or On credit."],
  ["Why can I not sell a product?", "It needs a price today, a unit marked as sold in, and enough stock at the location you are selling from. The sale screen says which one is missing."],
  ["How do I buy stock from a supplier?", "Add the supplier under Purchasing. Make a purchase order and approve it. When the goods arrive, open the order and receive them. Then record the supplier's invoice, and pay it when it is due. Without an order you can receive goods directly under Deliveries."],
  ["How do my staff sign in?", "Add them under Employees, then choose Let sign in. Give them a username, a temporary password and one or more roles. They choose their own password the first time. What each role may do is set under Roles & Permissions."],
  ["Someone forgot their password.", "Staff: open Employees, choose Sign-in beside their name, and give them a new temporary password. Owner: on the sign-in page choose Forgot your password and type the recovery code you wrote on paper."],
  ["How do I count the cash?", "Under Cash & Expenses, Shifts & counts, open a shift with the cash in the drawer. When it ends, count again and close it. A difference needs a reason, and someone else accepts it."],
  ["How do I know what to buy?", "Open a product and fill in Buy again when stock falls to. Products at that level appear under Inventory, To buy again, and in the bell."],
  ["Which stock cost method is used?", "The owner chooses moving average or first in, first out (FIFO) under Business Settings, Stock cost. It affects profit and stock value in reports only."],
  ["Does it need the internet?", "No. Everything is stored on this computer in an encrypted database. The internet is only used to exchange records with your other branches, if you connect them, and to receive a renewed licence."],
  ["How do I back up?", "Business Settings, Backup & recovery. Make your recovery code and write it on paper, then choose a USB drive or another disk. After that a backup is made by itself every day. The backup and the code together bring everything back on any computer."],
  ["What happens when the licence ends?", "During the last month a notice appears every day when the program is opened, so the owner can download all information. After the last day the program closes for daily work. Nothing is deleted: the owner can still download everything, make a backup and enter a new licence."],
  ["How do I use a barcode scanner?", "Open a product and scan its code into the Barcode column, once for the piece and once for the carton. On New sale, scan into the box at the top: each scan adds one."],
  ["Can I print a receipt?", "Open the sale and choose Receipt for a small 80 mm or 58 mm printer. You can also print sales, orders, statements and reports. They are your internal records. They are not fiscal receipts or tax invoices."],
];

export function HelpScreen({ go, appVersion }: ScreenProps & { appVersion: string }) {
  return <section className="page-stack">
    <PageIntro title="Help & Support" subtitle={`Business Manager version ${appVersion}`} />
    <div className="panel"><div className="panel-heading"><div><h3>Getting started</h3><p>In this order, the first time</p></div></div><ol className="help-steps">{steps.map(([title, text, label, route]) => <li key={title}><div><strong>{title}</strong><p>{text}</p></div><button className="button secondary" onClick={() => go(route)}>{label}</button></li>)}</ol></div>
    <div className="panel"><div className="panel-heading"><div><h3>Common questions</h3></div></div>{answers.map(([question, answer]) => <details key={question} className="help-answer"><summary>{question}</summary><p>{answer}</p></details>)}</div>
  </section>;
}
