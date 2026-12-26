/* Five experiments from other people's work (briefs/experiments-people.md). One portrait stage, 560 by 560 points.
   A scene is {start, act, html}: its own state, what a press does, what is drawn. Every version keeps its own state. */
{
const esc=s=>String(s).replace(/[&<>"]/g,c=>'&#'+c.charCodeAt(0)+';');
const TICK='<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4.5 10.5l3.6 3.6 7.4-8"/></svg>';
const btn=(d,t,main,i)=>`<button class="${main?'b1 main1':'b2'}" data-do="${d}" ${i==null?'':`data-i="${i}"`}>${t}</button>`;
const undo=s=>`<span class="sp"></span><button class="b2" data-do="undo" ${s.past.length?'':'disabled'}>Undo</button>`;
const box=(on,i,name)=>`<button class="cb" role="checkbox" aria-checked="${!!on}" aria-label="${esc(name)}" data-do="tick" data-i="${i}">${on?TICK:''}</button>`;
const ok=`<span class="ok">${TICK}</span>`;
const line=(lead,b,small,cls='')=>`<div class="ro ${cls}">${lead}<span class="wo"><b>${b}</b><small>${small}</small></span></div>`;
const doc=(name,html)=>`<div class="bar2">${name}</div><div class="pg">${html}</div>`;
const panel=(title,html,foot)=>`<section class="pn"><p class="big">${title}</p><div class="bd">${html}</div>${foot?`<footer>${foot}</footer>`:''}</section>`;
const cite=(t,c='live')=>`<span class="c ${c}">${t}</span>`;

const SCENES={
'two-copies':{
 start:{tick:[1,1,1,0],took:null,both:null,at:0,said:[]},
 rows:[['Vale 2024','Pages 401–420, now 401–422'],['Fen 2023','Volume 12 added'],['Okafor 2019','New: Salt roads of the north'],['Dale 2015','You both changed the title']],
 recs:[['Vale 2024',[['Title','The wall of reeds','The wall of reeds'],['Author','Juno Vale','Juno Vale'],['Year','2024','2024'],['Journal','Shoreline Studies','Shoreline Studies'],['Pages','401–420','401–422']]],
  ['Fen 2023',[['Title','Clouds over the salt road','Clouds over the salt road'],['Author','Nilo Fen','Nilo Fen'],['Year','2023','2023'],['Journal','Coastal Field Notes','Coastal Field Notes'],['Volume','','12']]],
  ['Okafor 2019',[['Title','','Salt roads of the north'],['Author','','Ada Okafor'],['Year','','2019'],['Journal','','Coastal Field Notes'],['Pages','','12–30']]],
  ['Dale 2015',[['Title','Sediment in tidal creeks','Sediments of tidal creeks'],['Author','Cora Dale','Cora Dale'],['Year','2015','2015'],['Journal','Shoreline Studies','Shoreline Studies'],['Pages','203–219','203–219']]]],
 act(s,d,i,v){if(d=='tick'){s.tick[i]=!s.tick[i];return}if(d=='both'){s.both=v;s.tick[3]=1;return}
  if(d=='take'){s.took=[...s.tick];return 1}if(d=='hers'||d=='mine'){s.said.push(d);s.at++;return 1}},
 html(s,way){const top='<div class="bar2">marsh.bib, back from Mira</div>';
  if(way=='list'){const n=s.tick.filter(Boolean).length,t=s.took;
   return top+panel(t?`${t.filter(Boolean).length} changes taken`:'4 changes in Mira’s copy',this.rows.map((r,i)=>line(t?(t[i]?ok:'<span class="cb no"></span>'):i==3&&!s.both?'<span class="cb no"></span>':box(s.tick[i],i,r[0]),r[0],i==3&&t&&!t[3]?'You both changed the title. Yours stays.':r[1])+
    (i==3&&!t?`<div class="ch" role="radiogroup" aria-label="Which title?">${[['yours','Yours: Sediment in tidal creeks'],['hers','Mira: Sediments of tidal creeks']].map(x=>`<button role="radio" aria-checked="${s.both==x[0]}" data-do="both" data-i="3" data-v="${x[0]}"><i></i><span>${x[1]}</span></button>`).join('')}</div>`:'')).join('')+
    '<p class="dim gap">Wren 2016 is only in yours. It stays.</p><p class="dim">38 more differ only in spacing. Nothing to do.</p>',(t||!n?'':btn('take',`Take ${n}`,1))+undo(s))}
  if(s.at>3)return top+panel(`${s.said.filter(x=>x=='hers').length} changes taken`,'<p class="dim">Wren 2016 is only in yours. It stays.</p>',undo(s));
  const [name,f]=this.recs[s.at];return top+panel(name,`<p class="dim">${s.at+1} of 4</p><table><tr><th></th><th>Yours</th><th>Mira’s</th></tr>${f.map(([k,a,b])=>`<tr class="${a!=b?'df':''}"><th>${k}</th><td>${a||'<i>Nothing</i>'}</td><td>${b}</td></tr>`).join('')}</table>`,btn('hers','Take Mira’s',1)+btn('mine','Keep mine')+undo(s))}},

'one-name':{
 start:{in:0,fixed:0,checked:0},
 act(s,d){if(d=='join'){s.in=1;return 1}if(d=='fix'){s.fixed=1;return 1}if(d=='later'){s.later=1;return 1}if(d=='check'){s.checked=1;return 1}},
 html(s,way){const bad=s.in&&!s.fixed&&(way=='join'?!s.later||s.checked:s.checked);
  const text=doc('marsh.tex',`<p>The clouds over the road turn red before dusk ${cite('fen2023')}.</p>${s.in?`<p>On the flats their shadows arrive before they do ${cite(s.fixed?'fen2023b':'fen2023',s.fixed?'new':bad?'bad':'live')}.</p>`:''}`);
  const two=`<div class="pa"><small>In your text</small><b>Clouds over the salt road</b><small>Nilo Fen, 2023</small></div><div class="pa"><small>In Mira’s text</small><b>Cloud shadows on tidal flats</b><small>Mira Fen, 2023</small></div>`;
  if(!s.in)return text+panel('Mira sent a paragraph','<p class="dim">On the flats their shadows arrive before they do.</p>',btn('join','Bring it in',1));
  if(s.fixed)return text+panel('Both papers have their own name','<p class="dim">Yours is still fen2023. Mira’s sentence now says fen2023b.</p>',undo(s));
  if(bad)return text+panel('fen2023 means two papers',two,btn('fix','Change it in Mira’s text',1)+(way=='join'&&!s.checked?btn('later','Not now'):'')+undo(s));
  return text+panel('Ibis says nothing yet','<p class="dim">The second sentence now points to the wrong paper. You hear of it when you check.</p>',btn('check','Check this document',1)+undo(s))}},

'changed-since':{
 start:{in:0,v:null,pick:null,out:0},
 act(s,d,i,v){if(d=='pickv'){s.pick=+v;return}if(d=='cite'){s.in=1;s.v=s.pick??2;return 1}if(d=='check'){s.out=1;return 1}if(d=='keep'){s.done='keep';return 1}if(d=='newer'){s.done='new';s.v=3;return 1}},
 html(s,way){const V=[[3,'30 November 2026, the newest'],[2,'4 March 2026'],[1,'19 June 2024']];
  const text=doc('Article.docx',`<p>We trained on ten thousand pictures of the shore ${s.in?cite(`(Tidal Images, version ${s.v}, 2026)`,s.done=='new'?'new':'live'):'<span class="caret"></span>'}.</p>`);
  const row=line('<span class="ds"></span>','Tidal Images','Data set, Reed Bank Observatory');
  if(!s.in)return text+(way=='ask'?panel('Which version did you use?',row+`<div class="ch" role="radiogroup" aria-label="Which version?">${V.map(x=>`<button role="radio" aria-checked="${s.pick==x[0]}" data-do="pickv" data-i="0" data-v="${x[0]}"><i></i><span>Version ${x[0]}<small>${x[1]}</small></span></button>`).join('')}</div>`,s.pick?btn('cite','Cite',1):'<button class="b1" disabled>Cite</button>'):panel('Cite this data set',row+'<p class="dim gap">Version 2 is the one on your computer.</p>',btn('cite','Cite',1)));
  if(way=='ask')return text+panel('Cited','<p class="dim">The version you chose is in the citation.</p>',undo(s));
  if(!s.out)return text+panel('Months later, before you send it','<p class="dim">The citation names the version you used.</p>',btn('check','Check this document',1)+undo(s));
  if(s.done)return text+panel(s.done=='keep'?'Version 2 stays':'Now cites version 3',`<p class="dim">${s.done=='keep'?'That is what you worked with.':'Make sure your numbers still hold.'}</p>`,undo(s));
  return text+panel('Version 3 is out',row+'<p class="gap">212 pictures were removed. You cited version 2.</p>',btn('keep','Keep version 2',1)+btn('newer','Use version 3')+undo(s))}},

'renumbered':{
 start:{tick:[1,1,1],moved:0,at:null,one:[]},
 rows:[['214','217','The gate stood open'],['231','234','signed the book at six'],['240','243','the lamp was cold']],
 act(s,d,i){if(d=='tick'){s.tick[i]=!s.tick[i];return}if(d=='move'){s.moved=1;return 1}if(d=='see'){s.at=+i;return}if(d=='one'){s.one.push(s.at);s.at=null;return 1}},
 html(s,way){const list=way=='list',R=this.rows,go=i=>list?s.moved&&s.tick[i]:s.one.includes(i),pg=i=>go(i)?R[i][1]:R[i][0];
  const c=i=>{const t=`(Exhibit 12, p. ${i==3?96:pg(i)})`;if(list)return cite(t,i<3&&go(i)?'new':'live');const bad=i==3||!go(i);return `<button class="c ${bad?'bad':'new'} ${s.at==i?'now':''}" data-do="see" data-i="${i}">${t}</button>`};
  const text=doc('Brief.docx',`<p>The gate stood open all night ${c(0)}. The guard signed the book at six ${c(1)}, when the lamp was cold ${c(2)}. Nobody asked who had the key ${c(3)}.</p>`);
  if(list){const n=9+s.tick.filter(Boolean).length;return text+panel(s.moved?`${n} citations moved`:'Exhibit 12 has new page numbers',`<p class="dim">${s.moved?'':'12 of 14 citations were found again by their words. The first three:'}</p>`+R.map((r,i)=>line(s.moved?(s.tick[i]?ok:'<span class="cb no"></span>'):box(s.tick[i],i,`Page ${r[0]}`),`p. ${r[0]} → p. ${r[1]}`,`“${r[2]}”`,'thin')).join('')+line('<span class="cb no"></span>','p. 96 and p. 310','Not found. They stay as they are, please look.'),(s.moved?'':btn('move',`Move ${n}`,1))+undo(s))}
  const left=14-s.one.length;if(s.at==null||s.one.includes(s.at))return text+panel(`${left} citations don’t match their page`,'<p class="dim">Exhibit 12 has new page numbers. Press a marked citation.</p>',undo(s));
  return text+panel(s.at==3?'Page 96: not found':`Page ${R[s.at][0]} is now page ${R[s.at][1]}`,`<p class="dim">${s.at==3?'These words are nowhere in the new exhibit.':`“${R[s.at][2]}”`}</p>`,(s.at==3?'':btn('one','Change this one',1))+undo(s))}},

'carry':{
 start:{in:0,live:0},
 act(s,d,i,v,way){if(d=='paste'){s.in=1;s.live=way=='live'?1:0;return 1}if(d=='add'){s.live=1;return 1}},
 html(s,way){const p=k=>`<p>Mud settles where the water rests ${cite('(Dale, 2015)',k)}. The meadow took back its channels within two winters ${cite('(Sedge, 2022)',k)}.</p>`;
  const list=['Calder, T. (2020). The shape of tidal channels.',...(s.live?['Dale, C. (2015). Sediment in tidal creeks.','Sedge, C. (2022). Restoring the tidal meadow.']:[])];
  return `<div class="half">${doc('Chapter 2, in Google Docs',p(s.in?'live':'now'))}</div>`+doc('Article.docx',`<p>A shore repeats itself ${cite('(Calder, 2020)')}.</p>${s.in?p(s.live?'new':'text'):''}<h5>References</h5>${list.map((x,i)=>`<p class="rf ${i?'add':''}">${x}</p>`).join('')}`)+
  `<div class="strip">${!s.in?`<span>Two sentences are copied</span>${btn('paste','Paste into Article',1)}`:s.live?`<span>2 sources came along</span>${undo(s)}`:`<span>This came with 2 sources</span>${btn('add','Add them',1)}${undo(s)}`}</div>`}},
};

class Session{constructor(){this.views=[]}reset(){this.views.forEach(v=>v.reset())}draw(){}calm(){}}
class Stage{
 constructor(el,session,set){this.o=set;this.el=el;this.sc=SCENES[set.scene];el.classList.add('lk','rp','pp');el.style.aspectRatio='560/560';el.innerHTML='<div class="in" style="width:560px;height:560px"></div>';this.in=el.firstChild;
  new ResizeObserver(()=>{this.in.style.transform=`scale(${el.clientWidth/560})`}).observe(el);
  el.onclick=e=>{const b=e.target.closest('[data-do]');if(!b)return;session.onTouch?.();this.act(b.dataset.do,b.dataset.i,b.dataset.v)};session.views.push(this);this.reset()}
 reset(){this.s={...structuredClone(this.sc.start),past:[]};this.draw()}
 act(d,i,v){const s=this.s;if(d=='undo'){if(s.past.length)this.s=JSON.parse(s.past.pop());return this.draw([d])}
  const {past,...rest}=s,before=JSON.stringify({...rest,past});if(this.sc.act(s,d,i,v,this.o.way))s.past.push(before);this.draw([d,i,v])}
 draw(key){const held=this.el.contains(document.activeElement);this.in.innerHTML=this.sc.html(this.s,this.o.way);
  if(held&&key){const b=[...this.el.querySelectorAll('[data-do]')].find(b=>b.dataset.do==key[0]&&b.dataset.i==key[1]&&b.dataset.v==key[2]&&!b.disabled);(b||this.el.querySelector('.main1')||this.el.querySelector('[data-do]:not(:disabled)'))?.focus({preventScroll:true})}}
 async play(sig){const nap=ms=>new Promise(r=>setTimeout(r,ms));
  for(const [d,i,v] of this.o.play.split(';').map(x=>x.trim().split(' '))){if(sig.aborted)return;if(d=='wait'){await nap(+i);continue}
   const b=[...this.el.querySelectorAll(`[data-do=${d}]`)].find(b=>(i==null||b.dataset.i==i)&&(v==null||b.dataset.v==v));b?.classList.add('press');await nap(260);if(sig.aborted){b?.classList.remove('press');return}this.act(d,i,v)}}
}
window.People={Session,Stage,scenes:SCENES,play:(s,_,sig)=>{s.reset();s.views.forEach(v=>v.play(sig))}};

const make=(id,group,q,say,options,pick,why)=>({id,kit:'People',group,q,say,options:options.map(([name,way,play,but])=>({name,but,set:{scene:id,way,play}})),pick,why});
const five=[
make('two-copies','Several people','A colleague sends your list of sources back, changed. What do you see?','Your question about sharing without a server. The file can travel by mail, Dropbox or a USB stick. Ibis only says what is different, and never suggests deleting.',
 [['One line for each change','list','wait 3000; take; wait 2600','You don’t see the whole record.'],['Both records, one after another','side','wait 2200; hers; wait 1700; hers; wait 1700; hers; wait 2200; mine','You see everything, but press once for every paper.']],0,'the real changes stand out, and 38 empty ones stay out of your way.'),
make('one-name','Several people','You and a colleague use one name for two papers. When do you hear of it?','For people who write together in LaTeX. Two papers by a Fen from 2023, both called fen2023.',
 [['When the texts come together','join','wait 1800; join; wait 2800; fix','It asks while you want to go on.'],['When you check the document','check','wait 1800; join; wait 3200; check; wait 2200; fix','Until then the wrong paper stands in your text.']],0,'a wrong citation is easiest to put right in the moment it arrives.'),
make('changed-since','Data and code','A data set you cited has changed since. How should Ibis handle it?','For machine learning, biology and anyone citing software. The same would fit a web page with a statistic.',
 [['Says so when you check','tell','wait 1800; cite; wait 1800; check; wait 2600; keep','If the page names no version, only the date is saved.'],['Asks while you cite','ask','wait 2000; pickv 0 2; wait 1300; cite','The surest, but one more step at every citation.']],0,'citing stays fast, and nothing changes unless you say so.'),
make('renumbered','Law and reports','An exhibit has new page numbers. How do your citations follow?','For lawyers, and anyone citing a report that was issued again. Three pages were put in, so everything after them moved.',
 [['One list, moved together','list','wait 3200; move','Many places change at once. You can untick any line.'],['A mark on each one','mark','wait 1800; see 0; wait 1500; one; wait 1300; see 1; wait 1500; one','Nothing changes by itself, and fourteen wait for you.']],0,'Ibis finds the pages by their words, and says which two it could not find.'),
make('carry','Several documents','You copy a paragraph into another document. What happens to its sources?','Today they often get lost on the way, and a missing reference can look like copying.',
 [['They come along','live','wait 2000; paste','Your list grows without asking.'],['One line offers them','offer','wait 2000; paste; wait 2600; add','Easy to overlook, which is how sources get lost today.']],0,'it does what you expect, and Undo is right there.'),
];
const all=window.EXPERIMENTS,open=['start4'];
window.EXPERIMENTS=[...all.filter(e=>open.includes(e.id)),...five,...all.filter(e=>!open.includes(e.id))];
}
