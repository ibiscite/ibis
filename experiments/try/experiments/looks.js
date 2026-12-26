/* Looks and motion. The last opening takes ten times as long. */
window.Looks={...Finder,calm(s,e){
 s.set({q:'tidal',look:e.id=='look-open'});
 if(e.id=='undo')s.set({landed:s.text(),open:false,notice:true,after:'The banks held.'})
}};
{
const openings='wait 900; reveal; wait 650; hide; wait 650; reveal; wait 650; hide; wait 650; reveal; wait 650; hide; wait 650; reveal slow; wait 1300';
const browse='type tidal; wait 1200; down; wait 1000; down; wait 1000; up; wait 1200';
window.EXPERIMENTS.push(...[
{id:'appear',q:'How should the picker appear?',say:'Watch the cursor. Three openings at full speed, then one at a tenth of the speed.',play:openings,
 options:[{name:'At once',set:{appear:'instant'},but:'The page changes in a flash.'},
 {name:'Fade in',set:{appear:'fade'},but:'The words take a moment to clear.'},
 {name:'Grow',set:{appear:'grow'},but:'The letters move as you start to read.'}],
 pick:1,why:'the words stay in place as they appear.'},
{id:'look-open',q:'How should a quick look open?',say:'Watch the right edge. Three looks at full speed, then one at a tenth of the speed.',play:openings,
 options:[{name:'Slide in',set:{lookOpen:'slide'},but:'Your eyes may follow the moving words.'},
 {name:'At once',set:{lookOpen:'instant'},but:'The list disappears in a flash.'}],
 pick:0,why:'you see where the passage came from.'},
{id:'icons',q:'Which buttons belong on the chosen row?',say:'Move down the list to find a passage.',play:browse,
 options:[{name:'All three',set:{icons:'all'},but:'Three buttons compete with the title.'},
 {name:'Just the eye',set:{icons:'eye'},but:'Adding another source takes a trip to Commands.'},
 {name:'None',set:{icons:'none'},but:'Even a quick look takes a trip to Commands.'}],
 pick:1,why:'you can check a passage as you scan.'},
{id:'heading',q:'Does a single list need a heading?',say:'You look through twelve matches for tidal records.',play:'type tidal; wait 1600; down; wait 1300; down; wait 1600',
 options:[{name:'Always',set:{heading:'always'},but:'You pass the same words on every search.'},
 {name:'Only for groups',set:{heading:'groups'},but:'You lose the count when there is just one list.'}],
 pick:1,why:'the first title sits closer to your search.'},
{id:'glass',q:'How clear should the glass be?',say:'You search over a picture of the shore.',play:browse,
 options:[{name:'Clear',set:{glass:'clear'},but:'The picture can draw your eye away from the titles.'},
 {name:'Frosted',set:{glass:'frost'},but:'You lose the outline of the shore.'},
 {name:'Nearly solid',set:{glass:'solid'},but:'You see little of the page behind the list.'}],
 pick:1,why:'you keep the colours of the page while you read.'},
{id:'marker',q:'How should a paper you cited look?',say:'You cited Calder on page 3.',play:browse,
 options:[{name:'A tick',set:{marker:'tick'},but:'A tick can also mean selected.'},
 {name:'Cited on p. 3',set:{marker:'page'},but:'More words beside the title.'},
 {name:'No mark',set:{marker:'none'},but:'You might cite the same paper twice by mistake.'}],
 pick:0,why:'a glance tells you which paper you used.'},
{id:'journal',q:'How much of the journal name do you need?',say:'Two journals cover the same stretch of coast.',play:browse,
 options:[{name:'Full name',set:{journal:'full'},but:'A long name can take a second line.'},
 {name:'Short name',set:{journal:'short'},but:'You have to know what the letters stand for.'}],
 pick:0,why:'you can recognise even an unfamiliar journal.'},
{id:'kind',q:'Should a book look different from a paper?',say:'Find a book among articles and a web page.',play:browse,
 options:[{name:'Different signs',set:{kind:'different'},but:'You have to learn the signs.'},
 {name:'One sign',set:{kind:'same'},but:'Every source looks like a paper.'},
 {name:'No signs',set:{kind:'none'},but:'Only the words tell you what you found.'}],
 pick:0,why:'you can spot the book before reading a title.'},
{id:'undo',q:'Should Ibis offer Undo after you cite?',say:'You paste Calder and keep writing.',play:'type tidal; wait 1200; return; wait 700; write The banks held.; wait 3200',
 options:[{name:'Five seconds to undo',set:{undo:'line'},but:'A message appears after every citation.'},
 {name:'Leave it to Word',set:{undo:'app'},but:'Once you keep writing you may have to undo several things.'}],
 pick:1,why:'you can carry on without another message.'}
].map(e=>({...e,group:'Looks and motion',kit:'Looks'})));
}
