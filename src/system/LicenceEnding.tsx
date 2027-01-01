import { useState } from "react";
import { LockKeyhole } from "lucide-react";
import type { SessionInfo } from "../commands";
import { AuthLayout } from "../auth/AuthLayout";
import { Dialog, longDate } from "../ui";
import type { LicenceNotice } from "./api";
import { BackupPanel, Download } from "./BackupPanel";
import { LicencePanel } from "./LicencePanel";
import { Support, approveMe } from "./Support";
import { UpdateBar } from "./updates";
import { t } from "../i18n";

const daysText = (days: number) => (days <= 0 ? t("today") : days === 1 ? t("tomorrow") : t("in {0} days", days));

/** Every day in the last month, when the program is opened. */
export function LicenceNoticeDialog({ notice, isOwner, onRenew, onClose }: { notice: LicenceNotice; isOwner: boolean; onRenew: () => void; onClose: () => void }) {
  const [saved, setSaved] = useState<string | null>(null);
  // Whichever comes first is what the person can do something about today.
  if (notice.connectDaysLeft !== null && (notice.daysLeft === null || notice.connectDaysLeft < notice.daysLeft)) return <ConnectNotice notice={notice} days={notice.connectDaysLeft} isOwner={isOwner} onOpen={onRenew} onClose={onClose} />;
  const title = (notice.trial ? t("Your trial ends {0}", daysText(notice.daysLeft ?? 0)) : t("Your licence ends {0}", daysText(notice.daysLeft ?? 0)));
  return <Dialog label={title} className="wide" onClose={onClose}><div className="form-stack">
    <div><h3>{title}</h3><p>{notice.trial && isOwner ? t("You can use everything until {0}. To go on after that, contact help and support by WhatsApp, phone or email, and your business is approved. Your records stay safe on this computer.", longDate(notice.closesOn ?? "")) : isOwner ? t("After {0} this program closes until your vendor approves a new licence. Your records are not deleted. Download your information now, so you have your own copy.{1}", longDate(notice.closesOn ?? ""), notice.contact ? t(" To renew, write to {0}.", notice.contact) : "") : t("This program closes after {0}. Tell the owner, who can renew it and download the records.", longDate(notice.closesOn ?? ""))}</p></div>
    {notice.message && <p className="vendor-message"><strong>{t("Message from your vendor")}</strong>{notice.message}</p>}
    {isOwner && <Support message={approveMe()} />}
    {saved && <p className="inline-note" role="status">{saved}</p>}
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{isOwner ? t("Remind me tomorrow") : "OK"}</button>{isOwner && <><button type="button" className="button secondary" onClick={onRenew}>{t("Open licence")}</button><Download bare notify={setSaved} /></>}</div>
  </div></Dialog>;
}

function ConnectNotice({ notice, days, isOwner, onOpen, onClose }: { notice: LicenceNotice; days: number; isOwner: boolean; onOpen: () => void; onClose: () => void }) {
  const title = t("Connect to the internet {0}", days <= 0 ? t("today") : days === 1 ? t("by tomorrow") : t("within {0} days", days));
  return <Dialog label={title} className="wide" onClose={onClose}><div className="form-stack">
    <div><h3>{title}</h3><p>{t("This computer has been without internet for a while. Connect it once by {0} and the program does the rest. After that day it closes until it connects. Your records stay safe.", longDate(notice.connectBy ?? ""))}</p></div>
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{isOwner ? t("Remind me tomorrow") : "OK"}</button>{isOwner && <button type="button" className="button primary" onClick={onOpen}>{t("Open licence")}</button>}</div>
  </div></Dialog>;
}

/** What is left when the licence has ended: the owner's own records, and a way back in. */
export function ClosedScreen({ session, needsInternet, trial, onSignedOut, onSignOut }: { session: SessionInfo; needsInternet: boolean; /** It was a trial, never approved. */ trial: boolean; onSignedOut: (text: string) => void; onSignOut: () => void }) {
  const [message, setMessage] = useState<string | null>(null);
  if (!session.inCharge && needsInternet) return <AuthLayout title={t("Connect this computer to the internet")} subtitle={t("The program opens again by itself a few minutes after it connects. All records are kept safely.")}><button className="button primary" onClick={onSignOut}>{t("Sign out")}</button></AuthLayout>;
  if (!session.inCharge) return <AuthLayout title={trial ? t("Your trial has ended") : t("The licence has ended")} subtitle={trial ? t("Ask the owner to contact help and support. All records are kept safely.") : t("Ask the owner to sign in here and renew it. All records are kept safely.")}><Support /><button className="button primary" onClick={onSignOut}>{t("Sign out")}</button></AuthLayout>;
  return <main className="closed-screen"><div className="page-stack">
    <UpdateBar />
    <header className="closed-head"><LockKeyhole size={40} aria-hidden="true" /><div>{needsInternet ? <><h1>{t("Connect this computer to the internet")}</h1><p>{t("Your licence has not ended, but this program must reach the internet from time to time. Connect, then press “Check for my licence”. Nothing was deleted.")}</p></> : trial ? <><h1>{t("Your trial has ended")}</h1><p>{t("To keep using Business Manager, contact help and support by WhatsApp, phone or email. When your business is approved, the program opens again. Nothing was deleted.")}</p></> : <><h1>{t("The licence has ended")}</h1><p>{t("Business Manager is closed for daily work. Nothing was deleted. You can download your information, make or restore a backup, and enter a new licence.")}</p></>}</div><button className="button secondary" onClick={onSignOut}>{t("Sign out")}</button></header>
    {message && <div className="notice-bar success" role="status"><span>{message}</span><button aria-label={t("Dismiss")} onClick={() => setMessage(null)}>×</button></div>}
    <div className="panel"><div className="panel-heading"><div><h3>{t("Help and support")}</h3><p>{t("The message brings the request that approves your business, so you only press send.")}</p></div></div><Support message={approveMe()} /></div>
    <LicencePanel notify={setMessage} /><BackupPanel owner={session.isOwner} notify={setMessage} onSignedOut={onSignedOut} />
  </div></main>;
}
