# The maintainer's comments on the older pages

Kept word for word when the pages were removed on 26 December 2026. The answers are shortened. Where the work stood then is in [the design review](design-review.md).

## On the design review, 11 December

**The receipt after copying, Mac** ("The pill looks flat on a light desktop"). "Yes, I agree, at least in macOS it should be Liquid Glass. And think of the alignment of all of the elements and the padding and everything. I think you can make it better. And also in light mode and dark mode and the background and everything. And the color scheme of the beak marks if you're using the light or dark. Think of those aspects also so that it's clear, looks nice"

- Answer: real glass with the system's shadow, the picker's spacing, quote marks in the shade made for each mode, no extra quotes.

**Settings** ("Three control styles in one card"). "Yes, you can expand these ideas into the other sections of the settings to bring together the things and reorganize things that make sense, that can be easier for the user while providing more customization but not making them go crazy and make it easy and practical and visual and quick"

- Answer: one control for each kind of choice; colours and looks chosen from small pictures; dependent rows under their switch; rows that only report say their state and lead to the page that changes it; everyday rows first.

**Welcome** ("Seven page dots"). "Yes, designing the entire onboarding has to be done very carefully. It has to be improved from scratch based on all of the features that we allow without overwhelming the user but also giving them a good understanding and helping them get set up. So it has to be carefully designed pathway and practical and so on"

- Answer: one path to a first real citation in under a minute; the rest comes when it is useful.

**Reviewing changes, Mac.** "This entire review changes thing, does it make sense? Does it not? How does the user trigger it? Is this the right way of designing it? Should we explore something else? This entire window, how it works, how it does not work, not just this, but overall this entire tool. How does it apply to the different use cases and scenarios? And how can we make it more practical and useful and adapt and be something that users would want to use or, you know, either make it simpler or easier or maybe make it more powerful or whatever?"

- Answer: each problem carries its own fix, with before and after in the row and Undo. The sheet stays for many changes at once. Library jobs get a Library page. Tools show up by kind of document. The alternatives were a list of tasks ("What do you want to do?") or the old layout, polished. Picked: the fix on the finding.

**The library is missing, Mac.** "Yes, this design can be improved a lot. Maybe a more practical layout, maybe let the user choose other things or maybe move around or whatever. Try to explore other options"

- Answer, three options: (1) keep searching the other libraries, with a slim line that says one is skipped, and Find File; (2) list the libraries found on this computer, one press to switch; (3) the message as it was, with the library's name and last folder. Recommended: 1.

**Commands, Mac.** "This entire section also can be improved and made more practical and useful and slightly more powerful for all types of users. I'm trying to think how you handle the typing of the symbol and how the list shows up if everything should be narrow and short or wide and tall or different levels of approaches while making it intuitive but also powerful so that both for keyboard users as well as for mouse users it makes sense. Or other things that we can, you know, put in here or take out of here"

- Answer: grouped by job, a symbol for each, keys at the right, recent ones first. Compare a short list with a tall one. On 26 December the symbol went: actions answer in the list, with a panel.

**Choosing a style, Mac.** "I like this layout but you can iterate upon this trying to make it more practical, trying to make both the selection as well as the remembering as well as the preview and all of that better, nicer across all of the operating systems. Explore different options. Try to get more nuance moving in and out. How do we go back? How do we not? Those kind of things. Explore different UI options. I agree with some of your critiques but there is more"

- Answer: Escape or Back returns with nothing lost; Use Once and Remember in one split button; the preview shows the current choice; favourites at the top.

**A citation in progress, Mac.** "The citation text being a bit bigger itself is not a huge problem, honestly. But the count badge being low contrast is a problem. So you can try out other things. Think of the alignment and the structure and layout and those kind of things also"

- Answer: the bigger text stays and the badge gets contrast. Also to try: one chip for each source, which makes the count unnecessary.

**Results, Mac.** "Yes, you have to think about different kinds of entries. Maybe they not be research papers. What happens when other things are being shown or web pages or URLs or videos or any random thing? Try to think of it from scratch. Can it be more adaptive? Can it make more sense? How can we improve the experience?"

