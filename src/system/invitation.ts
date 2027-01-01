/** Where anyone downloads the program. Always opens the newest version. */
export const DOWNLOAD = "https://github.com/Lil-peaky72/business-manager/releases/latest";

/** What someone pastes: the address of the service, and a code that works once. */
export type Received = { address: string; code: string; /** Otherwise for a computer that their branch already has. */ newDevice: boolean };

/** Finds both in a whole message. Other links may stand in it; the last one before the code counts. */
export function readInvitation(text: string): Received | null {
  const found = /BM([12])-[0-9a-f]{32}-[0-9a-f]{16}/i.exec(text);
  if (!found) return null;
  const address = [...text.slice(0, found.index).matchAll(/https?:\/\/[^\s"“”<>]+/gi)].at(-1)?.[0].replace(/[).,;]+$/, "") ?? "";
  const newDevice = found[1] === "1";
  return address || !newDevice ? { address, code: found[0], newDevice } : null;
}

/** The name that the setup guide gives the function on Supabase. */
export const SERVICE_NAME = "bm";
/** What people copy from Supabase: the address of the function or the project, its page, or only its name. */
export function addressFrom(text: string): string {
  const given = text.trim();
  if (/^https:\/\/[a-z0-9]+\.supabase\.co\/functions\/v1\/[^/]+\/?$/.test(given)) return given;
  const project = /^[a-z0-9]{16,24}$/.exec(given)?.[0] ?? /^https:\/\/([a-z0-9]{16,24})\.supabase\.co(\/.*)?$/.exec(given)?.[1] ?? /supabase\.com\/dashboard\/project\/([a-z0-9]{16,24})/.exec(given)?.[1];
  return project ? `https://${project}.supabase.co/functions/v1/${SERVICE_NAME}` : given;
}
