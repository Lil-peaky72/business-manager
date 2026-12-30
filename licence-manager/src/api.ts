/** Typed calls to the licence manager's own commands. */
import { invoke } from "@tauri-apps/api/core";

export type Terms = { edition: string; startsOn: string; endsOn: string | null; graceDays: number; branches: number | null; computers: number | null; users: number | null; /** Their program must go online at least this often, so that a pause arrives. */ onlineEveryDays: number | null; message: string };
export type Contact = { phone: string; email: string; note: string };
export type State = "active" | "ending" | "grace" | "ended" | "notStarted" | "paused" | "withdrawn";
export type Customer = {
  id: string; businessName: string; contact: Contact; state: State; terms: Terms; closesOn: string | null; daysLeft: number | null; published: boolean;
  computers: { deviceId: string; appVersion: string; addedOn: string }[]; history: { on: string; action: string; reason: string; endsOn: string | null }[];
};
export type RequestView = { businessName: string; deviceId: string; appVersion: string; customerId: string | null; knownComputer: boolean };
export type Settings = { username: string; contact: string; phone: string; trialDays: number | null; place: "nowhere" | "folder" | "gitHub"; target: string; branch: string; hasToken: boolean; address: string | null; buildText: string; waiting: number };
export type SettingsInput = { contact: string; phone: string; trialDays: number | null; place: Settings["place"]; target: string; branch: string; address: string; token: string | null };
export type Decision = "pause" | "resume" | "withdraw";

export const owner = () => invoke<string | null>("owner");
export const setUp = (username: string, password: string) => invoke<{ settings: Settings; recoveryCode: string }>("set_up", { username, password });
export const bringIn = (copy: string, username: string, password: string) => invoke<Settings>("bring_in", { copy, username, password });
export const signIn = (username: string, password: string) => invoke<Settings>("sign_in", { username, password });
export const recover = (code: string, newPassword: string) => invoke<Settings>("recover", { code, newPassword });
export const signOut = () => invoke<void>("sign_out");
export const changePassword = (current: string, newPassword: string) => invoke<void>("change_password", { current, newPassword });
export const saveCopy = (folder: string) => invoke<string>("save_copy", { folder });

export const customers = () => invoke<Customer[]>("customers");
export const customer = (id: string) => invoke<Customer>("customer", { id });
export const readRequest = (text: string) => invoke<RequestView>("read_request", { text });
export const approve = (text: string, terms: Terms, contact: Contact) => invoke<Customer>("approve", { text, terms, contact });
export const renew = (id: string, terms: Terms, reason: string) => invoke<Customer>("renew", { id, terms, reason });
export const decide = (id: string, decision: Decision, reason: string, message: string) => invoke<Customer>("decide", { id, decision, reason, message });
export const addComputer = (id: string, text: string) => invoke<Customer>("add_computer", { id, text });
export const removeComputer = (id: string, deviceId: string, reason: string) => invoke<Customer>("remove_computer", { id, deviceId, reason });
export const setContact = (id: string, contact: Contact) => invoke<Customer>("set_contact", { id, contact });
export const licenceText = (id: string) => invoke<string>("licence_text", { id });
export const endDate = (startsOn: string, months: number) => invoke<string | null>("end_date", { startsOn, months });

export const settings = () => invoke<Settings>("settings");
export const saveSettings = (input: SettingsInput) => invoke<Settings>("save_settings", { input });
/** Puts approvals online for customers' programs to find. */
export const deliver = () => invoke<{ sent: number; problem: string | null }>("deliver");
export const chooseFolder = () => invoke<string | null>("choose_folder");
export const chooseCopy = () => invoke<string | null>("choose_copy");
