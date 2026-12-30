import { useState } from "react";
import { LockKeyhole } from "lucide-react";
import type { SessionInfo } from "../commands";
import { AuthLayout } from "../auth/AuthLayout";
import { Dialog, longDate } from "../ui";
import type { LicenceNotice } from "./api";
import { BackupPanel, Download } from "./BackupPanel";
import { LicencePanel } from "./LicencePanel";

const daysText = (days: number) => (days <= 0 ? "today" : days === 1 ? "tomorrow" : `in ${days} days`);

/** Every day in the last month, when the program is opened. */
export function LicenceNoticeDialog({ notice, isOwner, onRenew, onClose }: { notice: LicenceNotice; isOwner: boolean; onRenew: () => void; onClose: () => void }) {
  const [saved, setSaved] = useState<string | null>(null);
  // Whichever comes first is what the person can do something about today.
  if (notice.connectDaysLeft !== null && (notice.daysLeft === null || notice.connectDaysLeft < notice.daysLeft)) return <ConnectNotice notice={notice} days={notice.connectDaysLeft} isOwner={isOwner} onOpen={onRenew} onClose={onClose} />;
  const title = `Your ${notice.trial ? "trial" : "licence"} ends ${daysText(notice.daysLeft ?? 0)}`;
  return <Dialog label={title} className="wide" onClose={onClose}><div className="form-stack">
    <div><h3>{title}</h3><p>{isOwner ? `After ${longDate(notice.closesOn ?? "")} this program closes until your vendor approves a new licence. Your records are not deleted. Download your information now, so you have your own copy.${notice.contact ? ` To renew, write to ${notice.contact}.` : ""}` : `This program closes after ${longDate(notice.closesOn ?? "")}. Tell the owner, who can renew it and download the records.`}</p></div>
    {notice.message && <p className="vendor-message"><strong>Message from your vendor</strong>{notice.message}</p>}
    {saved && <p className="inline-note" role="status">{saved}</p>}
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{isOwner ? "Remind me tomorrow" : "OK"}</button>{isOwner && <><button type="button" className="button secondary" onClick={onRenew}>Open licence</button><Download bare notify={setSaved} /></>}</div>
  </div></Dialog>;
}

function ConnectNotice({ notice, days, isOwner, onOpen, onClose }: { notice: LicenceNotice; days: number; isOwner: boolean; onOpen: () => void; onClose: () => void }) {
  const title = `Connect to the internet ${days <= 0 ? "today" : days === 1 ? "by tomorrow" : `within ${days} days`}`;
  return <Dialog label={title} className="wide" onClose={onClose}><div className="form-stack">
    <div><h3>{title}</h3><p>This computer has been without internet for a while. Connect it once by {longDate(notice.connectBy ?? "")} and the program does the rest. After that day it closes until it connects. Your records stay safe.</p></div>
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{isOwner ? "Remind me tomorrow" : "OK"}</button>{isOwner && <button type="button" className="button primary" onClick={onOpen}>Open licence</button>}</div>
  </div></Dialog>;
}

/** What is left when the licence has ended: the owner's own records, and a way back in. */
export function ClosedScreen({ session, needsInternet, onSignedOut, onSignOut }: { session: SessionInfo; needsInternet: boolean; onSignedOut: (text: string) => void; onSignOut: () => void }) {
  const [message, setMessage] = useState<string | null>(null);
  if (!session.isOwner && needsInternet) return <AuthLayout title="Connect this computer to the internet" subtitle="The program opens again by itself a few minutes after it connects. All records are kept safely."><button className="button primary" onClick={onSignOut}>Sign out</button></AuthLayout>;
  if (!session.isOwner) return <AuthLayout title="The licence has ended" subtitle="Ask the owner to sign in here and renew it. All records are kept safely."><button className="button primary" onClick={onSignOut}>Sign out</button></AuthLayout>;
  return <main className="closed-screen"><div className="page-stack">
    <header className="closed-head"><LockKeyhole size={40} aria-hidden="true" /><div>{needsInternet ? <><h1>Connect this computer to the internet</h1><p>Your licence has not ended, but this program must reach the internet from time to time. Connect, then press “Check for my licence”. Nothing was deleted.</p></> : <><h1>The licence has ended</h1><p>Business Manager is closed for daily work. Nothing was deleted. You can download your information, make or restore a backup, and enter a new licence.</p></>}</div><button className="button secondary" onClick={onSignOut}>Sign out</button></header>
    {message && <div className="notice-bar success" role="status"><span>{message}</span><button aria-label="Dismiss" onClick={() => setMessage(null)}>×</button></div>}
    <LicencePanel notify={setMessage} /><BackupPanel notify={setMessage} onSignedOut={onSignedOut} />
  </div></main>;
}
