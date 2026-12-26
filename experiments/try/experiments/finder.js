/* The second drawing of the picker, by Astra: search by clues, online results, editing a citation, looks. likeness.js draws the first ones.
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
['Cloud cover over Grey Isle','Nilo','Brae',2022,'Coastal Field Notes',90,'The record begins in fog.','Clear mornings were rarer than the almanac claims.'],
].map((r,i)=>({i,t:r[0],f:r[1],a:r[2],y:r[3],j:r[4],p:r[5],n:r[6],s:r[7]}));
const originalCount=P.length;
P.push(
 {i:14,t:'Gulls in harbour towns',a:'Reed',f:'Lina',y:2023,j:'Shoreline Studies',p:39,n:'We counted lamps at dusk.',s:'Gulls preferred lamps near water to lamps inland.'},
 {...P[1],i:15,y:2020,j:'Draft'},
 {...P[0],i:16,y:2024,p:421},
 {i:17,t:'Winter fog on Reed Bank',a:'Vale',f:'Juno',y:2024,j:'Coastal Field Notes',p:12,n:'Visibility fell at dawn.',s:'The fog lifted with the tide.'}
);
const RECENT=[9,0,2,6,3,10];
const words=s=>s.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
P.forEach(p=>{p.tw=words(p.t);p.aw=words(p.f+' '+p.a+' '+p.y+' '+p.j);p.sw=words(p.n+' '+p.s)});
const hit=(list,w)=>list.some(x=>x.startsWith(w));
function search(q,pool=P.slice(0,originalCount),strict=false){let m=q.match(/^(.*\D)\s(\d{1,4})\s*$/),page=null;if(m&&!/^(19|20)\d\d$/.test(m[2])){q=m[1];page=m[2]}
 const w=words(q);if(!w.length)return{list:RECENT.map(i=>P[i]),head:'Cited here recently',page:null,w,inside:new Set()};
 const out=[];for(const p of pool){const T=w.every(x=>hit(p.tw,x)||hit(p.aw,x));if(T)out.push([w.filter(x=>hit(p.tw,x)).length+(hit(p.aw,w[0])?1:0)+1,p,false]);else if(w.every(x=>(!strict&&x.length<3)||hit(p.sw,x)||hit(p.tw,x)||hit(p.aw,x)))out.push([0,p,true])}
 out.sort((a,b)=>b[0]-a[0]||a[1].i-b[1].i);return{list:out.map(o=>o[1]),inside:new Set(out.filter(o=>o[2]).map(o=>o[1].i)),head:'Best matches',page,w}}
const marked=(s,w)=>esc(s).replace(/[\p{L}\p{N}’]+/gu,x=>w.some(y=>y.length>2&&x.toLowerCase().startsWith(y))?`<mark>${x}</mark>`:x);
const BASE={cite:'bottom',chosen:'strong',lead:'title',rows:2,start:'papers',one:'empty',look:'sentence',place:'sentence',button:'where',land:'glow',page:'none',said:'sentence',app:'Word',
 clues:null,matches:null,miss:null,versions:null,editions:null,outside:null,around:null,
 many:null,order:null,words:null,printed:null,missing:null,formats:null,
 appear:null,lookOpen:null,icons:null,heading:null,glass:null,marker:null,journal:null,kind:null,undo:null};
const looksKeys=['appear','lookOpen','icons','heading','glass','marker','journal','kind','undo'];
const signs={article:I.doc,book:svg('<path d="M12 6Q7 3 2 5v15q5-2 10 1 5-3 10-1V5q-5-2-10 1v15"/>'),
 web:svg('<circle cx="12" cy="12" r="10"/><ellipse cx="12" cy="12" rx="4" ry="10"/><path d="M2 12h20"/>')};
// Alternate library for these drawings only. Keep paper ids for the shared citation.
const sources=P.slice(0,originalCount).map((p,i)=>{
 const titles={8:'Tidal pools at Reed Bank',9:'Lamps along the tidal shore',10:'Winter birds on tidal flats',11:'Seagrass in tidal waters'};
 const [t,j,type,short]=[
  ['Tidal channels','Journal of Coastal Field Studies','article','J. Coast. Field Stud.'],
  ['Tidal ice','Book','book'],
  ['Tidal records','Web page','web'],
  ['Tidal creeks','Shoreline Studies','article','Shoreline Stud.']
 ][i]||[titles[i]||p.t,p.j,'article',p.j=='Shoreline Studies'?'Shoreline Stud.':'Coast. Field Notes'];
 return {...p,t,j,type,short,tw:words(t),aw:words([p.f,p.a,p.y,j].join(' '))}
});
// Only these experiments include the extra papers. Each view projects the same query and cursor.
const hitSentence=(p,w)=>w.some(x=>hit(words(p.s),x))?p.s:p.n;
const findingKeys=['clues','matches','miss','versions','editions','outside','around'];
function finding(s,o){
 const f=Object.create(s),mode=s.mode;
 let pool=P.slice(0,originalCount);
 if(mode=='matches')pool.push(P[14]);
 if(mode=='versions')pool[1]=P[s.published?1:15];
 if(mode=='editions')pool.splice(1,0,P[16]);
 if(mode=='outside'&&!s.online)pool=pool.filter(p=>![6,12].includes(p.i));
 if(mode=='miss'&&s.online)pool=[P[17]];
 Object.assign(f,search(s.q,pool,true));
 const w=f.w,L=f.list;
 if(!w.length)return f;
 if(o.clues){
  const fits=(p,x)=>'spring'.startsWith(x)?p.i==1:hit([...p.tw,...p.aw,...p.sw],x);
  const score=p=>w.filter(x=>fits(p,x)).length;
  f.list=pool.filter(p=>score(p)>=(o.clues=='all'?w.length:1)).sort((a,b)=>score(b)-score(a));
  const known=w.filter(x=>x=='spring'||pool.some(p=>[...p.tw,...p.aw,...p.sw].includes(x)));
  const name=x=>x=='spring'?'saved in spring':pool.find(p=>p.a.toLowerCase()==x)?.a||x;
  f.detail=p=>{
   const yes=known.filter(x=>fits(p,x)),no=known.filter(x=>!fits(p,x));
   return [p.a+', '+p.y,yes.length?'Fits: '+yes.map(name).join(', '):'',no.length?'Missing: '+no.map(name).join(', '):''].filter(Boolean).join(' · ')
  };
  f.head=f.list.length?'Best matches':'No paper fits all the clues.'
 }
 if(o.matches=='mixed'){
  const score=p=>[...p.tw,...p.sw].filter(x=>w.some(y=>x.startsWith(y))).length;
  L.sort((a,b)=>score(b)-score(a))
 }
 if(o.miss&&!L.length&&!s.online){
  f.missed=true;f.head='No matches';
  if(o.miss!='web'){
   // Give each remembered word a turn, even if the first has many hits.
   const near=w.map(x=>pool.filter(p=>hit([...p.tw,...p.aw,...p.sw],x)));
   f.list=[...new Set([...near.map(a=>a[0]),...near.flat()].filter(Boolean))].slice(0,o.miss=='near'?4:3)
  }
 }
 if(o.miss&&s.online)f.head='Online results';
 if(o.outside){
  f.head=s.online&&o.outside=='switch'?'Everywhere':'Your library';
  if(s.online)L.sort((a,b)=>Number([6,12].includes(a.i))-Number([6,12].includes(b.i)))
 }
 if(o.editions&&L.includes(P[0])&&L.includes(P[16])){
  f.grouped=o.editions=='fold';
  f.folded=f.grouped&&!s.expand&&s.sel==0;
  if(f.folded)L.splice(L.indexOf(P[16]),1);
  f.detail=p=>p.i==0&&f.folded?'Tavi Calder · Two editions':p.i==0?'Tavi Calder · 2020 · First edition':p.i==16?'Tavi Calder · 2024 · Revised edition':''
 }
 if(o.around&&L.includes(P[0])&&s.related){
  f.list=[P[3],P[6],P[12]];f.head=P[0].t+' · Calder, 2020';
  f.detail=p=>p.a+' · '+p.y+' · '+({3:'Cited by Calder',6:'Cites this paper',12:'Same author'})[p.i]
 }
 f.sel=Math.min(s.sel,Math.max(0,f.list.length-1));
 return f
}


class Session{
 constructor(){this.views=[];this.reset()}
 reset(o={}){
  if(this.looks){clearTimeout(this.timer);Object.assign(this,{notice:false,after:'',commands:false,file:false})}
  if(this.mode)this.restart();Object.assign(this,{q:'',sel:0,picks:[],look:false,open:true,landed:null,typed:null},o);if(this.citation)this.citationStart();this.find();this.draw()}
 // Only citation experiments seed a search or hold an editor open.
 citationStart(){
  const c=this.citation;
  Object.assign(this,{q:c=='printed'?'winter ice':'tidal',
   picks:c=='order'?[0,1]:[],active:null,lift:false,auto:false,edit:false,field:false,
   year:true,name:true,explain:false,menu:false,style:0});
 }
 change(action){
  const [,key,arg]=action.match(/^([a-z]+)(\d*)$/),id=+arg,a=this.picks;
  if(key=='add'&&!a.includes(id)&&a.length<3)a.push(id);
  if(key=='remove')this.picks=a.filter(i=>i!=id);
  if(key=='select'){this.active=id;this.lift=false}
  if(key=='add')a.sort((i,j)=>P[i].a.localeCompare(P[j].a));
  if(key=='add'||key=='remove')this.active=null;
  if(key=='left'||key=='right'||key=='drop'){
   if(this.active==null)this.active=key=='left'?a[1]:a[0];
   const i=a.indexOf(this.active),j=key=='drop'?a.indexOf(id):i+(key=='left'?-1:1);
   if(i>=0&&j>=0&&j<a.length)a.splice(j,0,a.splice(i,1)[0]);
   this.lift=false
  }
  if(key=='auto')this.lift=false;
  if(key=='take'){this.typed=String(this.list1.p);this.field=false}
  if(key=='style')this.style=id;
  if(key=='number'){this.typed=arg;this.explain=false}
  if(key=='name'||key=='year'){this[key]=!this[key];if(!this.name&&!this.year)this[key=='name'?'year':'name']=true}
  if(['lift','auto','edit','menu','explain'].includes(key))this[key]=!this[key];
  if(key=='field')this.field=true;
  this.draw()
 }
 citationText(style=this.style){
  const p=this.list1,c=this.citation,pg=this.typed;
  if(c=='many'||c=='order'){
   const a=this.picks.map(i=>P[i]);
   if(this.auto||c=='many')a.sort((a,b)=>a.a.localeCompare(b.a));
   return a.length?'('+a.map(p=>p.a+(c=='order'&&!this.auto?' ':', ')+p.y).join('; ')+')':''
  }
  if(!p)return '';
  if(c=='missing'||style==1)return '¹';
  if(style==2)return p.a+', “'+p.t.replace(/\b(?!of\b|the\b|at\b|in\b|a\b|and\b|by\b|on\b)[a-z]|^[a-z]/g,x=>x.toUpperCase())+'.”';
  return '('+[this.name?p.a:'',this.year?p.y:'',pg?'p. '+pg:''].filter(Boolean).join(', ')+')'
 }
 restart(){Object.assign(this,{related:false,online:false,expand:false,check:false,published:false})}
 act(key){
  if(key=='check')this.open=true;
  if(key=='done')return this.set({check:false,open:false});
  if(key=='published'&&this.landed){this.landed='(Fen, 2021)';this.check=false}
  if(key=='library'||key=='everywhere'){this.online=key=='everywhere'}
  else this[key]=!this[key];
  this.sel=0;this.find();this.draw()
 }
 find(){
  if(this.looks){
   Object.assign(this,search(this.q,sources,true));
   if(!this.w.length){this.list=sources.slice(0,4);this.head='Recent sources'}
   return
  }
  if(!this.mode)return Object.assign(this,search(this.q));
  const views=this.views.map(v=>finding(this,v.o));
  const longest=views.sort((a,b)=>b.list.length-a.list.length)[0];
  this.list=longest.list;this.page=longest.page
 }
 get list1(){return this.list[Math.min(this.sel,this.list.length-1)]}
 get pg(){return this.typed||this.page}
 text(){if(this.citation)return this.citationText();const a=this.picks.length?this.picks.map(i=>P[i]):this.list1?[this.list1]:[];if(!a.length)return'';
  return '('+a.map((p,k)=>`${p.a}, ${p.y}${this.pg&&k==a.length-1?`, p. ${this.pg}`:''}`).join('; ')+')'}
 set(o){Object.assign(this,o);if('q'in o){this.sel=0;this.typed=null;if(this.mode)this.restart();this.find()}this.draw()}
 move(d){if(this.mode=='editions'&&d>0)this.expand=true;this.set({sel:Math.max(0,Math.min(this.list.length-1,this.sel+d))})}
 add(p=this.list1){if(p&&!this.picks.includes(p.i))this.set({picks:[...this.picks,p.i],q:''})}
 enter(t=this.text()){
  if(t&&this.looks=='undo'){
   this.notice=true;this.timer=setTimeout(()=>this.set({notice:false}),5000)
  }
  if(t)this.set({landed:t,open:false,look:false})}
 draw(){for(const v of this.views)v.draw()}
}

let made=0;
class Stage{
 constructor(el,session,set={},size=[684,590]){this.session=session;this.s=session;this.o={...BASE,...set};
  const mode=findingKeys.find(k=>this.o[k]);
  if(mode){session.mode=mode;el.classList.add('finding');}
  [this.w,this.h]=size;this.el=el;el.classList.add('fk');el.style.aspectRatio=`${this.w}/${this.h}`;
  el.innerHTML=`<div class="in" style="width:${this.w}px;height:${this.h}px"><div class="page"></div><div class="pk"><div class="main"><div class="find">${I.bird}<div class="box"><div class="ghost"></div><input aria-label="Search" spellcheck="false" autocomplete="off" autocapitalize="off"></div><span class="more"></span><button class="x" data-do="clear" aria-label="Clear">×</button></div><div class="mid" style="display:contents"></div></div><div class="pane"></div></div></div>`;
  const $=c=>el.querySelector(c);this.$={in:$('.in'),page:$('.page'),pk:$('.pk'),input:$('input'),ghost:$('.ghost'),more:$('.more'),x:$('.x'),mid:$('.mid'),pane:$('.pane')};
  if(this.w>1100)this.$.page.style.cssText='--pw:780px;--pad:90px';else if(this.w>800)this.$.page.style.cssText='--pw:700px;left:372px';
  new ResizeObserver(()=>{
   if(mode&&el.clientWidth){
    const compact=el.clientWidth<=630;
    el.classList.toggle('compact',!!compact);el.style.minHeight=compact?'588px':''
   }
   this.$.in.style.transform=`scale(${el.clientWidth/this.w})`}).observe(el);
  this.$.input.oninput=()=>{this.touch();session.set({q:this.$.input.value})};
  this.$.input.onkeydown=e=>{const k=e.key,s=session;let ok=true;if(s.check&&k=='Enter')s.act('done');else if(mode&&k=='Escape'&&s.look)s.set({look:false});else if(k=='ArrowDown')s.move(1);else if(k=='ArrowUp')s.move(-1);else if(k=='Enter'&&this.s.folded&&!e.shiftKey)s.act('expand');
   else if(k=='Enter'&&mode&&!this.s.list1&&!s.picks.length)ok=false;
   else if(k=='Enter')e.shiftKey?s.add(this.s.list1):s.enter(this.s.text());else if(k=='Backspace'&&!s.q&&s.picks.length)s.set({picks:s.picks.slice(0,-1)});else if(k=='Escape')this.$.input.blur();else ok=false;if(ok){this.touch();e.preventDefault()}e.stopPropagation()};
  el.onclick=e=>{const b=e.target.closest('[data-row],[data-do]');this.touch();if(!b){if(!this.s.open)this.again();return}const s=session,d=b.dataset;
   if(d.do=='find')s.act(d.action);
   if(d.row&&this.s.folded&&this.s.list[+d.row].i==0){s.act('expand');this.$.input.focus({preventScroll:true});return}
   if(d.row)s.set({sel:+d.row});if(d.do=='look')s.set({look:!s.look});if(d.do=='add')s.add(this.s.list1);if(d.do=='go')this.s.folded?s.act('expand'):s.enter(this.s.text());if(d.do=='clear')s.set({q:''});
   if(d.do=='page'){s.set({typed:String(this.s.list1.p)})}
   if(s.open&&(mode||d.do!='page'))this.$.input.focus({preventScroll:true})};
  const citation=['many','order','words','printed','missing','formats'].find(k=>this.o[k]);
  const style=looksKeys.find(k=>this.o[k]);
  if(style){
   el.classList.add('finding','looks',this.o.glass||'standard');
   if(!session.looks){session.looks=style;session.find()}
   this.looksEvents()
  }
  if(citation){
   if(!session.citation){session.citation=citation;session.reset()}
   el.classList.add('finding','citation');this.citationEvents()
  }
  this.sky=SKY.replaceAll('fksky','fksky'+(++made));
  if(style)this.sky=this.sky.replace('preserveAspectRatio="none"','preserveAspectRatio="xMidYMid slice"');
  session.views.push(this);this.draw()}
 looksEvents(){
  const s=this.s,el=this.el,input=this.$.input;
  const undo=()=>{clearTimeout(s.timer);s.set({notice:false,landed:null})};
  const command=key=>{
   this.touch();
   if(key=='undo'){undo();return this.$.page.focus({preventScroll:true})}
   if(key=='commands'){
    s.set({commands:!s.commands,look:false});
    if(s.commands)return el.querySelector('.commands button')?.focus({preventScroll:true})
   }
   else{
    s.commands=false;
    if(key=='add')s.add();
    else if(key=='page')s.set({typed:String(s.list1.p),look:false});
    else s.set({look:!s.look,file:key=='file'})
   }
   input.focus({preventScroll:true})
  };
  if(this.o.undo)this.$.page.tabIndex=-1;
  const click=el.onclick;
  input.addEventListener('input',()=>{s.commands=false;s.look=false},true);
  input.addEventListener('keydown',e=>{
   if(e.key=='Enter'&&!e.shiftKey&&this.o.undo)queueMicrotask(()=>{if(!s.open)this.$.page.focus({preventScroll:true})})
  });
  el.onclick=e=>{
   const key=e.target.closest('[data-command]')?.dataset.command;
   if(key)return command(key);
   if(this.o.undo&&!s.open)return;
   s.commands=false;click(e);
   if(!s.open&&this.o.undo)this.$.page.focus({preventScroll:true})
  };
  el.addEventListener('keydown',e=>{
   const mod=e.metaKey||e.ctrlKey,k=e.key.toLowerCase();
   if(mod&&k=='z'&&s.landed&&this.o.undo){this.touch();if(s.after)s.set({after:''});else undo()}
   else if(s.open&&s.list1&&mod&&k=='k')command('commands');
   else if(s.open&&e.key=='Escape'&&(s.look||s.commands))command(s.look?'look':'commands');
   else return;
   e.preventDefault();e.stopPropagation()
  },true)
 }
 sourceRow(p,k){
  const o=this.o,s=this.s,on=k==s.sel;
  const sign=o.kind=='none'?'':signs[o.kind=='same'?'article':p.type];
  const journal=o.journal=='short'&&p.short?p.short:p.j;
  const mark=p.i==0&&o.marker=='page'?'Cited on p. 3':p.i==0&&o.marker=='tick'?'<span aria-label="Cited">✓</span>':'';
  const tools=o.icons||'eye';
  const icon=(key,name,image)=>`<button data-command="${key}" aria-label="${name}" title="${name}">${image}</button>`;
  const buttons=tools=='all'?icon('file','View attachment',I.clip)+icon('add','Add source',I.plus):'';
  return `<div class="source ${p.i==0?'long':''} ${on?'on':''}">
   <button class="r" data-row="${k}" tabindex="-1"><span class="sign">${sign}</span><span class="tx"><b>${esc(p.t)}</b><small>${esc(p.a+' · '+p.y+' · '+journal)}</small></span></button>
   ${mark?'<span class="used">'+mark+'</span>':''}
   ${on&&tools!='none'?'<div class="toolsRow">'+buttons+icon('look','Quick look',I.eye)+'</div>':''}</div>`
 }
 looksBody(){
  const s=this.s,o=this.o,L=s.list,start=Math.max(0,s.sel-3);
  const head=o.heading=='groups'?'':`<div class="head">${esc(s.head)} <span>${L.length}</span></div>`;
  const rows=L.slice(start,start+4).map((p,i)=>this.sourceRow(p,start+i)).join('');
  const button=(key,name)=>`<button data-command="${key}">${name}</button>`;
  const commands=s.commands&&s.list1?'<div class="commands">'+button('file','View attachment')+button('add','Add source')+button('look','Quick look')+'</div>':'';
  return head+'<div class="rows results">'+(rows||'<p>No matches. Try another word.</p>')+'</div>'+
   '<div class="cite">'+I.q+'<span class="t">'+this.cite()+'</span></div>'+
   '<div class="foot">'+(s.list1?button('commands','Commands'):'')+'<span class="sp"></span>'+this.go()+'</div>'+commands
 }
 looksPage(){
  const s=this.s,o=this.o,$=this.$,motion=o.appear||o.lookOpen;
  const still=motion&&matchMedia('(prefers-reduced-motion:reduce)').matches;
  const note={instant:'It appears at once.',fade:'It fades in.',grow:'It grows from the cursor.',slide:'It slides in from the right.'};
  const cap=s.landed?' <span class="landed">'+esc(s.landed)+'</span>.':s.after?'.':'';
  const line=o.undo=='line'&&s.notice?'<div class="notice">Citation pasted <button data-command="undo">Undo</button></div>':'';
  const key=JSON.stringify([s.open,cap,s.after,line,still]);
  if(this.doc==key)return;
  this.doc=key;
  $.page.innerHTML=`<h4>How a shoreline remembers</h4><p>The smallest channels moved the most${cap} ${esc(s.after)}<span class="caret"></span></p>
   ${still?'<div class="motion">'+esc(note[motion])+'</div>':''}${this.sky}
   <p>Where the reeds stood close together the banks held. We walked the shore each month and marked the waterline at six stations.</p>
   ${line}`
 }
 reveal(slow){
  const o=this.o,$=this.$;
  if(matchMedia('(prefers-reduced-motion:reduce)').matches)return;
  const timing={duration:slow?1000:100,easing:'ease-out'};
  if(o.appear=='fade')$.pk.animate([{opacity:0},{opacity:1}],timing);
  if(o.appear=='grow'){
   const a=$.page.querySelector('.caret').getBoundingClientRect(),b=$.pk.getBoundingClientRect();
   $.pk.style.transformOrigin=(a.left-b.left)+'px '+(a.bottom-b.top)+'px';
   $.pk.animate([{transform:'scale(.86)'},{transform:'none'}],timing)
  }
  if(o.lookOpen=='slide')$.pane.animate([{transform:'translateX(100%)'},{transform:'none'}],timing)
 }
 citationEvents(){
  const el=this.el,s=this.s,$=this.$,focus=k=>el.querySelector('[data-action="'+k+'"]')?.focus({preventScroll:true});
  const field=()=>el.querySelector('[data-number]');
  const press=k=>{
   this.touch();s.change(k);
   if(k=='field'||k=='take')field()?.focus();
   else if(k=='menu'&&s.menu)focus('style'+s.style);
   else if(k.startsWith('remove')||k.startsWith('add'))$.input.focus();
   else focus(k)
  };
  el.onclick=e=>{
   this.touch();if(!s.open)return this.again();
   const b=e.target.closest('button');if(!b)return;
   const d=b.dataset;
   if(d.action)press(d.action);
   else if(d.row){s.set({sel:+d.row,typed:null,field:false});$.input.focus()}
   else if(d.do=='clear'){s.set({q:''});$.input.focus()}
   else if(d.do=='go')s.enter()
  };
  el.onfocusin=e=>{if(e.target.matches('input'))this.touch()};
  $.input.oninput=()=>{this.touch();s.set({q:$.input.value,field:false,menu:false})};
  $.input.onkeydown=null;
  el.onkeydown=e=>{
   const k=e.key,b=e.target.dataset.action||'';
   if(k=='Escape'){if(s.menu)press('menu');else if(s.edit)press('edit');else $.input.focus()}
   else if(s.menu&&['ArrowDown','ArrowUp'].includes(k))press('style'+(s.style+(k=='ArrowDown'?1:2))%3);
   else if(b.startsWith('select')&&s.citation=='order'&&e.altKey&&['ArrowLeft','ArrowRight'].includes(k)){
    s.active=+b.slice(6);press(k=='ArrowLeft'?'left':'right');focus(b)
   }
   else if(b.startsWith('select')&&s.citation=='many'&&['Backspace','Delete'].includes(k))press('remove'+b.slice(6));
   else if(e.target==$.input&&['ArrowDown','ArrowUp'].includes(k)){this.touch();s.typed=null;s.move(k=='ArrowDown'?1:-1)}
   else if(k=='Enter'&&e.target.tagName=='INPUT'){
    this.touch();if(s.menu)press('menu');
    else if(s.citation=='many'&&(!s.picks.length||e.shiftKey)&&s.list1&&s.picks.length<3&&!s.picks.includes(s.list1.i))press('add'+s.list1.i);
    else s.enter()
   }else return;
   e.preventDefault();e.stopPropagation()
  };
  el.oninput=e=>{if(e.target==field()){
   this.touch();const n=e.target.value.replace(/\D/g,'').slice(0,4),pos=e.target.selectionStart;
   s.change('number'+n);field()?.focus();field()?.setSelectionRange?.(pos,pos)
  }};
  el.ondragstart=e=>{const b=e.target.closest('[draggable]');if(!b)return;this.touch();s.active=+b.dataset.action.slice(6);e.dataTransfer.setData('text/plain',String(s.active))};
  el.ondragover=e=>{if(e.target.closest('[draggable]'))e.preventDefault()};
  el.ondrop=e=>{const b=e.target.closest('[draggable]');if(b){e.preventDefault();press('drop'+b.dataset.action.slice(6))}}
 }
 citationRows(){
  const s=this.s,o=this.o,p=s.list1,a=s.picks,t=s.text(),pg=s.typed||'';
  const btn=(k,label,cls='',attr='')=>`<button class="${cls}" data-action="${k}" ${attr}>${label}</button>`;
  const page=`<input inputmode="numeric" maxlength="4" data-number aria-label="Page" value="${esc(pg)}" placeholder="Page" class="${s.field?'editing':''}">`;
  const styles=['APA','Nature','Chicago'];
  let body='',line=esc(t),extra='',style=o.missing?'Nature':o.order&&!s.auto?'Chicago':'APA';
  if(o.formats)style=btn('menu',styles[s.style]+' ⌄','chip');
  if(o.order)style=btn('auto',style+' ⌄','chip');
  if(!o.order&&!o.formats)style='<span class="chip">'+style+'</span>';
  if(s.menu){
   body='<div class="head">Citation style</div>'+styles.map((name,i)=>btn('style'+i,`<strong>${name}</strong>${o.formats=='all'?'<span>'+esc(s.citationText(i))+'</span>':''}`,'sample'+(s.style==i?' current':''))).join('')
  }else if(o.printed&&p){
   body=`<div class="head">PDF · Page ${p.i==1?6:1}</div><article><strong>${esc(p.t)}</strong><p>${esc(p.n)} ${esc(p.s)}</p><footer>${p.p}${btn('take','Cite this page','chip')}</footer></article>`
  }else{
   const count=this.el.clientWidth<=600?3:4,start=Math.max(0,s.sel-count+1);
   body='<div class="head">'+(s.list.length?s.head:'No matches. Try another word.')+'</div>'+s.list.slice(start,start+count).map((r,j)=>{
    const plus=o.many&&!a.includes(r.i)&&a.length<3?btn('add'+r.i,I.plus,'plus','aria-label="Add '+esc(r.t)+'"'):'';
    return '<div class="paper">'+this.row(r,start+j)+plus+'</div>'
   }).join('')
  }
  if(o.many||o.order){
   const drag=o.order=='drag',buttons=o.many=='buttons';
   line=a.length?a.map((i,j)=>{
    const r=P[i],on=s.active==i,label=esc(r.a+(o.order?' ':', ')+r.y);
    const item=btn('select'+i,(drag?'⠿ ':'')+label,on?'current'+(s.lift&&drag?' lift':''):'',drag?'draggable="true"':'');
    return '<span class="unit">'+(j?'':'(')+'<span class="'+(buttons||o.order?'piece':'')+'">'+item+(buttons?btn('remove'+i,'×','cross','aria-label="Remove '+esc(r.a)+'"'):'')+'</span>'+(j==a.length-1?')':';')+'</span>'
   }).join(' '):'Add papers with +';
   if(o.order){
    if(drag&&s.lift)line='<span class="target">'+line+'</span>';
    const keys=btn('left','⌥ ←',s.lift?'chip pressed':'chip','aria-label="Move left"')+' '+btn('right','⌥ →','chip','aria-label="Move right"');
    extra=s.auto?'APA sorts by name. '+esc(t):drag?'Drag a paper to move it.':'Move a paper '+keys
   }else if(a.length)extra=buttons?'Press × to remove a paper.':'Select a name and press Delete.'
  }
  if(o.words&&p){
   const word=(k,v)=>btn(k,s[k]?esc(v):'Show '+k,'word'+(s.edit&&s.year&&k=='year'?' current':''));
   if(o.words=='inline'){
    line='('+[s.name&&word('name',p.a),s.year&&word('year',p.y),s.field?'p. '+page:btn('field','add page','word')].filter(Boolean).join(', ')+')';
    if(!s.year||!s.name)extra=!s.year?word('year'):word('name')
   }
   else{
    line+=' '+btn('edit','Edit ⌄','chip');
    if(s.edit)extra=btn('name',(s.name?'✓ ':'')+'Name','chip')+' '+btn('year',(s.year?'✓ ':'')+'Year','chip')+' '+page
   }
  }
  if(o.printed&&s.typed!=null&&p)line='('+esc(p.a)+', '+p.y+', p. '+page+')'+(o.printed=='both'&&pg==p.p?' <small>PDF page '+(p.i==1?6:1)+'</small>':'');
  if(o.missing&&p){
   line+=' <span class="locator">p. '+page+(pg&&o.missing=='mark'?btn('explain','ⓘ','reason','aria-label="Why is the page missing?"'):'')+'</span>';
   if(pg&&(o.missing=='line'||s.explain))extra='Nature leaves out page '+esc(pg)+'.'
  }
  const expanded=o.words&&s.edit||o.missing&&pg;
  return `<div class="rows results">${body}</div><div class="cite${expanded?' expanded':''}">${I.q}<div class="reading">${line}${extra?'<div class="detail">'+extra+'</div>':''}</div></div>
   <div class="foot">${style}<span class="sp"></span>${this.go()}</div>`
 }
 touch(){this.session.onTouch?.()}
 again(){this.session.reset();this.$.input.focus({preventScroll:true})}
 row(p,k){const o=this.o,s=this.s,on=k===s.sel,by=`${p.f} ${p.a} · ${p.y} · ${p.j}`,ins=s.inside?.has(p.i);let a=esc(p.t),b=esc(by);
  if(o.lead=='who'){a=`${esc(p.a)}, ${p.y}`;b=`${esc(p.t)} · ${esc(p.j)}`}
  if(ins){if(o.said=='sentence'){a=marked(p.s,s.w);b=`${esc(p.a)}, ${p.y} · ${esc(p.t)} · p. ${p.p}`}else b=`${esc(p.a)}, ${p.y} · ${marked(p.s,s.w)}`}
  if(s.mode){
   const detail=s.detail?.(p);
   if(detail)b=esc(detail);
   else if(ins){a=marked(hitSentence(p,s.w),s.w);b=`${esc(p.a)}, ${p.y} · ${esc(p.t)} · p. ${p.p}`}
  }
  const mine=on&&o.cite=='row'&&!s.picks.length?`<span class="mine">${I.q}${this.cite()}</span>`:'';
  if(o.rows==1)b=`${esc(p.a)}, ${p.y}`;
  return `<button class="r ${o.rows==1?'one':''} ${on?'on '+o.chosen:''}" data-row="${k}" tabindex="-1">${s.picks.includes(p.i)?svg('<path d="M5 13l4 4L19 7"/>'):I.doc}<span class="tx"><b>${a}</b><small>${b}</small></span>${mine}${on?`<span class="ic">${mine?'':`<span>${I.clip}</span><span data-do="add">${I.plus}</span>`}<span data-do="look">${I.eye}</span></span>`:''}</button>`}
 cite(){const s=this.s,t=esc(s.text());if(this.o.page!='field'||!t)return t;return s.pg?t:`${t.slice(0,-1)}, <button class="pf" data-do="page" tabindex="-1">add page</button>)`}
 go(){if(this.s.check)return '<button class="go" data-do="find" data-action="done">Done<kbd>↩</kbd></button>';
  const o=this.o,s=this.s;const n=s.folded?'Choose edition':o.button=='cite'?'Cite':o.button=='text'?esc(s.text()):`Paste into ${o.app}`;return `<button class="go" data-do="go" tabindex="-1">${n}<kbd>↩</kbd></button>`}
 findingRows(){
  const s=this.s,o=this.o,L=s.list;
  const action=(id,label)=>`<button class="chip" data-do="find" data-action="${id}">${esc(label)}</button>`;
  const head=t=>`<div class="head">${esc(t)}</div>`;
  let top='',after='',split=-1,label='',n=4;
  if(o.matches=='split'&&s.inside.size){
   split=L.findIndex(p=>s.inside.has(p.i));label='Inside papers';s.head=split?'Titles':label
  }
  if(o.outside&&s.w.length){
   top=o.outside=='switch'?`<div class="scope">${['Your library','Everywhere'].map((t,i)=>`<button data-do="find" data-action="${i?'everywhere':'library'}" aria-pressed="${!!i==s.online}">${t}</button>`).join('')}</div>`:action('online',s.online?'Hide online results':'Look online');
   if(o.outside=='below'&&s.online){split=L.findIndex(p=>[6,12].includes(p.i));label='Online results';if(split==0)s.head=label}
  }
  if(o.miss&&s.missed){
   if(L.length)s.head='No matches. These are the closest';
   if(o.miss!='near')after=action('online','Look online for “'+s.q+'”')
  }
  if(o.miss&&s.online)top=action('online','Back to your library');
  if(o.versions&&s.list1?.i==15){
   if(s.check)s.head='Document check';
   if(s.check||o.versions=='row')after=action('published','Published 2021 · Use this version')
  }
  if(s.grouped&&!s.folded)top=action('expand','Show one row');
  if(o.around&&(s.related||s.list1?.i==0))top=action('related',s.related?'Back to search':'Related papers');
  if(top||after)n=3;
  let html=top?`<div class="tools">${top}</div>`:'';
  const start=Math.max(0,s.sel-n+1);
  html+=head(split>0&&start>=split?label:s.head);
  if(o.around=='time'&&s.related){
   const col=(t,a,b)=>`<div>${head(t)}${L.slice(a,b).map((p,i)=>this.row(p,a+i)).join('')}</div>`;
   html+='<div class="timeline">'+col('Older',0,1)+col('Newer',1,3)+'</div>'
  }else{
   L.slice(start,start+n).forEach((p,i)=>{
    const k=start+i;
    if(i&&k==split)html+=head(label);
    html+=this.row(p,k);
    if(k==s.sel&&o.versions&&after)html+='<div class="tools">'+after+'</div>'
   });
   if(!L.length&&!s.missed&&!o.clues)html+=head('No matches. Try fewer words.');
   if(after&&o.miss)html+='<div class="tools">'+after+'</div>'
  }
  return '<div class="rows results">'+html+'</div>'
 }
 draw(){
  if(this.session.mode)this.s=finding(this.session,this.o);
  const s=this.s,o=this.o,$=this.$;
  let cap=s.landed?` <span class="landed ${o.land=='glow'?'glow':''}">${esc(s.landed)}</span>.`:' <span class="caret"></span>';
  if(s.citation&&s.landed&&(s.style==1||s.citation=='missing'))cap='.<span class="landed">¹</span>';
  if(s.citation&&s.landed&&s.style==2)cap='.<sup>1</sup></p><p class="landed">1. '+esc(s.landed);
  if(s.looks)this.looksPage();
  const key=s.landed||'';if(!s.looks&&this.doc!==key){this.doc=key;$.page.innerHTML=`<h4>How a shoreline remembers</h4><p>Salt marshes keep a record of every season. After a storm, water cuts new paths, and the smallest channels move the most${cap}</p>${this.sky}<p>The pattern is not random. Where the reeds stand close together the banks hold, and the same bend returns year after year. We walked the shore each month and marked the waterline at six stations.</p><p>What follows is a short account of those visits, and of the older surveys they can be compared with.</p>`}
  $.pk.hidden=!s.open;if(!s.open)return;
  const look=s.look&&s.list1;$.pk.classList.toggle('look',!!look);$.pk.classList.toggle('side',o.place=='side');
  // Where it opens
  let x=(this.w-640)/2,y=150,H=432;const c=$.page.querySelector('.caret');if(c){let t=0,l=0,n=c;while(n&&n!==$.in){t+=n.offsetTop;l+=n.offsetLeft;n=n.offsetParent}y=t+c.offsetHeight+8;l-=$.page.offsetWidth/2;if(this.w>1100)x=Math.max(16,Math.min(this.w-656,l-60))}
  if(this.w>800&&this.w<=1100)x=14;if(o.place=='middle')y=this.h*.25-27;if(o.place=='side'){x=this.w-340;y=0;H=this.h}
  $.pk.style.cssText=`left:${x}px;top:${y}px;height:${H}px`;
  const query=s.check?'':s.q;
  if($.input.value!==query)$.input.value=query;$.input.placeholder='Search references';$.x.hidden=!query;
  $.ghost.innerHTML=o.page=='hint'&&s.q&&s.list1&&!s.pg?`${esc(s.q)}<i>    then a number adds the page</i>`:'';
  if(s.looks){
   $.mid.innerHTML=this.looksBody();
   const go=$.mid.querySelector('.go');go.disabled=!s.text();go.tabIndex=0;
   const rows=$.mid.querySelector('.results'),on=rows.querySelector('.on');
   if(on&&on.offsetTop+on.offsetHeight>rows.clientHeight)rows.scrollTop=on.offsetTop+on.offsetHeight-rows.clientHeight;
   rows.inert=!!look;
   const p=s.list1;$.pane.style.display=look?'':'none';
   if(look)$.pane.innerHTML=`<button class="close" data-command="look" aria-label="Close preview">×</button>
    <h5>${esc(p.t)}</h5><small>${esc(p.a+' · '+p.y+' · '+p.j)}</small>
    <p class="said">${s.file?'At sunrise we marked the waterline. ':''}${esc(p.n)} <mark>${esc(p.s)}</mark></p>
    <footer>Page ${p.p}<button class="chip" data-command="page">Cite this page</button></footer>`;
   return
  }
  if(s.citation){
   const active=$.mid.contains(document.activeElement)?document.activeElement:null;
   $.mid.innerHTML=this.citationRows();
   $.pane.style.display='none';
   const go=$.mid.querySelector('.go');go.disabled=!s.text();go.tabIndex=0;
   const held=$.mid.querySelector('.lift');
   if(held&&!matchMedia('(prefers-reduced-motion:reduce)').matches){
    const dx=$.mid.querySelector('[draggable]').getBoundingClientRect().left-held.getBoundingClientRect().left;
    held.animate([{transform:'none'},{transform:'translateY(-35px)',offset:.3},{transform:'translate('+dx+'px,-35px)'}],
     {duration:1000,easing:'ease-in-out',fill:'forwards'})
   }
   const row=$.mid.querySelector('.on'),list=$.mid.querySelector('.results');
   if(row&&row.offsetTop+row.offsetHeight>list.clientHeight)list.scrollTop=row.offsetTop+row.offsetHeight-list.clientHeight;
   if(active)$.mid.querySelector(active.hasAttribute('data-number')?'[data-number]':'[data-action="'+active.dataset.action+'"]')?.focus({preventScroll:true});
   return
  }
  const many=s.picks.length>1||(s.picks.length&&s.q),bottom=o.cite=='bottom'||(o.cite=='row'&&s.picks.length);
  $.more.innerHTML=o.cite=='search'&&s.text()?`<span class="inline">${I.q}${this.cite()}</span>`:'';
  const acts=o.start=='actions'&&!s.q;let room=H-54-24-48-(bottom?60:0)-(acts?50:0);const rh=o.rows==1?36:56,n=Math.floor(room/rh),L=s.list,from=Math.max(0,s.sel-n+1);
  let html;
  if(s.mode)html=this.findingRows();
  else{
  html=`<div class="head">${s.head}${s.q?` <span>${L.length}</span>`:''}</div>`;
  if(acts)html=`<div class="acts">${['Cited in this chapter','Check this document','Save its references'].map(t=>`<span class="chip">${t}</span>`).join('')}</div>`+html;
  let list=L.slice(from,from+n).map((p,k)=>this.row(p,from+k)).join('')||'<p class="none">No matches. Try a word from the title, or what the paper said.</p>';
  if(L.length==1&&s.q&&o.one!='empty'){const p=L[0];if(o.one=='sentence')list+=`<div class="fill">${esc(p.n)} <mark>${esc(p.s)}</mark><small>Page ${p.p}</small></div>`;else{const more=P.slice(0,originalCount).filter(z=>z.a==p.a&&z!=p).slice(0,2);if(more.length)list+=`<div class="fill list"><small>Also by ${esc(p.a)}</small>${more.map(z=>this.row(z,-1)).join('')}</div>`}}
  html+=`<div class="rows">${list}</div>`;
  }
  if(bottom&&(!s.mode||s.text()))html+=`<div class="cite">${I.q}<span class="t">${this.cite()}</span><span class="e">Edit ⌄</span></div>`;
  html+=o.place=='side'?`<div class="foot"><span class="sp"></span>${this.go()}</div>`:o.cite=='bar'?`<div class="foot"><span class="sp">${I.q}<span>${this.cite()}</span></span><span class="chip">APA ⌄</span><span class="chip"><kbd>⌘K</kbd></span>${this.go()}</div>`:`<div class="foot"><span class="chip">APA ⌄</span><span class="sp"></span>${o.versions&&s.list1?.i==15?`<button class="chip check" data-do="find" data-action="check">${s.check?'Back to search':'Check document'}</button>`:'<span class="chip">Commands <kbd>⌘K</kbd></span>'}${this.go()}</div>`;
  $.mid.innerHTML=html;
  if(s.mode){
   $.mid.querySelector('.go').disabled=!s.text();
   const rows=$.mid.querySelector('.results'),on=rows.querySelector('.on');
   if(on&&on.offsetTop+on.offsetHeight>rows.clientHeight)rows.scrollTop=on.offsetTop+on.offsetHeight-rows.clientHeight
  }
  $.pane.style.display=look?'':'none';if(look){const p=s.list1,said=`<p class="said"><span class="near">${esc(p.n)}</span> ${o.look=='page'?'':`<mark>${esc(p.s)}</mark>`}</p>`;
   $.pane.innerHTML=`${s.mode?'<button class="close" data-do="look" aria-label="Close preview">×</button>':''}<h5>${esc(p.t)}</h5><small>${esc(p.f)} ${esc(p.a)} · ${p.y} · ${esc(p.j)}</small>${o.look=='page'?'':said}${o.look=='sentence'?'<div class="fold"></div>':`<div class="fold"><div class="sheet"><h6>${esc(p.t)}</h6><div>${LOREM[0]}<p>${esc(p.n)} <mark>${esc(p.s)}</mark> ${LOREM[1]}</p>${LOREM[2]}</div></div></div>`}<footer><span>Page ${p.p}</span><span class="chip" style="flex:none">Open PDF</span><button class="chip" data-do="page" tabindex="-1" style="flex:none">Cite this page</button></footer>`}
 }
}
const LOREM=['<p>The first measurements were made at sunrise, before the wind had time to roughen the water. At six stations along the shore we marked the waterline with short willow stakes and noted the hour.</p><p>Observations at the northern station were harder. The mud there is soft, and the stakes leaned within days of being set, so we replaced them with stones that could be seen from the path.</p>','Larger ones kept their course for the whole season, even where the bank had been cut back by ice.','<p>We returned every month. On each visit the depth was taken twice, once on the way out and once on the way home, and the two were averaged only when they differed by less than a hand.</p><p>What the record shows is a shore that repeats itself. A bend that vanished in autumn was back by spring, a few steps from where it had been, as though the marsh remembered it.</p><p>Two visits were lost to fog. We left those rows empty and did not fill them by guessing.</p><p>The survey was repeated in spring, when the banks are lowest. Two boats kept to the inner passage and one did not.</p>'];
const SKY='<svg viewBox="0 0 600 215" preserveAspectRatio="none" aria-hidden="true"><defs><linearGradient id="fksky" x2="0" y2="1"><stop stop-color="#f4c58b"/><stop offset=".6" stop-color="#e88674"/><stop offset="1" stop-color="#8a6787"/></linearGradient></defs><rect width="600" height="126" fill="url(#fksky)"/><circle cx="425" cy="50" r="24" fill="#ffe9b8"/><path d="M0 108q80-12 160 0t170-2 270 0v109H0z" fill="#437d99"/><path d="M0 135q120-14 240 2t360-4v82H0z" fill="#376b88"/><path d="M0 162q150-14 300 0t300-2v55H0z" fill="#2b5272"/><path d="M0 188q170 10 330-6t270 6v27H0z" fill="#1f3a5c"/></svg>';

// A scene is a short text: "type tidal; wait 900; down; look; return"
async function play(s,scene,sig){const nap=ms=>new Promise(r=>setTimeout(r,ms));
 s.reset(s.looks=='appear'?{open:false}:s.looks=='lookOpen'?{q:'tidal'}:{});
 for(const st of scene.split(';').map(x=>x.trim()).filter(Boolean)){if(sig.aborted)return;const [v,...r]=st.split(' '),a=r.join(' ');
  if(v=='wait')await nap(+a||800);
  else if(v=='reveal'||v=='hide'){
   s.set(s.looks=='appear'?{open:v=='reveal'}:{look:v=='reveal'});
   if(v=='reveal')s.views.forEach(view=>view.reveal(a=='slow'));
   await nap(420)
  }
  else if(v=='write')for(const c of a){if(sig.aborted)return;s.set({after:s.after+c});await nap(105)}
  else if(v=='cite'){
   if(a.startsWith('number')){for(let i=7;i<=a.length;i++){if(sig.aborted)return;s.change(a.slice(0,i));await nap(145)}}
   else s.change(a);
   await nap(420)
  }
  else if(v=='type')for(const c of a){if(sig.aborted)return;s.set({q:s.q+c});await nap(105)}
  else if(v=='back')for(let i=0;i<(+a||1);i++){if(sig.aborted)return;s.set({q:s.q.slice(0,-1)});await nap(75)}
  else if(v=='space'){s.set({q:s.q+' '});await nap(105)}
  else{if(v=='find')s.act(a);if(v=='down')s.move(1);if(v=='up')s.move(-1);if(v=='look')s.set({look:!s.look});if(v=='add')s.add();if(v=='page')s.set({typed:a||String(s.list1.p)});if(v=='return')s.enter();if(v=='open')s.reset();if(v=='clear')s.set({q:''});await nap(420)}}
 }
// finding.js, citation.js, looks.js and writing.js each make a kit of this one (window.Finding and so on).
window.Finder={Session,Stage,play,PAPERS:P,ICONS:I,esc};
}
