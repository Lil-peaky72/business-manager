/** Periods people ask for by name, worked out from the business's own date. */
import { t } from "./i18n";
const iso = (date: Date) => date.toISOString().slice(0, 10);
export type Period = { from: string; to: string };

export function periods(today: string): [string, Period][] {
  const [year = 2000, month = 1, day = 1] = today.split("-").map(Number);
  const at = (y: number, m: number, d: number) => iso(new Date(Date.UTC(y, m, d)));
  const monday = (new Date(Date.UTC(year, month - 1, day)).getUTCDay() + 6) % 7;
  return [
    [t("Today"), { from: today, to: today }],
    [t("This week"), { from: at(year, month - 1, day - monday), to: today }],
    [t("This month"), { from: at(year, month - 1, 1), to: today }],
    [t("Last month"), { from: at(year, month - 2, 1), to: at(year, month - 1, 0) }],
    [t("This year"), { from: at(year, 0, 1), to: today }],
  ];
}

export function PeriodPicker({ today, value, onChange }: { today: string; value: Period; onChange: (period: Period) => void }) {
  const named = periods(today);
  const current = named.find(([, period]) => period.from === value.from && period.to === value.to)?.[0] ?? "";
  return <>
    <select className="search-input" aria-label={t("Period")} value={current} onChange={(event) => { const found = named.find(([name]) => name === event.target.value); if (found) onChange(found[1]); }}>{!current && <option value="">{t("Other dates")}</option>}{named.map(([name]) => <option key={name}>{name}</option>)}</select>
    <input className="search-input" type="date" aria-label={t("From date")} value={value.from} onChange={(event) => onChange({ ...value, from: event.target.value })} />
    <input className="search-input" type="date" aria-label={t("To date")} value={value.to} onChange={(event) => onChange({ ...value, to: event.target.value })} />
  </>;
}
