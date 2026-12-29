# Contributing to Ibis

Bug reports and feature requests are welcome through the [GitHub issue forms](https://github.com/ibiscite/ibis/issues/new/choose).
The maintainer triages reports and decides what work to take on.

- For a bug, include the Ibis version, operating system, what happened, what you expected, and the steps to reproduce it.
- For a feature request, describe what you are trying to do and what change would help.

Issues and comments are public. Use invented examples and omit private library
records, document text, clipboard contents, file paths and screenshots of private work.
Report vulnerabilities through the [private channels in the security policy](SECURITY.md).

Ibis development is led by the maintainer and their agents. Outside pull requests
and code contributions are not accepted.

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
  a review or test the person confirmed. Record tool assistance separately.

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
