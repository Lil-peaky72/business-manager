// @vitest-environment jsdom
/// <reference types="vite/client" />
import ts from "typescript";
import { afterEach, describe, expect, it, vi } from "vitest";
import { swMessages } from "./messages";
import { sw } from "./sw";

const screens = import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.*", "!../i18n.ts", "!./**"], { query: "?raw", import: "default", eager: true });
const rust = import.meta.glob<string>(["../../crates/business-manager-{operations,recovery,sync,licensing,identity,workbook}/src/**/*.rs", "../../src-tauri/src/**/*.rs"], { query: "?raw", import: "default", eager: true });
const service = import.meta.glob<string>("../../server/src/*.ts", { query: "?raw", import: "default", eager: true });
const permissions = import.meta.glob<string>("../../crates/business-manager-db/migrations/*.sql", { query: "?raw", import: "default", eager: true });
const known = (text: string) => text in swMessages || text in sw;
const holes = (text: string) => [...new Set(text.match(/\{\d/g) ?? [])].sort().join();

/** Every text that a screen asks for with t() or tx(). */
function asked(): Set<string> {
  const found = new Set<string>();
  for (const [path, code] of Object.entries(screens)) {
    const source = ts.createSourceFile(path, code, ts.ScriptTarget.Latest, true, path.endsWith("x") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
    const look = (node: ts.Node) => {
      if (ts.isCallExpression(node) && ["t", "tx"].includes(node.expression.getText(source))) {
        const [text] = node.arguments;
        expect(text && ts.isStringLiteral(text), `${path}: ${node.getText(source).slice(0, 80)}`).toBe(true);
        if (text && ts.isStringLiteral(text)) found.add(text.text);
      }
      ts.forEachChild(node, look);
    };
    look(source);
  }
  return found;
}

describe("Kiswahili", () => {
  it("has every text of the screens, and nothing left over", () => {
    const texts = asked();
    expect([...texts].filter((text) => !(text in sw))).toEqual([]);
    expect(Object.keys(sw).filter((text) => !texts.has(text))).toEqual([]);
  });
  it("keeps every value and the end of every sentence", () => {
    for (const [english, other] of [...Object.entries(sw), ...Object.entries(swMessages)]) {
      expect(holes(other), english).toBe(holes(english));
      expect(other.trim(), english).not.toBe("");
      if (/[.?…]$/.test(english)) expect(other.at(-1), english).toBe(english.at(-1));
    }
  });
  it("has every sentence that the Rust side can answer with", () => {
    // The vendor's own notices, and what is written inside saved files, stay in English.
    const elsewhere = /(usage|vendor_notice|records|write)\.rs$/;
    const missing = new Set<string>();
    expect(Object.keys(rust).length).toBeGreaterThan(50);
    for (const [path, whole] of Object.entries(rust)) {
      if (elsewhere.test(path)) continue;
      let code = whole.split("#[cfg(test)]")[0]!.replace(/^\s*\/\/.*$/gm, "");
      // The columns of the example file are described inside that file.
      if (path.endsWith("import.rs")) code = code.slice(code.indexOf("\nfn "));
      for (const [, raw] of code.matchAll(/"((?:[^"\\]|\\.)*)"/gs)) {
        const text = raw!.replace(/\\\n\s*/g, "").replaceAll('\\"', '"');
        if (!/^(\{\w*\}|[A-Z])[^\n]* [^\n]*[.]$/.test(text) || /\\n|SELECT|INSERT|UPDATE|\{\w*:\?\}/.test(text)) continue;
        const order: string[] = [];
        const key = text.replace(/\{(\w*)(?::[^}]*)?\}/g, (_, name: string) => { if (!name || !order.includes(name)) order.push(name); return `{${name ? order.indexOf(name) : order.length - 1}}`; });
        if (!known(key)) missing.add(key);
      }
    }
    expect([...missing]).toEqual([]);
  });
  it("has every sentence that the central service can refuse with", () => {
    const texts = Object.values(service).flatMap((code) => [...code.matchAll(/refuse\([^"]*"[a-z_]+", "([^"]+)"/g)].map(([, text]) => text!));
    expect(texts.length).toBeGreaterThan(10);
    expect(texts.filter((text) => !known(text))).toEqual([]);
  });
});

describe("Kiswahili of built-in words", () => {
  it("covers every permission, and its explanation", () => {
    const texts = Object.values(permissions).flatMap((file) => [...file.matchAll(/INSERT INTO permission_catalog [^;]*;/g)].flatMap(([block]) => [...block.matchAll(/\('[\w.]+',\s*'([^']+)',\s*'([^']+)'/g)].flatMap(([, label, description]) => [label!, description!])));
    expect(texts.length).toBeGreaterThan(130);
    expect(texts.filter((text) => !known(text))).toEqual([]);
  });
  it("covers every report, column and note", () => {
    const [, file] = Object.entries(rust).find(([path]) => path.endsWith("report_words.rs"))!;
    const texts = [...file.matchAll(/=>\s*\{?\s*(?:\("([^"]+)", "([^"]+)"\)|"([^"]+)")/g)].flatMap((found) => found.slice(1).filter((text) => text !== undefined));
    expect(texts.length).toBeGreaterThan(80);
    expect(texts.filter((text) => !known(text))).toEqual([]);
  });
});

describe("the chosen language", () => {
  afterEach(() => { localStorage.clear(); vi.resetModules(); });
  const load = async (language?: string) => { if (language) localStorage.setItem("language", language); vi.resetModules(); return import("../i18n"); };

  it("starts in English and says everything as it is written", async () => {
    const { t, say, word, language } = await load();
    expect([language, t("Save as draft"), t("Page {0}", 2), say("Give a reason."), word("Cashier")]).toEqual(["en", "Save as draft", "Page 2", "Give a reason.", "Cashier"]);
  });
  it("speaks Kiswahili, and leaves the business's own names alone", async () => {
    const { t, say, word } = await load("sw");
    expect(t("Page {0}", 2)).toBe("Ukurasa 2");
    expect(word("Cashier")).toBe("Mtunza Fedha");
    expect(word("Mama Asha Shop")).toBe("Mama Asha Shop");
    expect(say("Not enough stock of Sale 5 kg at Main warehouse: 3 pc available.")).toBe("Stoki ya Sale 5 kg haitoshi Main warehouse: zilizopo ni 3 pc.");
    expect(say("Category name is required.")).toBe("Jina la kundi inahitajika.");
    expect(say("Something new from Rust.")).toBe("Something new from Rust.");
  });
  it("is kept for the computer and for each person on it", async () => {
    const reopen = vi.fn();
    (await load()).chooseLanguage("sw", "asha", reopen);
    expect(reopen).toHaveBeenCalledOnce();
    const kiswahili = await load();
    expect(kiswahili.language).toBe("sw");
    kiswahili.languageOf("juma", reopen);
    expect(reopen).toHaveBeenCalledOnce();
    kiswahili.chooseLanguage("en", "juma", reopen);
    (await load()).languageOf("asha", reopen);
    expect((await load()).language).toBe("sw");
    expect(reopen).toHaveBeenCalledTimes(3);
  });
  it("chosen before signing in becomes that of the next person", async () => {
    const reopen = vi.fn();
    localStorage.setItem("language.asha", "sw");
    (await load("sw")).chooseLanguage("en", undefined, reopen);
    const english = await load();
    english.languageOf("asha", reopen);
    expect([english.language, localStorage.getItem("language.asha"), reopen.mock.calls.length]).toEqual(["en", "en", 1]);
    localStorage.setItem("language.juma", "sw");
    english.languageOf("juma", reopen);
    expect(reopen).toHaveBeenCalledTimes(2);
  });
});