- Answer: the second line follows the kind of thing: site and date, channel and length, court and year, publisher, version. The title line stays the same.

**Before you type, Mac.** "Yes, the tip card feels a little heavier at the moment and I think showing recents makes more sense and the tip card can be redesigned in a different way. And we can have more tips. I think it's very limited right now. Try out different options"

- Answer: recent citations first, the tip as one quiet line, about 20 tips that stop once you use the feature.

**Results, Ubuntu.** "The shelf design in the Ubuntu version is very, very bad. It looks bad. It's not obvious that it can be clicked or whatever. Redesign it properly"

**Results, Windows.** "The shellfin Windows is also not that good. It's a bit too light and it's not obvious on how to interact with it or how it looks. Can we make it similar to the Mac version or will that be forcing it or not look natural? What else can we do? Any other ideas using their components? And also look into the search bar. Can we make it a bit bigger, more prominent with the IBS logo? Can we remove the square rectangle or something? How does it work? Any other ideas? What better thing can we do with the native aspect? And this part is similar to the Ubuntu version. I'm not asking you to make it exactly like the Mac, but I'm asking both of you to explore all of the three of them to see if there are minor changes so that they can look similar and they can be more prominent and we make better use of space and make them look good and so on."

"Also the year text in the row is too close to the margin. Why are these structural problems happening? Try to find the root. Are there other things? What about the preview and other features? Is it on Windows and Linux yet? Why not?"

- Answer: the citation becomes a card with a chevron, as Windows does for things that open; a larger search field without a box; the same space at both ends of a row. The root cause: each system drew its rows by hand, so the engine should say which parts a row has.

**A citation in progress, Windows.** "In the Mac when it is expanded, it opens down instead of up to show a clear distinction. Should we do that in Windows? If so, why and how? And why not? And in Linux also Ubuntu, it's the same. How can we improve it? How can we make it better and more practical?"

- Answer: open down on all three, as both systems' own controls do. Built that night.

**Choosing a style, Ubuntu.** "Is this the recommended format chooser? What do you suggest or recommend? Are there any other better ideas"

**Welcome, Windows.** "How to handle the top status bar of each panel in Windows not only for this screen but of all of the screens? Can we make it seamless? Can we improve it? Any other ideas how to make the branding and everything more balanced and nicer"

**Welcome, Mac.** "The balance of the different elements are not as good. The icons inside the circles are too small and the text and the overall balance can be improved while keeping the logo prominent across all of the screen sizes and making it look nice and polished. And not just this screen, across all of them cohesively"

## On the introduction and picker, 26 December

**Picker** (does the window keep its size?). "how does raycast/alfred handle it? I am conflicted"

- Answer: Raycast lets you choose between one steady size and only the search bar until you type. Alfred grows with each result. In Ibis the citation and the button sit under the list, so a changing height moves the button you are about to press. The vote later that day: one size.

**Introduction.** "better but think of diff kind os users what makes sense, how can we tell me by showing differently? more high level conceptual and other aspects or showcase but fun and inetrestign capture attention and inagination"

- Answer: a short scene first, one paper landing in Word, LaTeX, notes and mail. Then "Where do you write?", and the rest follows that choice.

## Ideas ticked "I'd use this" on Wider than papers, 26 December

Twelve of sixteen were ticked. A tick says "I'd use this"; it is not an order to build.

| Ticked | What it does |
| --- | --- |
| A link to the exact place | Opens the source at that page or minute |
| The minute of a recording | Ibis asks the player where it is |
| Check one citation | In a colleague's draft, without checking it all |
| Pack a draft's sources | Right-click the file, get one folder |
| Reply to reviewers | Quotes and lines follow your manuscript |
| A table that knows its pages | Every number can show where it came from |
| A week of reading | Your marks from several papers on one page |
| A page of a printed book | Photo in, quote with page out |
| Papers in code | Comments that name a paper get checked |
| Sources that disagree | Who says what, side by side |
| Two languages side by side | The original and its translation, each with its page |
| Which version of a method | Your lab notes name the exact protocol you followed |

Not ticked: drag the exact words out; a shelf that lasts; the last slide of a deck; study cards.
