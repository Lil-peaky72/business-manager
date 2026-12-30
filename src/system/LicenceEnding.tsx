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
  const title = `Your ${notice.trial ? "trial" : "licence"} ends ${daysText(notice.daysLeft ?? 0)}`;
  return <Dialog label={title} className="wide" onClose={onClose}><div className="form-stack">
    <div><h3>{title}</h3><p>{isOwner ? `After ${longDate(notice.closesOn ?? "")} this program closes until your vendor approves a new licence. Your records are not deleted. Download your information now, so you have your own copy.${notice.contact ? ` To renew, write to ${notice.contact}.` : ""}` : `This program closes after ${longDate(notice.closesOn ?? "")}. Tell the owner, who can renew it and download the records.`}</p></div>
    {notice.message && <p className="vendor-message"><strong>Message from your vendor</strong>{notice.message}</p>}
    {saved && <p className="inline-note" role="status">{saved}</p>}
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{isOwner ? "Remind me tomorrow" : "OK"}</button>{isOwner && <><button type="button" className="button secondary" onClick={onRenew}>Open licence</button><Download bare notify={setSaved} /></>}</div>
  </div></Dialog>;
}

/** What is left when the licence has ended: the owner's own records, and a way back in. */
export function ClosedScreen({ session, onOpened, onSignedOut, onSignOut }: { session: SessionInfo; onOpened: () => void; onSignedOut: (text: string) => void; onSignOut: () => void }) {
  const [message, setMessage] = useState<string | null>(null);
  if (!session.isOwner) return <AuthLayout title="The licence has ended" subtitle="Ask the owner to sign in here and renew it. All records are kept safely."><button className="button primary" onClick={onSignOut}>Sign out</button></AuthLayout>;
  return <main className="closed-screen"><div className="page-stack">
    <header className="closed-head"><LockKeyhole size={40} aria-hidden="true" /><div><h1>The licence has ended</h1><p>Business Manager is closed for daily work. Nothing was deleted. You can download your information, make or restore a backup, and enter a new licence.</p></div><button className="button secondary" onClick={onSignOut}>Sign out</button></header>
    {message && <div className="notice-bar success" role="status"><span>{message}</span><button aria-label="Dismiss" onClick={() => setMessage(null)}>×</button></div>}
    <LicencePanel notify={setMessage} onChanged={onOpened} /><BackupPanel notify={setMessage} onSignedOut={onSignedOut} />
  </div></main>;
}
