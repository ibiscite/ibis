/* The shared likeness of the picker. An experiment only names what differs ("set"); everything else stays the same.
   One Session holds what the person does; every Stage draws the same Session in its own way, so A and B always match. */
{
const svg=(p,v='0 0 24 24')=>`<svg viewBox="${v}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${p}</svg>`;
const I={doc:svg('<path d="M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6"/>'),eye:svg('<path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>'),
clip:svg('<path d="M20 11l-8.5 8.5a5 5 0 0 1-7-7L13 4a3.4 3.4 0 0 1 4.8 4.8l-8.4 8.4a1.7 1.7 0 0 1-2.4-2.4L14.5 7"/>'),plus:svg('<path d="M12 5v14M5 12h14"/>'),
bird:'<svg viewBox="150 170 760 820" aria-hidden="true"><g transform="translate(-40.103 -81.002) scale(10.71527)"><path d="M36 80C35 70 30 62 32 52 33.5 45 36.5 40.5 41 38" fill="none" stroke="#C23A1C" stroke-width="8.5" stroke-linecap="round"/><path d="M41 25C62 25.5 77 39 84.5 69 75 50 63 41.5 43 43.2z" fill="#C23A1C"/><circle cx="41" cy="34.5" r="9.5" fill="#C23A1C"/></g></svg>',
q:'<svg class="qm" viewBox="0 0 62 46" fill="currentColor" aria-hidden="true"><path d="M26 0C10 5 1 16 1 31a11 11 0 1 0 13-11C15 12 19 6 26 0zM59 0C43 5 34 16 34 31a11 11 0 1 0 13-11C48 12 52 6 59 0z"/></svg>'};
const esc=s=>String(s).replace(/[&<>"]/g,c=>'&#'+c.charCodeAt(0)+';');
// Invented papers. s: a sentence inside the paper, p: its printed page, n: the sentence before it.
const P=[
['The shape of tidal channels','Tavi','Calder',2020,'Coastal Field Notes',412,'Each channel had been cut twice.','The smallest channels, branching between the reeds, moved the most after each storm.'],
['Tidal currents beneath winter ice','Nilo','Fen',2021,'Shoreline Studies',88,'Under the ice the water kept its hours.','The current turned an hour before the surface showed it.'],
['A century of tidal records','Nilo','Aster',2025,'Coastal Field Notes',17,'The keeper’s books are not complete.','Residents dated the great tide by what it carried away, not by the year.'],
['Sediment in tidal creeks','Cora','Dale',2015,'Shoreline Studies',203,'Mud settles where the water rests.','A single storm left more mud than the ten quiet years before it.'],
['Tidal exchange in sheltered bays','Ivo','Wren',2016,'Coastal Field Notes',61,'We returned every month.','What the pilots knew was seldom written down.'],
['Birdsong at the tidal edge','Juno','Marsh',2017,'Shoreline Studies',9,'The reed beds fall silent in stages.','Birds near the lamps sang earlier than those in the dark.'],
['Restoring the tidal meadow','Cora','Sedge',2022,'Coastal Field Notes',130,'The wall was opened in spring.','The meadow took back its old channels within two winters.'],
['Tidal flats at low light','Mira','Fen',2020,'Shoreline Studies',44,'We worked without lamps.','At dusk the flats look level and are not.'],
['The changing shoreline of Reed Bank','Ivo','Brae',2021,'Coastal Field Notes',5,'No two charts agree.','The bank had moved a full field east by the second survey.'],
['Lamps along the shore','Juno','Vale',2022,'Shoreline Studies',71,'The harbour kept a lamp book.','The lamps along the shore were lit earlier each winter.'],
['Winter birds of West Sound','Juno','Sedge',2021,'Coastal Field Notes',33,'Counts were made at dawn.','The flocks arrived later in warm years.'],
['Seagrass around Silver Reach','Lina','Sedge',2020,'Shoreline Studies',150,'The beds are older than the harbour.','Seagrass returned first where the boats no longer anchored.'],
['Channels the charts forgot','Tavi','Calder',2023,'Shoreline Studies',28,'Some names outlive their water.','Fishermen still steer by a channel that closed in their grandfathers’ time.'],
['Harbour lights and their keepers','','Reed Bank Harbour and Lighthouse Authority',2019,'Annual report',14,'Every keeper signed the book.','No light was left unwatched.'],
['Cloud cover over Grey Isle','Nilo','Brae',2022,'Coastal Field Notes',90,'The record begins in fog.','Clear mornings were rarer than the almanac claims.'],
].map((r,i)=>({i,t:r[0],f:r[1],a:r[2],y:r[3],j:r[4],p:r[5],n:r[6],s:r[7]}));
const RECENT=[9,0,2,6,3,10];
const words=s=>s.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
P.forEach(p=>{p.tw=words(p.t);p.aw=words(p.f+' '+p.a+' '+p.y+' '+p.j);p.sw=words(p.n+' '+p.s)});
const hit=(list,w)=>list.some(x=>x.startsWith(w));
function search(q){let m=q.match(/^(.*\D)\s(\d{1,4})\s*$/),page=null;if(m&&!/^(19|20)\d\d$/.test(m[2])){q=m[1];page=m[2]}
 const w=words(q);if(!w.length)return{list:RECENT.map(i=>P[i]),head:'Cited here recently',page:null,w,inside:new Set()};
 const out=[];for(const p of P){const T=w.every(x=>hit(p.tw,x)||hit(p.aw,x));if(T)out.push([w.filter(x=>hit(p.tw,x)).length+(hit(p.aw,w[0])?1:0)+1,p,false]);else if(w.every(x=>x.length<3||hit(p.sw,x)||hit(p.tw,x)||hit(p.aw,x)))out.push([0,p,true])}
 out.sort((a,b)=>b[0]-a[0]||a[1].i-b[1].i);return{list:out.map(o=>o[1]),inside:new Set(out.filter(o=>o[2]).map(o=>o[1].i)),head:'Best matches',page,w}}
const marked=(s,w)=>esc(s).replace(/[\p{L}\p{N}’]+/gu,x=>w.some(y=>y.length>2&&x.toLowerCase().startsWith(y))?`<mark>${x}</mark>`:x);
const STYLES=['APA','IEEE','Footnotes'];
// What stands there before you type, for the document in front
const DOING=[['<path d="M9 11l3 3 8-8M20 12v7H4V5h11"/>','Check the citations','1 to look at'],['<path d="M4 6h16M4 12h16M4 18h10"/>','Cited in this document','7 papers'],['<path d="M12 4v11M7 11l5 5 5-5M5 20h14"/>','Save its references','.bib file']];
const START={
 list:{h:132,html:()=>`<div class="head in2">Chapter 2.docx</div>`+DOING.map(d=>`<button class="r one do" data-do="none" tabindex="-1">${svg(d[0])}<span class="tx"><b>${d[1]}</b><small>${d[2]}</small></span></button>`).join('')},
 single:{h:52,top:true,html:()=>`<div class="note1">${svg(DOING[0][0])}<span>1 citation in this document needs a look</span><button class="chip" data-do="none" tabindex="-1">Show</button></div>`},
 tiles:{h:86,top:true,html:()=>`<div class="tiles">${DOING.map(d=>`<button data-do="none" tabindex="-1">${svg(d[0])}<b>${d[1]}</b><small>${d[2]}</small></button>`).join('')}</div>`}};
// The same, with other papers first: which ones, why each is there, and one line for the document
const doc1=()=>`<button class="r one do doc1" data-do="none" tabindex="-1">${svg(DOING[0][0])}<span class="tx"><b>Chapter 2.docx</b><small>1 citation to look at, 7 cited ›</small></span></button>`;
Object.assign(START,{
 fits:{h:42,html:doc1,head:'Fits your sentence',papers:[0,3,6],said:['smallest','channels','storm','move']},
 chapter:{h:42,html:doc1,head:'Cited in this chapter',papers:[9,0,2],tag:['4 times','twice','once']},
 hand:{h:42,html:doc1,head:'Just now',papers:[9,0,6],tag:['Selected in Zotero','Open on page 412','Link you copied']}});
// Six more, really different. full(sel) draws the whole list area; cites are the lines at the bottom, if there is one.
const row=(k,on,b,small,do_='')=>`<button class="r ${on?'on strong':''}" ${do_||`data-row="${k}"`} tabindex="-1">${svg('<path d="M5 6h14v10H9l-4 4z"/>')}<span class="tx"><b>${b}</b><small>${small}</small></span></button>`;
const GAPS=[['calder','the smallest channels move the most','You left “calder?”'],['lit earlier','the lamps were lit earlier every year','You left “lamps, 2022?”'],['bank moved','nobody agrees where the bank was','You left “?”']];
Object.assign(START,{
 calm:{h:0,head:'',papers:[],full:()=>'<p class="calm">Type a name, a title, or what it said.</p>'},
 again:{h:0,head:'Cited last',papers:[9,0,2],cites:['(Vale, 2022, p. 71)','(Calder, 2020; Fen, 2021)','(Aster, 2025, p. 17)'],full(sel){return this.cites.map((c,k)=>row(k,k==sel,c,['Lamps along the shore · 2 minutes ago','The shape of tidal channels, and one more · this morning','A century of tidal records · yesterday'][k])).join('')}},
 gaps:{h:0,head:'3 places in Chapter 2 still need a source',papers:[],full:()=>GAPS.map((g,k)=>row(k,k==0,'… '+g[1]+' …',g[2],`data-do="say" data-v="${g[0]}"`)).join('')},
 people:{h:0,head:'Start with a name',papers:[],full:()=>`<div class="who">${[['Calder',2],['Sedge',3],['Fen',2],['Vale',1],['Brae',2],['Marsh',1]].map(w=>`<button data-do="say" data-v="${w[0].toLowerCase()}" tabindex="-1"><i>${w[0][0]}</i><b>${w[0]}</b><small>${w[1]} ${w[1]==1?'paper':'papers'}</small></button>`).join('')}</div>`},
 covers:{h:0,head:'Pages you saw lately',papers:[9,0,6,2],full(sel){return `<div class="cov">${this.papers.map((i,k)=>`<button data-row="${k}" class="${k==sel?'on':''}" tabindex="-1"><span class="th t${k}"><b>${esc(P[i].t)}</b>${'<i></i>'.repeat(k%2?5:9)}</span><small>${esc(P[i].a)}, p. ${P[i].p}</small></button>`).join('')}</div>`}},
 kept:{h:42,html:()=>`<button class="r one do doc1" data-do="none" tabindex="-1">${svg('<path d="M12 5v14M5 12h14"/>')}<span class="tx"><b>Keep another paper here</b><small>up to eight</small></span></button>`,head:'Kept for this chapter',papers:[0,6,9],tag:['⌘1','⌘2','⌘3']}});
const BASE={cite:'bottom',chosen:'strong',lead:'title',rows:2,start:'papers',one:'empty',look:'sentence',place:'sentence',button:'where',land:'glow',page:'field',said:'sentence',fit:'steady',app:'Word'};

class Session{
 constructor(){this.views=[];this.reset()}
 reset(o={}){Object.assign(this,{q:'',sel:0,picks:[],look:false,open:true,landed:null,typed:null,style:0},o);this.find();this.draw()}
 find(){Object.assign(this,search(this.q))}
 get list1(){return this.list[Math.min(this.sel,this.list.length-1)]}
 get pg(){return this.typed||this.page}
 text(){if(this.over&&!this.q&&!this.picks.length)return this.over;const a=this.picks.length?this.picks.map(i=>P[i]):this.list1?[this.list1]:[];if(!a.length)return'';const st=STYLES[this.style];
  if(st=='IEEE')return '['+a.map(p=>[7,12,3][p.i%3]+p.i).sort((x,y)=>x-y).join(', ')+']';
  if(st=='Footnotes')return a.map((p,k)=>`${p.f?p.f+' ':''}${p.a}, “${p.t},” ${p.j} (${p.y})${this.pg&&k==a.length-1?`: ${this.pg}`:''}`).join('; ')+'.';
  return '('+a.map((p,k)=>`${p.a}, ${p.y}${this.pg&&k==a.length-1?`, p. ${this.pg}`:''}`).join('; ')+')'}
 set(o){Object.assign(this,o);if('q'in o){this.sel=0;this.typed=null;this.find()}this.draw()}
 move(d){this.set({sel:Math.max(0,Math.min(this.list.length-1,this.sel+d))})}
 add(){const p=this.list1;if(p&&!this.picks.includes(p.i))this.set({picks:[...this.picks,p.i],q:''})}
 enter(){const t=this.text();if(t)this.set({landed:t,open:false,look:false})}
 draw(){for(const v of this.views)v.draw()}
}

let made=0;
class Stage{
 constructor(el,session,set={},size=[684,590]){this.s=session;this.o={...BASE,...set};[this.w,this.h]=size;this.el=el;el.classList.add('lk');el.style.aspectRatio=`${this.w}/${this.h}`;
  el.innerHTML=`<div class="in" style="width:${this.w}px;height:${this.h}px"><div class="page"></div><div class="pk"><div class="main"><div class="find">${I.bird}<div class="box"><div class="ghost"></div><input aria-label="Search" spellcheck="false" autocomplete="off" autocapitalize="off"></div><span class="more"></span><button class="x" data-do="clear" aria-label="Clear">×</button></div><div class="mid" style="display:contents"></div></div><div class="pane"></div></div></div>`;
  const $=c=>el.querySelector(c);this.$={in:$('.in'),page:$('.page'),pk:$('.pk'),input:$('input'),ghost:$('.ghost'),more:$('.more'),x:$('.x'),mid:$('.mid'),pane:$('.pane')};
  if(this.w>1100)this.$.page.style.cssText='--pw:780px;--pad:90px';else if(this.w>800)this.$.page.style.cssText='--pw:700px;left:372px';
  new ResizeObserver(()=>{this.$.in.style.transform=`scale(${el.clientWidth/this.w})`}).observe(el);
  this.$.input.oninput=()=>{this.touch();this.s.set({q:this.$.input.value})};
  this.$.input.onkeydown=e=>{this.own();const k=e.key,s=this.s;let ok=true;if(k=='ArrowDown')s.move(1);else if(k=='ArrowUp')s.move(-1);else if(k=='Enter')e.shiftKey?s.add():s.enter();else if(k=='Backspace'&&!s.q&&s.picks.length)s.set({picks:s.picks.slice(0,-1)});else if(k=='Escape')this.$.input.blur();else ok=false;if(ok){this.touch();e.preventDefault()}e.stopPropagation()};
  el.onclick=e=>{const b=e.target.closest('[data-row],[data-do]');this.touch();if(!b){if(!this.s.open)this.again();return}const s=this.s,d=b.dataset;
   if(d.row)s.set({sel:+d.row});if(d.do=='look')s.set({look:!s.look});if(d.do=='say')s.set({q:d.v});if(d.do=='add')s.add();if(d.do=='go')s.enter();if(d.do=='style')s.set({style:(s.style+1)%STYLES.length});if(d.do=='clear')s.set({q:''});
   if(d.do=='page'){s.set({typed:String(s.list1.p)})}
   if(s.open&&d.do!='page')this.$.input.focus({preventScroll:true})};
  this.sky=SKY.replaceAll('lksky','lksky'+(++made));session.views.push(this);this.draw()}
 touch(){this.s.onTouch?.();this.own()}
 // Before you type, a version may bring its own papers
 own(){const s=this.s,e=!s.q&&START[this.o.start];if(!s.q){Object.assign(s,search(''));if(e?.papers&&!s.picks.length){s.list=e.papers.map(i=>P[i]);if(e.said){s.inside=new Set(e.papers);s.w=e.said}}}s.over=e?.cites?e.cites[Math.min(s.sel,2)]:null;return e?.papers&&!s.picks.length?e:null}
 again(){this.s.reset();this.$.input.focus({preventScroll:true})}
 row(p,k){const o=this.o,s=this.s,on=k===s.sel,by=`${p.f&&p.f+' '}${p.a} · ${p.y} · ${p.j}`,ins=s.inside?.has(p.i);let a=esc(p.t),b=esc(by);
  if(o.lead=='who'){a=`${esc(p.a)}, ${p.y}`;b=`${esc(p.t)} · ${esc(p.j)}`}
  if(ins){if(o.said=='sentence'){a=marked(p.s,s.w);b=`${esc(p.a)}, ${p.y} · ${esc(p.t)} · p. ${p.p}`}else b=`${esc(p.a)}, ${p.y} · ${marked(p.s,s.w)}`}
  const mine=on&&o.cite=='row'&&!s.picks.length?`<span class="mine">${I.q}<span class="cut">${this.cite()}</span></span>`:'';
  const third=o.rows==3?`<small class="q3">${marked(p.s,s.q?s.w:[])}</small>`:'';if(o.rows==3&&ins){a=esc(p.t);b=esc(by)}
  if(o.rows==1)b=`${esc(p.a)}, ${p.y}`;
  return `<button class="r ${o.rows==1?'one':o.rows==3?'three':''} ${on?'on '+o.chosen:''}" data-row="${k}" tabindex="-1">${s.picks.includes(p.i)?svg('<path d="M5 13l4 4L19 7"/>'):I.doc}<span class="tx"><b>${a}</b><small>${b}</small>${third}</span>${this.tag?.[p.i]?`<span class="why">${this.tag[p.i]}</span>`:''}${mine}${on?`<span class="ic">${mine?'':`<span>${I.clip}</span><span data-do="add">${I.plus}</span>`}<span data-do="look">${I.eye}</span></span>`:''}</button>`}
 cite(){const s=this.s,t=esc(s.text());if(this.o.page!='field'||!t||s.style||(s.over&&!s.q&&!s.picks.length))return t;return s.pg?t:`${t.slice(0,-1)}, <span class="pf" role="button" data-do="page">add page</span>)`}
 go(){const o=this.o,s=this.s;const n=o.button=='cite'?'Cite':o.button=='text'?esc(s.text()):`Paste into ${o.app}`;return `<button class="go" ${s.text()?'':'disabled'} data-do="go" tabindex="-1">${n}<kbd>↩</kbd></button>`}
 draw(){const s=this.s,o=this.o,$=this.$,mine=this.own();this.tag=mine?.tag&&Object.fromEntries(mine.papers.map((p,k)=>[p,mine.tag[k]]));
  const cap=s.landed?` <span class="landed ${o.land=='glow'?'glow':''}">${esc(s.landed)}</span>.`:' <span class="caret"></span>';
  const key=s.landed||'';if(this.doc!==key){this.doc=key;$.page.innerHTML=`<h4>How a shoreline remembers</h4><p>Salt marshes keep a record of every season. After a storm, water cuts new paths, and the smallest channels move the most${cap}</p>${this.sky}<p>The pattern is not random. Where the reeds stand close together the banks hold, and the same bend returns year after year. We walked the shore each month and marked the waterline at six stations.</p><p>What follows is a short account of those visits, and of the older surveys they can be compared with.</p>`}
  $.pk.hidden=!s.open;if(!s.open)return;
  const look=s.look&&s.list1;$.pk.classList.toggle('look',!!look);$.pk.classList.toggle('side',o.place=='side');
  // Where it opens
  let x=(this.w-640)/2,y=150,H=432;const c=$.page.querySelector('.caret');if(c){let t=0,l=0,n=c;while(n&&n!==$.in){t+=n.offsetTop;l+=n.offsetLeft;n=n.offsetParent}y=t+c.offsetHeight+8;l-=$.page.offsetWidth/2;if(this.w>1100)x=Math.max(16,Math.min(this.w-656,l-60))}
  if(this.w>800&&this.w<=1100)x=14;if(o.place=='middle')y=this.h*.25-27;if(o.place=='side'){x=this.w-340;y=0;H=this.h}
  if(o.fit=='small'){if(!s.q&&!s.picks.length)H=54}else if(o.fit!='steady'){const need=54+24+48+66+Math.min(4,Math.max(1,s.list.length))*56;if(o.fit=='now')this.H=need;else if(need!=this.need){this.need=need;clearTimeout(this.timer);this.timer=setTimeout(()=>{this.H=need;this.draw()},this.H?650:0)}H=this.H||=H}
  $.pk.classList.toggle('fits',o.fit!='steady');$.pk.style.cssText=`left:${x}px;top:${y}px;height:${H}px`;
  if($.input.value!==s.q)$.input.value=s.q;$.input.placeholder='Search references';$.x.hidden=!s.q;
  $.ghost.innerHTML=o.page=='hint'&&s.q&&s.list1&&!s.pg?`${esc(s.q)}<i>    then a number adds the page</i>`:'';
  const many=s.picks.length>1||(s.picks.length&&s.q),bottom=(o.cite=='bottom'||(o.cite=='row'&&s.picks.length))&&!!s.text();
  $.more.innerHTML=o.cite=='search'&&s.text()?`<span class="inline">${I.q}${this.cite()}</span>`:'';
  const acts=o.start=='actions'&&!s.q,early=!s.q&&!s.picks.length&&START[o.start];let room=H-54-24-48-(bottom?60:0)-(acts?50:0)-(early?early.h:0);const rh=o.rows==1?36:o.rows==3?80:56,n=Math.floor(room/rh),L=s.list,from=Math.max(0,s.sel-n+1);
  let html=`<div class="head">${mine?mine.head:s.head}${s.q?` <span>${L.length}</span>`:''}</div>`;
  if(acts)html=`<div class="acts">${['Cited in this chapter','Check this document','Save its references'].map(t=>`<span class="chip">${t}</span>`).join('')}</div>`+html;
  let list=L.slice(from,from+n).map((p,k)=>this.row(p,from+k)).join('')||'<p class="none">No matches. Try a word from the title, or what the paper said.</p>';
  if(early?.full&&mine)list=early.full(s.sel);
  if(L.length==1&&s.q&&o.one!='empty'){const p=L[0];if(o.one=='sentence')list+=`<div class="fill">${esc(p.n)} <mark>${esc(p.s)}</mark><small>Page ${p.p}</small></div>`;else{const more=P.filter(z=>z.a==p.a&&z!=p).slice(0,2);if(more.length)list+=`<div class="fill list"><small>Also by ${esc(p.a)}</small>${more.map(z=>this.row(z,-1)).join('')}</div>`}}
  if(early?.top)html=early.html()+html;html+=`<div class="rows">${list}${early?.html&&!early.top?early.html():''}</div>`;
  if(bottom)html+=`<div class="cite ${o.grow?'grow':''}">${I.q}<span class="t"><span class="cut">${this.cite()}</span></span><span class="e">Edit ⌄</span></div>`;
  html+=o.place=='side'?`<div class="foot"><span class="sp"></span>${this.go()}</div>`:o.cite=='bar'?`<div class="foot"><span class="sp">${I.q}<span class="cut">${this.cite()}</span></span><button class="chip" data-do="style" tabindex="-1">${STYLES[s.style]} ⌄</button><span class="chip"><kbd>⌘K</kbd></span>${this.go()}</div>`:`<div class="foot"><button class="chip" data-do="style" tabindex="-1">${STYLES[s.style]} ⌄</button><span class="sp"></span><span class="chip">Commands <kbd>⌘K</kbd></span>${this.go()}</div>`;
  $.mid.innerHTML=html;
  $.pane.style.display=look?'':'none';if(look){const p=s.list1,said=`<p class="said"><span class="near">${esc(p.n)}</span> ${o.look=='page'?'':`<mark>${esc(p.s)}</mark>`}</p>`;
   $.pane.innerHTML=`<h5>${esc(p.t)}</h5><small>${esc(p.f)} ${esc(p.a)} · ${p.y} · ${esc(p.j)}</small>${o.look=='page'?'':said}${o.look=='sentence'?'<div class="fold"></div>':`<div class="fold"><div class="sheet"><h6>${esc(p.t)}</h6><div>${LOREM[0]}<p>${esc(p.n)} <mark>${esc(p.s)}</mark> ${LOREM[1]}</p>${LOREM[2]}</div></div></div>`}<footer><span>Page ${p.p}</span><span class="chip" style="flex:none">Open PDF</span><button class="chip" data-do="page" tabindex="-1" style="flex:none">Cite this page</button></footer>`}
 }
}
const LOREM=['<p>The first measurements were made at sunrise, before the wind had time to roughen the water. At six stations along the shore we marked the waterline with short willow stakes and noted the hour.</p><p>Observations at the northern station were harder. The mud there is soft, and the stakes leaned within days of being set, so we replaced them with stones that could be seen from the path.</p>','Larger ones kept their course for the whole season, even where the bank had been cut back by ice.','<p>We returned every month. On each visit the depth was taken twice, once on the way out and once on the way home, and the two were averaged only when they differed by less than a hand.</p><p>What the record shows is a shore that repeats itself. A bend that vanished in autumn was back by spring, a few steps from where it had been, as though the marsh remembered it.</p><p>Two visits were lost to fog. We left those rows empty and did not fill them by guessing.</p><p>The survey was repeated in spring, when the banks are lowest. Two boats kept to the inner passage and one did not.</p>'];
const SKY='<svg viewBox="0 0 600 215" preserveAspectRatio="none" aria-hidden="true"><defs><linearGradient id="lksky" x2="0" y2="1"><stop stop-color="#f4c58b"/><stop offset=".6" stop-color="#e88674"/><stop offset="1" stop-color="#8a6787"/></linearGradient></defs><rect width="600" height="126" fill="url(#lksky)"/><circle cx="425" cy="50" r="24" fill="#ffe9b8"/><path d="M0 108q80-12 160 0t170-2 270 0v109H0z" fill="#437d99"/><path d="M0 135q120-14 240 2t360-4v82H0z" fill="#376b88"/><path d="M0 162q150-14 300 0t300-2v55H0z" fill="#2b5272"/><path d="M0 188q170 10 330-6t270 6v27H0z" fill="#1f3a5c"/></svg>';

// A scene is a short text: "type tidal; wait 900; down; look; return"
async function play(s,scene,sig){const nap=ms=>new Promise(r=>setTimeout(r,ms));s.reset();
 for(const st of scene.split(';').map(x=>x.trim()).filter(Boolean)){if(sig.aborted)return;const [v,...r]=st.split(' '),a=r.join(' ');
  if(v=='wait')await nap(+a||800);
  else if(v=='type')for(const c of a){if(sig.aborted)return;s.set({q:s.q+c});await nap(105)}
  else if(v=='back')for(let i=0;i<(+a||1);i++){if(sig.aborted)return;s.set({q:s.q.slice(0,-1)});await nap(75)}
  else if(v=='space'){s.set({q:s.q+' '});await nap(105)}
  else{if(v=='down')s.move(1);if(v=='up')s.move(-1);if(v=='look')s.set({look:!s.look});if(v=='add')s.add();if(v=='page')s.set({typed:a||String(s.list1.p)});if(v=='return')s.enter();if(v=='open')s.reset();if(v=='style')s.set({style:Math.max(0,STYLES.indexOf(a))});if(v=='none')s.set({picks:[],q:''});if(v=='clear')s.set({q:''});await nap(420)}}
 }
window.Likeness={Session,Stage,play,PAPERS:P};
}
