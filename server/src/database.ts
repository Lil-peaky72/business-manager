// Every piece of work is one transaction as bm_app, which row-level security binds.
import pg, { type Pool, type PoolClient } from "pg";

const HEAD = "BEGIN; SET LOCAL ROLE bm_app; SET LOCAL search_path = bm_center, pg_temp";
const forBusiness = (businessId: string): string => `SELECT set_config('app.business_id',${pg.escapeLiteral(businessId)},true)`;

/** `businessId` is left out for the few questions asked before the business is known. */
export async function inTransaction<T>(pool: Pool, work: (client: PoolClient) => Promise<T>, businessId?: string): Promise<T> {
  const client = await pool.connect();
  let broken: Error | undefined;
  try {
    await client.query(businessId === undefined ? HEAD : `${HEAD}; ${forBusiness(businessId)}`);
    const result = await work(client);
    await client.query("COMMIT");
    return result;
  } catch (error) {
    await client.query("ROLLBACK").catch((failure: Error) => { broken = failure; });
    throw error;
  } finally { client.release(broken); }
}
/** From here on, the transaction sees this business and nothing else. */
export const enterBusiness = async (client: PoolClient, businessId: string): Promise<void> => { await client.query(forBusiness(businessId)); };
