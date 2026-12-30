/** Small charts drawn from backend figures. Each has its numbers beside it in text. */
import { t } from "./i18n";
import { word } from "./i18n";

export function Sparkline({ values, tone }: { values: number[]; tone: string }) {
  const [width, height] = [130, 52];
  const low = Math.min(0, ...values);
  const range = Math.max(1, Math.max(...values) - low);
  const points = values.map((value, index) => [(index / Math.max(1, values.length - 1)) * width, height - 3 - ((value - low) / range) * (height - 8)] as const);
  const line = points.map(([x, y], index) => `${index ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)}`).join("");
  return <svg className={`sparkline ${tone}`} viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" aria-hidden="true"><path className="area" d={`${line}L${width} ${height}L0 ${height}Z`} /><path className="stroke" d={line} vectorEffect="non-scaling-stroke" /></svg>;
}

/** The colour of each position, the same in every chart. Positions without one share the last. */
const roleColours: Record<string, string> = { Owner: "#0f7a3d", "Store Manager": "#1a86f0", Manager: "#1a86f0", Seller: "#fba012", Cashier: "#9a5fe0", "Inventory Clerk": "#0a9fb4" };
export const roleColour = (role: string) => roleColours[role] ?? "#7b8a94";

export function Donut({ parts, total }: { parts: { role: string; count: number }[]; total: number }) {
  const radius = 42;
  const around = 2 * Math.PI * radius;
  let before = 0;
  return <svg className="donut" viewBox="0 0 120 120" role="img" aria-label={parts.map((part) => `${word(part.role)}: ${part.count}`).join(", ")}>
    <circle cx="60" cy="60" r={radius} className="donut-track" />
    {parts.map((part) => {
      const share = total ? part.count / total : 0;
      const gap = parts.length > 1 ? 1.4 : 0;
      const offset = -before * around;
      before += share;
      return <circle key={part.role} cx="60" cy="60" r={radius} stroke={roleColour(part.role)} strokeDasharray={`${Math.max(0, share * around - gap)} ${around}`} strokeDashoffset={offset} transform="rotate(-90 60 60)" />;
    })}
    <text x="60" y="61" className="donut-total">{total}</text><text x="60" y="77" className="donut-label">{t("Total")}</text>
  </svg>;
}

export function RoleBars({ parts }: { parts: { role: string; count: number }[] }) {
  const top = Math.max(1, ...parts.map((part) => part.count));
  return <div className="role-chart">{parts.map((part) => <div key={part.role}><span className="role-count">{part.count}</span><span className="role-column" style={{ height: `${(part.count / top) * 74}px`, background: roleColour(part.role) }} /><span className="role-name">{word(part.role)}</span></div>)}</div>;
}
