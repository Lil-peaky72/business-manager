/** The address of the service and a one-time code, as one text that people send each other. */
export type Invitation = { address: string; code: string };

/** Finds both in a pasted message, whatever stands around them. */
export function readInvitation(text: string): Invitation | null {
  const address = /https?:\/\/[^\s"“”<>]+/i.exec(text)?.[0].replace(/[).,;]+$/, "");
  const code = /BM1-[0-9a-f]{32}-[0-9a-f]{16}/i.exec(text)?.[0];
  return address && code ? { address, code } : null;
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
