// The steps that make the database, in order. Applied ones never change; a new one is added.
import { readdirSync, readFileSync } from "node:fs";

const folder = new URL("../schema/", import.meta.url);
export const schema = (): string => readdirSync(folder).filter((name) => name.endsWith(".sql")).sort().map((name) => readFileSync(new URL(name, folder), "utf8")).join("\n");
