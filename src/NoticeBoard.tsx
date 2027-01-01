import { useEffect, useState, type FormEvent } from "react";
import { Megaphone } from "lucide-react";
import type { ScreenProps } from "./access";
import { listNotices, newRequestId, noticeAudiences, postNotice, removeNotice, type Notice } from "./operations/api";
import { ConfirmDialog, Field, FormError, Loaded, longDate, optionalOf, textOf, timeAgo, useLoad, useSubmit, type Ask } from "./ui";
import { t } from "./i18n";

/** How many are shown before someone asks for the rest. */
const FIRST = 3;

/** What the owner, or the manager of a branch, tells the people of the business. */
export function NoticeBoard({ access, notify }: Pick<ScreenProps, "access" | "notify">) {
  const board = useLoad(listNotices, []);
  const [writing, setWriting] = useState(false);
  const [all, setAll] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  const { reload } = board;
  // Notices from another branch arrive while this page is open.
  useEffect(() => { const timer = setInterval(() => void reload(), 60_000); return () => clearInterval(timer); }, [reload]);
  const takeDown = (notice: Notice) => setAsk({ title: t("Take down this notice?"), text: t("Nobody will see it any more."), confirm: t("Take down"), reason: "none", run: async () => { await removeNotice(notice.id); await reload(); notify(t("Notice taken down.")); } });
  const meantFor = (notice: Notice) => (notice.forMe ? t("For you") : notice.audience === "business" ? t("For the whole business") : t("For {0}", notice.audienceName ?? ""));
  return <section className="dash-card board" aria-label={t("Notice Board")}>
    <header><Megaphone size={22} className="green-icon" aria-hidden="true" /><h2>{t("Notice Board")}</h2>{access.can("notice.post") && !writing && <button onClick={() => setWriting(true)}>{t("＋ Write a notice")}</button>}</header>
    {writing && <WriteNotice today={access.me.today} onClose={() => setWriting(false)} onPosted={async () => { setWriting(false); await reload(); notify(t("Notice posted.")); }} />}
    <Loaded from={board}>{(notices) => notices.length === 0 ? <p className="board-empty">{t("No notices now.")}</p> : <>
      <ul>{(all ? notices : notices.slice(0, FIRST)).map((notice) => <li key={notice.id} className={notice.forMe ? "personal" : ""}>
        <div><p>{notice.text}</p><small><b>{meantFor(notice)}</b> · {t("By {0}", notice.postedBy)} · <time dateTime={notice.postedAt}>{timeAgo(notice.postedAt)}</time>{notice.shownUntil && <> · {t("Until {0}", longDate(notice.shownUntil))}</>}</small></div>
        {notice.mayRemove && <button className="table-action" onClick={() => takeDown(notice)}>{t("Take down")}</button>}</li>)}</ul>
      {notices.length > FIRST && <button className="text-button" onClick={() => setAll(!all)}>{all ? t("Show fewer") : t("Show all {0}", notices.length)}</button>}
    </>}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function WriteNotice({ today, onClose, onPosted }: { today: string; onClose: () => void; onPosted: () => Promise<void> }) {
  const audiences = useLoad(noticeAudiences, []);
  const [requestId] = useState(newRequestId);
  const { busy, failure, submit, errorFor } = useSubmit();
  const post = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const [kind, id = null] = textOf(data, "for").split(":");
    void submit(async () => { await postNotice(requestId, { text: textOf(data, "text"), branchId: kind === "branch" ? id : null, employeeId: kind === "employee" ? id : null, shownUntil: optionalOf(data, "until") }); await onPosted(); });
  };
  return <Loaded from={audiences}>{({ wholeBusiness, branches, employees }) => <form className="board-form" onSubmit={post}>
    <Field label={t("Notice")} error={errorFor("text")}><textarea name="text" required autoFocus rows={3} maxLength={600} placeholder={t("What do they need to know?")} /></Field>
    <Field label={t("Who should see it?")} error={errorFor("branchId") ?? errorFor("employeeId")}><select name="for">
      {wholeBusiness && <option value="business">{t("The whole business")}</option>}
      {(branches.length > 1 || !wholeBusiness) && <optgroup label={t("One branch")}>{branches.map((row) => <option key={row.id} value={`branch:${row.id}`}>{row.name}</option>)}</optgroup>}
      {employees.length > 0 && <optgroup label={t("One employee")}>{employees.map((row) => <option key={row.id} value={`employee:${row.id}`}>{row.name}</option>)}</optgroup>}</select></Field>
    <Field label={t("Show until (optional)")} error={errorFor("shownUntil")}><input name="until" type="date" min={today} /></Field>
    <FormError failure={failure} shown={["text", "branchId", "employeeId", "shownUntil"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Sending…") : t("Post notice")}</button></div>
  </form>}</Loaded>;
}
