# Contributing to Ibis

You can help without writing code. Tell us about a citation that came out
wrong, a phrase that sounds odd in your language, or a step you keep repeating.
One example is enough.

> I take notes in Obsidian and write in Word. How can I cite the same paper in both?

- [Ask a question](https://github.com/ibiscite/ibis/discussions/categories/q-a) if you're stuck or unsure where to start.
- [Share an idea](https://github.com/ibiscite/ibis/discussions/categories/ideas) or join an existing conversation. Say what you would like to do and why.
- [Report a problem](https://github.com/ibiscite/ibis/issues/new?template=bug_report.yml). Tell us what you expected and what happened instead.
- **No GitHub account?** Email [diyanko@ibiscite.org](mailto:diyanko@ibiscite.org).

Use the same contacts for the apps, website, plugins and Homebrew. We route
the work. You don't need to find the right repository or file a second report.

GitHub discussions and issues are public. Use invented examples. Omit library
records, document text, clipboard contents, file paths and screenshots of
private work. [Report security problems privately](SECURITY.md).

## Proposing a change

Small fixes, tests, translations and documentation are welcome directly as
pull requests. Check for [existing work](https://github.com/ibiscite/ibis/issues/3373)
and link it if relevant. For a new feature or a change affecting saved work,
citation accuracy, privacy, installation or updates, discuss the problem and
agree on the approach with the maintainer first. Use the private channel for
vulnerabilities. A useful prototype can test a different approach with sample
data before anyone commits to supporting it.

| To change | Where to work |
| --- | --- |
| Apps, engine, command line, website and plugin source | [Ibis](https://github.com/ibiscite/ibis) |
| Obsidian plugin | [plugins/obsidian](plugins/obsidian) in Ibis. The [published copy](https://github.com/ibiscite/obsidian-ibis) is generated from there. |
| Homebrew packaging | [Homebrew tap](https://github.com/ibiscite/homebrew-tap). Check the generator before editing generated files. |

Keep each request to one change. Explain what people will notice, what you
tested and what still needs checking. See the [development guide](GUIDE.md)
for setup and tests. Follow the licence of the component you change and
[credit the original work](#giving-credit).

## How decisions are made

[Diyanko](https://github.com/diyanko) leads Ibis and has the final say on
product direction, sensitive changes and official releases. Anyone can
suggest a different approach. When a proposal affects several apps, explain
the trade-offs and record the decision in the original discussion or issue.

Diyanko can invite a contributor who has shown good judgment to lead a
specific area. Agree publicly on the scope first. Within it, they can review
and approve routine fixes and adapt the design to the host app. Keep citation
results and user control consistent across apps. Keep everyday words and
shortcuts familiar where the host allows. Bring changes to shared behavior
back to the maintainer. Existing checks and review requirements still apply.

If the maintainer is away, contributors can [prepare and test a fix](GUIDE.md#helping-while-the-maintainer-is-away)
and share a workaround with its limits. Official releases wait for the
maintainer until a backup has been trained and explicitly designated.

## Giving credit

Name the person, say what they contributed and link to the original public
issue, patch or work in the pull request and final commit. This applies to
the apps, website, docs, art, translations, tests, plugins and packaging.
For a private report, agree on public wording with the reporter first.

### Who wrote the change?

- **Shared work.** If people wrote the change together, follow
  [GitHub's co-author guide](https://docs.github.com/en/pull-requests/how-tos/commit-changes/creating-a-commit-with-multiple-authors).
  Add a `Co-authored-by` line for each additional author at the end of the
  message, after a blank line. Keep the original author when carrying a
  patch over intact.
- **Adapted work.** When using part of an earlier patch, credit the author
  with `Based-on-patch-by` and link to the patch. For example, the Obsidian
  shortcut builds on [Paul Gebheim's patch](https://github.com/ibiscite/obsidian-ibis/pull/2).
  Moving between repositories makes no difference.
- **Other help.** Thank people for what they did. Ibis uses `Reported-by`
  for a bug and `Suggested-by` for an idea. A person who proposes a fix
  still deserves credit when we solve the problem independently. Only claim
  a review or test the person confirmed.
- **AI assistance.** For Ibis, reserve `Co-authored-by` for people who wrote
  the change together. If an AI tool helped produce the change, add a line
  such as `Assisted-by: Claude` to the pull request and final commit. Use
  one line per tool. The person submitting the work checks it and explains
  how they tested it. Keep prompts and private session links out of public
  messages. Check the final message for credit added automatically by tools.

These labels for patches, reports and ideas follow the [Git project's
conventions](https://git-scm.com/docs/SubmittingPatches). GitHub uses
`Co-authored-by` for [commit credit](https://github.blog/news-insights/product-news/commit-together-with-co-authors/).
The Contributors list cannot show every kind of help.

### Before publishing

1. Confirm the person's preferred name and public address. Copy their
   [GitHub noreply address](https://docs.github.com/en/account-and-profile/reference/email-addresses-reference)
   exactly. A guessed ID can credit someone else. If unsure, use a public
   link and plain-language thanks. Never publish a private address or add
   someone else's [sign-off](https://developercertificate.org/) for them.
2. Check permission to reuse the work and preserve its licence and required
   [notices](NOTICE.md) in the distributed files. For example, for
   [Creative Commons material](https://wiki.creativecommons.org/Best_practices_for_attribution),
   include the title, creator, source and licence where available and say
   what changed. Ask the maintainer if the terms are unclear.
3. Check the [squash message](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/configuring-commit-squashing-for-pull-requests)
   before enabling auto-merge and verify the result on the default branch.
   Keep source links and credits through publication. A mirror or package
   should point back to its source. Publishing alone earns no authorship.
