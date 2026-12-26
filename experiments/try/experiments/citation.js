/* The citation. A still is a short sequence of the same presses. */
window.Citation={...Finder,calm(s,e){
 s.reset();for(const action of e.still.split(' '))s.change(action)
}};
window.EXPERIMENTS.push(...[
{id:'many',q:'How should three papers look in one citation?',say:'Add three papers, then take out Calder.',
 still:'add2 add0 add1',play:'wait 900; cite add2; wait 700; cite add0; wait 700; cite add1; wait 950; cite select0; wait 900; cite remove0; wait 1400',
 options:[{name:'Plain text',set:{many:'text'},but:'You have to select a name and press Delete.'},
 {name:'A button for each',set:{many:'buttons'},but:'The buttons take up more room.'}],
 pick:1,why:'each cross shows exactly what will go.'},
{id:'order',q:'How would you move a paper?',say:'Move Fen first. APA always sorts by name.',
 still:'select1 lift',play:'wait 1000; cite select1; wait 900; cite lift; wait 900; cite left; wait 1900',
 options:[{name:'Drag',set:{order:'drag'},but:'You need a steady hand to drop it in the right place.'},
 {name:'Arrow keys',set:{order:'keys'},but:'Moving several places takes several presses.'}],
 pick:0,why:'you can see where to put the paper.'},
{id:'words',q:'Where would you change a citation?',say:'Hide the year and add page 417.',
 still:'edit year field number417',play:'wait 950; cite edit; wait 700; cite year; wait 700; cite field; wait 700; cite number417; wait 1600',
 options:[{name:'Press the word',set:{words:'inline'},but:'The marks under the words stay in view.'},
 {name:'Open Edit',set:{words:'fields'},but:'Even a small change takes an extra press.'}],
 pick:0,why:'the year is already in front of you.'},
{id:'printed',q:'Which page numbers should the citation show?',say:'Take a passage from page 6 of the PDF.',
 still:'take',play:'wait 1300; cite take; wait 1800; cite field; wait 1600',
 options:[{name:'Both numbers',set:{printed:'both'},but:'You see a second number that won’t go into your text.'},
 {name:'Printed page only',set:{printed:'one'},but:'You have to go back to the PDF to check the number.'}],
 pick:0,why:'you can check that page 6 really is page 88.'},
{id:'missing',q:'How should Ibis tell you a page will be left out?',say:'Type p. 417 in a style that uses numbers alone.',
 still:'number417',play:'wait 950; cite field; wait 650; cite number417; wait 2100; cite explain; wait 1200; cite explain; wait 1100',
 options:[{name:'A line below',set:{missing:'line'},but:'The message takes a line from the paper list.'},
 {name:'A mark by the page',set:{missing:'mark'},but:'You have to press the mark to find out why.'}],
 pick:0,why:'you know what will be pasted before you press Return.'},
{id:'formats',q:'How should you compare citation styles?',say:'Look at the same paper in APA, Nature and a short Chicago note.',
 still:'menu style2',play:'wait 950; cite menu; wait 900; cite style1; wait 900; cite style2; wait 2000',
 options:[{name:'All examples',set:{formats:'all'},but:'Long examples make the list harder to scan.'},
 {name:'One example',set:{formats:'one'},but:'You have to move through the list to compare two styles.'}],
 pick:0,why:'you can recognise a style without knowing its name.'}
].map(e=>({...e,group:'The citation',kit:'Citation',size:[684,620]})));
