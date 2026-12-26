/* Finding. Still frames use the same search and actions as playback. */
window.Finding={...Finder,calm(s,e){
 s.set({q:e.still});if(e.action)s.act(e.action)
}};
window.EXPERIMENTS.push(...[
{id:'clues',q:'How many clues must fit?',say:'You remember ice and last spring. Was the author Calder?',
 still:'Calder ice spring',play:'type Calder; wait 1100; type  ice; wait 1200; type  spring; wait 2800',
 options:[{name:'Best fits first',set:{clues:'rank'},but:'You have to check which clues fit.'},
 {name:'Every clue',set:{clues:'all'},but:'One wrong clue can hide the paper.'}],
 pick:0,why:'a wrong name needn’t hide a paper.'},
{id:'two-lines',q:'Should matches inside papers have their own list?',say:'You remember reading about lamps near the shore.',
 still:'lamps',play:'wait 500; type lamps; wait 1800; down; wait 1300; down; wait 1800',
 options:[{name:'One list',set:{matches:'mixed'},but:'A passage can push a title down.'},
 {name:'Titles first',set:{matches:'split'},but:'Good passages can slip out of view.'}],
 pick:1,why:'you can see where the words came from.'},
{id:'none',q:'What should you see when nothing matches?',say:'You try “winter fog”. Neither word alone is quite enough.',
 still:'winter fog',play:'type winter; wait 1100; type  fog; wait 3900',
 options:[{name:'Near matches',set:{miss:'near'},but:'You may mistake one for a match.'},
 {name:'Look online',set:{miss:'web'},but:'You leave your library before trying a shorter search.'},
 {name:'Offer both',set:{miss:'both'},but:'The offer takes the space of a paper.'}],
 pick:2,why:'you can check familiar titles before sending any words.'},
{id:'editions',q:'Should two editions share a row?',say:'Calder revised the paper. Your notes refer to the first edition.',
 still:'shape',play:'wait 500; type shape; wait 2600; find expand; wait 1000; down; wait 1600; find expand; wait 1700',
 options:[{name:'One row',set:{editions:'fold'},but:'It takes a press to see both dates.'},
 {name:'Two rows',set:{editions:'apart'},but:'The same title takes up twice the space.'}],
 pick:1,why:'the year helps you find your notes.'},
{id:'outside',q:'Where should online results appear?',say:'You have one paper on channels. Look online for more.',
 still:'channels',action:'online',play:'type channels; wait 1200; find online; wait 1600; down; wait 1800',
 options:[{name:'Switch lists',set:{outside:'switch'},but:'It’s harder to see which papers you own.'},
 {name:'Below yours',set:{outside:'below'},but:'You may need to scroll.'}],
 pick:1,why:'your papers stay together.'},
{id:'around',q:'How should you see related papers?',say:'Start with Calder’s channels and follow the papers that cite it.',
 still:'shape',action:'related',play:'type shape; wait 1300; find related; wait 1500; down; wait 1200; down; wait 1800',
 options:[{name:'In words',set:{around:'words'},but:'You have to compare the dates yourself.'},
 {name:'By date',set:{around:'time'},but:'Long titles have less room.'}],
 pick:0,why:'you can see the link at a glance.'}
].map(e=>({...e,group:'Finding',kit:'Finding',size:[684,624]})));
