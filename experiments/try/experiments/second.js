/* Second round: new versions made from the comments on the first. "next" in first.js names the one that follows. */
{
const NEW=[
{id:'start4',many:true,group:'The picker',q:'More ideas for before you type. Which ones would you keep?',say:'Six different ones. Press every one you like, they can be combined or become settings. All of them go as soon as you type.',
 play:'wait 60000',
 options:[{name:'Calm',set:{start:'calm'},but:'Nothing but the search. It teaches you nothing, and nothing distracts you.'},
  {name:'Cite the same again',set:{start:'again'},but:'Whole citations with their pages, ready to repeat. It helps only from the second time on.'},
  {name:'Places that need a source',set:{start:'gaps'},but:'Ibis reads your document for the marks you left. Press one and it searches your words.'},
  {name:'Start with a name',set:{start:'people'},but:'For when you know who, not what. You press once more to reach the paper.'},
  {name:'Pages you saw',set:{start:'covers'},but:'For remembering how it looked. Papers without a PDF have no picture.'},
  {name:'Papers you keep here',set:{start:'kept'},but:'Always in the same place, one key each. You have to put them there yourself.'}],
 pick:1,why:'people often cite the same few papers several times in a chapter, I think. “Places that need a source” is my second.'},
{id:'size2',group:'The picker',q:'One size, or small until you type?',say:'What others do: Raycast and Microsoft’s launcher keep one size, and starting small is a setting. Spotlight grows with its list, but nothing stands below that list. In Ibis the citation and the button do.',
 play:'wait 2200; type tidal; wait 1500; clear; wait 1500; type lamps; wait 1800; return',
 options:[{name:'Always the same',set:{fit:'steady'},but:'With one match there is a gap. It covers more of your page before you type.'},{name:'Small until you type',set:{fit:'small'},but:'You see no papers until you type. It opens once, at the first letter, and then stays.'}],
 pick:0,why:'the citation and the button are what you check last, so they should never move. B could be a setting.'},
{id:'start3',next:'start4',group:'The picker',q:'Which papers should be there before you type?',say:'More ideas, some from our earlier sketches. The document’s actions shrink to one line under the papers in all three.',
 play:'wait 3600; down; wait 900; down; wait 1800; up; up; wait 900',
 options:[{name:'What fits your sentence',set:{start:'fits'},but:'Ibis reads the sentence you just wrote, on your computer only. It will sometimes be wrong, and not every app allows it.'},{name:'Cited in this chapter',set:{start:'chapter'},but:'It never helps with a paper you cite for the first time.'},{name:'What you just had in hand',set:{start:'hand'},but:'Empty when you come straight from writing. Then it shows the papers you cited last.'}],
 pick:2,why:'I think the paper you looked at a moment ago is most often the one you want, and each row says why it is there.'},
{id:'cite2',group:'The picker',q:'Where does the citation still work when it gets long?',say:'You asked about other types and longer ones. Watch one paper, a long name, three papers, footnotes and numbers. The search line is out: two papers already pushed your words away.',
 play:'wait 500; type shape; wait 1900; clear; type harbour l; wait 2300; clear; type calder; add; type vale; add; type fen; add; wait 2700; none; style Footnotes; type shape; wait 2700; style IEEE; wait 1800',
 options:[{name:'In the chosen row',set:{cite:'row'},but:'Long ones are cut, and with several papers it moves to the bottom anyway.'},
  {name:'In the button bar',set:{cite:'bar'},but:'The buttons leave room for one short citation.'},
  {name:'Its own line at the bottom',set:{cite:'bottom',grow:true},but:'Furthest from your words. It takes a second line when it needs one.'}],
 pick:2,why:'every example here fits whole. I recommended the row before; the long ones changed that.'},
{id:'size',next:'size2',group:'The picker',q:'Should the window always keep its size?',say:'Your question. Watch the lower edge while the list gets shorter and longer.',
 play:'wait 1200; type fen; wait 1500; type  ice; wait 2000; back 4; wait 1200; clear; type sedge; wait 1800; clear; type tidal; wait 1500',
 options:[{name:'Always the same',set:{fit:'steady'},but:'One match leaves a gap.'},{name:'Fits at once',set:{fit:'now'},but:'The edge and the button move with almost every letter.'},{name:'Fits when you pause',set:{fit:'pause'},but:'It still moves, just after you stop, when you may be reaching for the button.'}],
 pick:0,why:'nothing moves under your eyes or your pointer, and the button is always in one place.'},
{id:'start2',next:'start3',group:'The picker',q:'Good idea, better drawn: what is there before you type?',say:'You liked the idea, not how it looked. All three go as soon as you type. Here Word is in front.',
 play:'wait 3200; type tidal; wait 1400; clear; wait 2500',
 options:[{name:'Rows below the papers',set:{start:'list'},but:'Two papers instead of four.'},{name:'One line, only when it matters',set:{start:'single'},but:'You don’t learn what else Ibis can do here.'},{name:'Three tiles above',set:{start:'tiles'},but:'They stand before the papers, which you want most often.'}],
 pick:0,why:'papers stay first, the arrow keys can go on into the actions, and each says what it found.'},
{id:'rows2',group:'Looks',q:'All three row sizes will be in Settings. Which one comes first?',say:'As you said: a setting with a proper default. Large adds a sentence from the paper.',
 play:'wait 500; type tidal; wait 2400; down; wait 500; down; wait 500; down; wait 1500',
 options:[{name:'Small',set:{rows:1},but:'Six papers, but no journal, and long titles are cut.'},{name:'Medium',set:{rows:2},but:'Four papers.'},{name:'Large',set:{rows:3},but:'Three papers, and more to read each time.'}],
 pick:1,why:'the second line is often how you tell two papers apart.'},
{id:'chosen2',kit:'Systems',group:'Looks',q:'Should the chosen row look like each system, or the same everywhere?',say:'It changes the accent color, as people do in their system settings. Press a color to try it, or More contrast.',
 options:[{name:'Each system’s own way',set:{way:'own'},but:'Strong on the Mac, where row and button are then both in color.'},{name:'One quiet tint everywhere',set:{way:'same'},but:'It is nobody’s own look, so it can feel foreign on each system.'}],
 pick:0,why:'it is what people already see: white on the accent color on the Mac, a grey row with a small bar on Windows, a light tint on Linux.'},
];
const all=window.EXPERIMENTS,repair=all.filter(e=>e.id=='repair');
window.EXPERIMENTS=[...NEW.slice(0,4),...repair,...NEW.slice(4),...all.filter(e=>e.id!='repair')];

// Three systems at once: the same rows in the way each one marks a chosen row
const COLORS=[['Blue','#0a66e0'],['Purple','#8b46b8'],['Green','#2f8a45'],['Yellow','#f2c02c'],['Grey','#73777d'],['Ibis red','#b5331a']];
const P=window.Likeness.PAPERS,ROWS=[P[0],P[1]];
const DOC='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" aria-hidden="true"><path d="M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6"/></svg>';
class Session{constructor(){this.views=[];this.zero()}zero(){this.c=0;this.hi=false;this.sel=1}reset(){this.zero();this.draw()}set(o){Object.assign(this,o);this.draw()}draw(){this.views.forEach(v=>v.draw())}calm(){}}
class Stage{
 constructor(el,s,o){this.s=s;this.o=o;this.el=el;el.classList.add('lk','sy');el.style.aspectRatio='620/640';
  el.innerHTML='<div class="in" style="width:620px;height:640px"></div>';this.in=el.firstChild;
  new ResizeObserver(()=>{this.in.style.transform=`scale(${el.clientWidth/620})`}).observe(el);
  el.onclick=e=>{const b=e.target.closest('[data-c1],[data-hi],[data-r]');if(!b)return;s.onTouch?.();const d=b.dataset;s.set(d.c1?{c:+d.c1}:d.r?{sel:+d.r}:{hi:!s.hi});this.el.querySelector(d.c1?`[data-c1="${d.c1}"]`:d.r?`[data-r="${d.r}"]`:'[data-hi]').focus({preventScroll:true})};
  s.views.push(this);this.draw()}
 draw(){const s=this.s,[name,c]=COLORS[s.c];this.in.className='in '+this.o.way+(s.hi?' hi':'');this.in.style.setProperty('--a',c);this.in.style.setProperty('--on',name=='Yellow'?'#1b1500':'#fff');
  this.in.innerHTML=`<div class="sw">${COLORS.map((x,k)=>`<button data-c1="${k}" class="${k?'':'main1'}" aria-pressed="${k==s.c}" aria-label="${x[0]}" title="${x[0]}"><i style="background:${x[1]}"></i></button>`).join('')}<span>${name}</span><button class="con" data-hi="1" aria-pressed="${s.hi}">More contrast</button></div>`+
  [['mac','Mac','Paste into Word'],['win','Windows','Paste into Word'],['gno','Linux','Paste into Writer']].map(([k,n,b])=>`<section class="${k}"><h5>${n}</h5><div class="card"><div>${ROWS.map((p,i)=>`<button class="ro" data-r="${i}" aria-pressed="${i==s.sel}">${DOC}<span><b>${p.t}</b><small>${p.f} ${p.a} · ${p.y} · ${p.j}</small></span></button>`).join('')}</div><footer><span class="go2">${b}</span></footer></div></section>`).join('')}
}
async function play(s,_,sig){const nap=ms=>new Promise(r=>setTimeout(r,ms));s.reset();for(const [ms,o] of [[1500,{sel:0}],[700,{sel:1}],[1300,{c:1}],[1400,{c:3}],[1700,{c:4}],[1500,{c:5}],[1500,{c:0}],[900,{hi:true}],[2200,{hi:false}]]){await nap(ms);if(sig.aborted)return;s.set(o)}}
window.Systems={Session,Stage,play};
}
