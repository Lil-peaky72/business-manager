// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";

afterEach(() => { localStorage.clear(); document.body.innerHTML = ""; vi.resetModules(); });

it("warns about simple fields in Kiswahili, and never keeps a form shut", async () => {
  localStorage.setItem("language", "sw");
  vi.resetModules();
  const { speakValidation } = await import("./validation");
  speakValidation();
  document.body.innerHTML = '<form><input id="name" required><input id="email" type="email" value="nobody"><input id="days" type="number" min="1" value="0"><button>Save</button></form>';
  const form = document.querySelector("form")!;
  const field = (id: string) => document.getElementById(id) as HTMLInputElement;
  const press = () => { form.querySelector("button")!.dispatchEvent(new MouseEvent("click", { bubbles: true })); return form.reportValidity(); };
  expect(press()).toBe(false);
  expect([field("name"), field("email"), field("days")].map((input) => input.validationMessage)).toEqual(["Jaza sehemu hii.", "Haijaandikwa kikamilifu, kwa mfano name@example.com.", "Andika 1 au zaidi."]);
  // Filled by the program itself, so nothing was typed.
  field("name").value = "Duka la Asha";
  field("email").value = "asha@example.com";
  field("days").value = "7";
  expect(press()).toBe(true);
  // What a screen said itself is not taken back.
  field("name").setCustomValidity("Manenosiri hayafanani.");
  expect(press()).toBe(false);
  expect(field("name").validationMessage).toBe("Manenosiri hayafanani.");
});

it("leaves the browser's own words in English", async () => {
  const { speakValidation } = await import("./validation");
  const listen = vi.spyOn(document, "addEventListener");
  speakValidation();
  expect(listen).not.toHaveBeenCalled();
  listen.mockRestore();
});
