import type { ScreenProps } from "./access";
import type { Route } from "./navigation";
import { PageIntro } from "./ui";
import { Support } from "./system/Support";
import { UpdatePanel } from "./system/updates";
import { t } from "./i18n";
import { onPhone } from "./phone";

const steps: [string, string, string, Route][] = [
  [t("Fill in your business profile"), t("Your location, phone and email appear on the dashboard."), t("Open settings"), { page: "settings" }],
  [t("Add units and products"), t("Have a list already? Choose Import from Excel. Otherwise add units first, for example Piece and Carton, then products and how many pieces a carton holds."), t("Open products"), { page: "sales", tab: "products" }],
  [t("Set your prices"), t("Each selling unit has a default price. You can add a lower price from a larger quantity."), t("Open prices"), { page: "sales", tab: "prices" }],
  [t("Add a warehouse or shop"), t("Stock is always kept at a location."), t("Open locations"), { page: "inventory", tab: "locations" }],
  [t("Record opening stock"), t("Enter what you have today, once for each product and location."), t("Open stock"), { page: "inventory" }],
  [t("Enter old debts"), t("Open a customer or supplier and choose Add opening debt, or import them all from Excel."), t("Open customers"), { page: "customers" }],
  [t("Set up backups"), onPhone ? t("Make your recovery code and send copies to WhatsApp, Drive or email. Then a lost phone does not mean lost records.") : t("Make your recovery code and choose a USB drive. Then a lost computer does not mean lost records."), t("Set up backups"), { page: "settings", tab: "backup" }],
  [t("Make a sale"), t("Choose products and how the customer pays. Stock goes down by itself."), t("New sale"), { page: "sales", tab: "new" }],
];
const answers: [string, string][] = [
  [t("I made a mistake. Can I edit it?"), t("Completed sales, payments and stock entries are never edited, so your history can be trusted. Record a return for a sale, reverse a payment from the sale's page, or reverse a stock entry under Inventory, Entries & approvals.")],
  [t("A customer wants to pay later."), t("Add them under Customers, then allow credit in Credit terms. When selling, choose the customer and pick Part payment or On credit.")],
  [t("Why can I not sell a product?"), t("It needs a price today, a unit marked as sold in, and enough stock at the location you are selling from. The sale screen says which one is missing.")],
  [t("How do I buy stock from a supplier?"), t("Add the supplier under Purchasing. Make a purchase order and approve it. When the goods arrive, open the order and receive them. Then record the supplier's invoice, and pay it when it is due. Without an order you can receive goods directly under Deliveries.")],
  [t("How do my staff sign in?"), t("Add them under Employees, then choose Let sign in. Give them a username, a temporary password and one or more roles. They choose their own password the first time. The manager of a branch does this for the people of that branch.")],
  [t("How do I add a branch?"), t("Business Settings, Branches, Add a branch. Write its name and its manager, and send the manager the invitation. On the phone or computer of the branch the manager chooses Join my business and pastes it. You see every branch under Reports, All branches.")],
  [t("Someone forgot their password."), t("Employee: open Employees, choose Sign-in beside their name, and give them a new temporary password. Manager of a branch: the owner makes a new invitation in the same place. Owner: on the sign-in page choose Forgot your password and type the recovery code you wrote on paper.")],
  [t("How do I count the cash?"), t("Under Cash & Expenses, Shifts & counts, open a shift with the cash in the drawer. When it ends, count again and close it. A difference needs a reason, and someone else accepts it.")],
  [t("How do I know what to buy?"), t("Open a product and fill in Buy again when stock falls to. Products at that level appear under Inventory, To buy again, and in the bell.")],
  [t("Which stock cost method is used?"), t("The owner chooses moving average or first in, first out (FIFO) under Business Settings, Stock cost. It affects profit and stock value in reports only.")],
  [t("Does it need the internet?"), t("No. Everything is stored on this computer in an encrypted database. The internet is only used to exchange records with your other branches, if you connect them, to receive a renewed licence, to look for new versions, and to tell the vendor that your business uses the program. Your records are never sent to the vendor.")],
  [t("How do I get a new version?"), t("When one is ready, a line at the top says so. Choose Update now: the program copies your records, closes, installs the new version and opens again. Your records and licence stay. If you are busy, choose Later and it asks again tomorrow.")],
  [t("How do I back up?"), onPhone ? t("Business Settings, Backup & recovery. Make your recovery code and write it on paper. Then press “Back up now” and send the copy to WhatsApp, Drive or email. The backup and the code together bring everything back on another phone.") : t("Business Settings, Backup & recovery. Make your recovery code and write it on paper, then choose a USB drive or another disk. After that a backup is made by itself every day. The backup and the code together bring everything back on any computer.")],
  [t("What happens when the licence ends?"), t("During the last month a notice appears every day when the program is opened, so the owner can download all information. After the last day the program closes for daily work. Nothing is deleted: the owner can still download everything, make a backup and enter a new licence.")],
  [t("How do I use a barcode scanner?"), t("Open a product and scan its code into the Barcode column, once for the piece and once for the carton. On New sale, scan into the box at the top: each scan adds one.")],
  [t("Can I print a receipt?"), t("Open the sale and choose Receipt for a small 80 mm or 58 mm printer. You can also print sales, orders, statements and reports. They are your internal records. They are not fiscal receipts or tax invoices.")],
];

export function HelpScreen({ go, appVersion }: ScreenProps & { appVersion: string }) {
  return <section className="page-stack">
    <PageIntro title={t("Help & Support")} subtitle={t("Business Manager version {0}", appVersion)} />
    <div className="panel"><div className="panel-heading"><div><h3>{t("Help and support")}</h3><p>{t("Write or call when something is not clear or does not work.")}</p></div></div><Support /></div>
    <UpdatePanel appVersion={appVersion} />
    <div className="panel"><div className="panel-heading"><div><h3>{t("Getting started")}</h3><p>{t("In this order, the first time")}</p></div></div><ol className="help-steps">{steps.map(([title, text, label, route]) => <li key={title}><div><strong>{title}</strong><p>{text}</p></div><button className="button secondary" onClick={() => go(route)}>{label}</button></li>)}</ol></div>
    <div className="panel"><div className="panel-heading"><div><h3>{t("Common questions")}</h3></div></div>{answers.map(([question, answer]) => <details key={question} className="help-answer"><summary>{question}</summary><p>{answer}</p></details>)}</div>
  </section>;
}
