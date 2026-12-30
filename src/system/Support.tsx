import { MessageCircle, Mail } from "lucide-react";
import { t } from "../i18n";
import { FormError, useLoad, useSubmit } from "../ui";
import { openSupport, supportContact } from "./api";

/** The vendor's phone and email. The buttons open WhatsApp or the email program with a message ready. */
export function Support({ message }: { message?: string }) {
  const contact = useLoad(supportContact, []);
  const { busy, failure, submit } = useSubmit();
  if (!contact.data || (!contact.data.phone && !contact.data.email)) return null;
  const { phone, email } = contact.data;
  const open = (by: "whatsApp" | "email") => submit(() => openSupport(by, message ?? t("Hello. I use Business Manager and I need help.")));
  return <div className="support-contact" role="group" aria-label={t("Help and support")}>
    <dl className="detail-list">{phone && <div><dt>{t("Call or WhatsApp")}</dt><dd className="selectable"><strong>{phone}</strong></dd></div>}{email && <div><dt>{t("Email")}</dt><dd className="selectable"><strong>{email}</strong></dd></div>}</dl>
    <div className="form-actions">{phone && <button type="button" className="button primary" disabled={busy} onClick={() => void open("whatsApp")}><MessageCircle size={16} aria-hidden="true" /> {t("Open WhatsApp")}</button>}{email && <button type="button" className="button secondary" disabled={busy} onClick={() => void open("email")}><Mail size={16} aria-hidden="true" /> {t("Write an email")}</button>}</div>
    <FormError failure={failure} />
  </div>;
}
/** What the owner asks for when a trial ends. Rust adds the licence request below it. */
export const approveMe = () => t("Hello. I use Business Manager and I want to continue. Please approve my business.");
