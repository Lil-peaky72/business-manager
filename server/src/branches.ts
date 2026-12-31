// What the owner sees of every branch. Worked out from accepted records each time.
import type { PoolClient } from "pg";

type Json = Record<string, unknown>;
const minor = (value: string | null | undefined): number => Number(value ?? 0);

/** Sales between two business dates, and the money that is there now, for each branch. */
export async function readBranches(c: PoolClient, businessId: string, from: string, to: string): Promise<Json[]> {
  const { rows } = await c.query<Record<string, string | null>>(
    `WITH sold AS (SELECT branch_id, count(*) AS sales, sum((data->>'total_minor')::bigint) AS total, max(data->>'closed_at') AS last_sale FROM entity
                   WHERE business_id=$1 AND table_name='sale' AND data->>'status'='posted' AND data->>'business_date' BETWEEN $2 AND $3 GROUP BY branch_id),
          back AS (SELECT branch_id, sum((data->>'total_minor')::bigint) AS total FROM entity
                   WHERE business_id=$1 AND table_name='sale_return' AND data->>'business_date' BETWEEN $2 AND $3 GROUP BY branch_id),
          money AS (SELECT a.branch_id, a.data->>'kind' AS kind, sum((e.data->>'amount_minor')::bigint) AS total
                    FROM entity e JOIN entity a ON a.business_id=e.business_id AND a.table_name='money_account' AND a.row_id=e.data->>'account_id'
                    WHERE e.business_id=$1 AND e.table_name='cash_entry' GROUP BY 1,2),
          seen AS (SELECT branch_id, max(last_seen_at) AS at FROM device WHERE status<>'revoked' GROUP BY branch_id)
     SELECT b.row_id AS branch_id, sold.sales, sold.total AS sold, sold.last_sale, back.total AS returned, seen.at AS seen,
            (SELECT total FROM money m WHERE m.branch_id=b.row_id AND m.kind='cash') AS cash,
            (SELECT total FROM money m WHERE m.branch_id=b.row_id AND m.kind='bank') AS bank,
            (SELECT total FROM money m WHERE m.branch_id=b.row_id AND m.kind='mobile_money') AS mobile_money
     FROM entity b LEFT JOIN sold ON sold.branch_id=b.row_id LEFT JOIN back ON back.branch_id=b.row_id LEFT JOIN seen ON seen.branch_id=b.row_id
     WHERE b.business_id=$1 AND b.table_name='branch' ORDER BY lower(b.data->>'name')`, [businessId, from, to]);
  return rows.map((row) => ({
    branchId: row["branch_id"], sales: Number(row["sales"] ?? 0), soldMinor: minor(row["sold"]), returnedMinor: minor(row["returned"]),
    cashMinor: minor(row["cash"]), bankMinor: minor(row["bank"]), mobileMoneyMinor: minor(row["mobile_money"]), lastSaleAt: row["last_sale"] ?? null, lastSeenAt: row["seen"] ?? null,
  }));
}

/** How much of some products each branch has now, in base units. */
export async function readStock(c: PoolClient, businessId: string, products: string[]): Promise<Json[]> {
  const { rows } = await c.query<{ product_id: string; branch_id: string; on_hand: string }>(
    `SELECT s.product_id, l.data->>'branch_id' AS branch_id, sum(s.on_hand) AS on_hand
     FROM stock s JOIN entity l ON l.business_id=s.business_id AND l.table_name='location' AND l.row_id=s.location_id
     WHERE s.business_id=$1 AND s.product_id=ANY($2) GROUP BY 1,2`, [businessId, products]);
  return rows.map((row) => ({ productId: row.product_id, branchId: row.branch_id, onHand: Number(row.on_hand) }));
}
