/** The browser part of the program checks simple fields by itself, but has no
 *  Kiswahili for it. In English its own words are kept. */
import { language, t } from "./i18n";

type Checked = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
const isChecked = (target: EventTarget | null): target is Checked => target instanceof HTMLInputElement || target instanceof HTMLSelectElement || target instanceof HTMLTextAreaElement;

function wordsFor(field: Checked): string {
  const { validity } = field;
  if (validity.valueMissing) return field instanceof HTMLSelectElement ? t("Choose one from the list.") : field.type === "checkbox" ? t("Tick this to go on.") : t("Fill in this field.");
  if (validity.typeMismatch) return t("This is not written in full, for example name@example.com.");
  if (validity.tooShort && !(field instanceof HTMLSelectElement)) return t("Write at least {0} characters.", field.minLength);
  if (field instanceof HTMLInputElement && validity.rangeUnderflow) return t("Write {0} or more.", field.min);
  if (field instanceof HTMLInputElement && validity.rangeOverflow) return t("Write {0} or less.", field.max);
  return t("Check what is written here.");
}

export function speakValidation(page: Document = document, needed = language !== "en") {
  if (!needed) return;
  // Only our own words are taken back: a screen can set its own.
  const said = new Set<Checked>();
  const takeBack = () => { for (const field of said) field.setCustomValidity(""); said.clear(); };
  page.addEventListener("invalid", (event) => {
    const field = event.target;
    if (!isChecked(field) || field.validity.customError) return;
    field.setCustomValidity(wordsFor(field));
    said.add(field);
  }, true);
  // Before every new check, and as soon as something is typed.
  for (const kind of ["input", "change", "click", "keydown"]) page.addEventListener(kind, takeBack, true);
}
