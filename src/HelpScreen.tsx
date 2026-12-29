import type { ScreenProps } from "./access";
import type { Route } from "./navigation";
import { PageIntro } from "./ui";

const steps: [string, string, string, Route][] = [
  ["Fill in your business profile", "Your location, phone and email appear on the dashboard.", "Open settings", { page: "settings" }],
  ["Add units and products", "Units come first, for example Piece and Carton. Then add products and how many pieces a carton holds.", "Open products", { page: "sales", tab: "products" }],
  ["Set your prices", "Each selling unit has a default price. You can add a lower price from a larger quantity.", "Open prices", { page: "sales", tab: "prices" }],
  ["Add a warehouse or shop", "Stock is always kept at a location.", "Open locations", { page: "inventory", tab: "locations" }],
  ["Record opening stock", "Enter what you have today, once for each product and location.", "Open stock", { page: "inventory" }],
  ["Make a sale", "Choose products and how the customer pays. Stock goes down by itself.", "New sale", { page: "sales", tab: "new" }],
];
const answers: [string, string][] = [
  ["I made a mistake. Can I edit it?", "Completed sales, payments and stock entries are never edited, so your history can be trusted. Record a return for a sale, reverse a payment from the sale's page, or reverse a stock entry under Inventory, Entries & approvals."],
  ["A customer wants to pay later.", "Add them under Customers, then allow credit in Credit terms. When selling, choose the customer and pick Part payment or On credit."],
  ["Why can I not sell a product?", "It needs a price today, a unit marked as sold in, and enough stock at the location you are selling from. The sale screen says which one is missing."],
  ["Does it need the internet?", "No. Everything is stored on this computer in an encrypted database."],
  ["How do I back up?", "There is no backup button yet. Close the app and copy business.db and database.key together from %LOCALAPPDATA%\\com.businessmanager.desktop to a safe place. The key file only works for the same Windows user on the same computer, so this copy does not protect you if the computer is lost."],
];

export function HelpScreen({ go, appVersion }: ScreenProps & { appVersion: string }) {
  return <section className="page-stack">
    <PageIntro title="Help & Support" subtitle={`Business Manager version ${appVersion}`} />
    <div className="panel"><div className="panel-heading"><div><h3>Getting started</h3><p>In this order, the first time</p></div></div><ol className="help-steps">{steps.map(([title, text, label, route]) => <li key={title}><div><strong>{title}</strong><p>{text}</p></div><button className="button secondary" onClick={() => go(route)}>{label}</button></li>)}</ol></div>
    <div className="panel"><div className="panel-heading"><div><h3>Common questions</h3></div></div>{answers.map(([question, answer]) => <details key={question} className="help-answer"><summary>{question}</summary><p>{answer}</p></details>)}</div>
  </section>;
}
