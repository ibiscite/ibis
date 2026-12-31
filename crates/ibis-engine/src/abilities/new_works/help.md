`ibis new-works chapter.docx --since 2026-01-31 --label "Chapter 2"` lists works
published since that day that cite at least one reference of the draft. The most
shared references come first, then the newest, and each work names the
references it shares. OpenAlex gets the DOIs of up to 100 references, its own
numbers for those works and the dates; the draft, its path and the label stay on this computer. The date is the
day of publication OpenAlex lists, so a work it added late can be missed. With
`--json`, `complete` is false when OpenAlex had more works than Ibis read or
stopped answering, `not_checked` counts the DOIs left out and `unknown` names
those OpenAlex doesn't have. In the window, choose **Find New Related Works…**
after checking a document. It lists the DOIs and asks for a label and a date
before anything is sent. If the list changes, Ibis shows it again for you to
review. The date can’t be later than today, and works dated later than today
are never listed.
