/* Nothing matches, drawn again after the comment "much better design needed for all this" on `none`.
   Rules here: a paper that isn't a match is never what Return cites; the line at the bottom always says what Return does. Each version keeps its own state. */
{
const esc=s=>String(s).replace(/[&<>"]/g,c=>'&#'+c.charCodeAt(0)+';'),svg=p=>`<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${p}</svg>`;
const DOC=svg('<path d="M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6"/>'),WEB=svg('<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="3.8" ry="9"/><path d="M3 12h18"/>'),X=svg('<path d="M5 5l14 14M19 5L5 19"/>'),{bird,q}=window.Finder.ICONS,QM=q.replace('class="qm"','class="q"');
const MINE=window.Finder.PAPERS.slice(0,14);
const ONLINE=[{t:'Winter fog on Reed Bank',a:'Vale',y:2024,j:'Coastal Field Notes'},{t:'Fog signals and winter harbours',a:'Moss',y:2018,j:'Shoreline Studies'},{t:'How fog forms over cold water',a:'Dale',y:2011,j:'Shoreline Studies'}];
const words=s=>s.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean),has=(s,w)=>words(String(s)).some(x=>x.startsWith(w));
const where=(p,w)=>has([p.t,p.f,p.a,p.y,p.j].join(' '),w)?'row':has(p.s,w)?'s':has(p.n,w)?'n':'';
const mark=(s,ws)=>esc(s).replace(/[\p{L}\p{N}]+/gu,x=>ws.some(w=>w.length>1&&x.toLowerCase().startsWith(w))?`<i>${x}</i>`:x);
const cite=p=>`(${p.a}, ${p.y})`;
class Session{constructor(){this.views=[]}
 reset(){this.views.forEach(v=>v.reset())}draw(){}
 set(o){this.views.forEach(v=>v.set(o))}}
class Stage{
 constructor(el,session,o){this.el=el;this.o=o;this.ses=session;el.classList.add('nr');
  el.innerHTML=`<div class="doc"></div><section class="pan" aria-label="Ibis"><div class="sea">${bird}<input data-focus aria-label="Search" placeholder="Search" spellcheck="false" autocomplete="off" autocapitalize="off"><button data-a="clear" aria-label="Clear">${X}</button></div><div class="lst"></div><div class="ret"></div></section>`;
  const $=c=>el.querySelector(c);this.in=$('input');this.doc=$('.doc');this.pan=$('.pan');this.lst=$('.lst');this.ret=$('.ret');
  const touch=()=>session.onTouch?.();
  this.in.oninput=()=>{touch();this.set({q:this.in.value})};
  this.in.onkeydown=e=>{const k=e.key;if(k=='ArrowDown')this.move(1);else if(k=='ArrowUp')this.move(-1);else if(k=='Enter')this.go();else if(k=='Escape')this.set({q:''});else return;touch();e.preventDefault();e.stopPropagation()};
  el.addEventListener('click',e=>{touch();const b=e.target.closest('[data-a]');if(!this.open){this.reset();this.in.focus({preventScroll:true});return}if(!b)return;const {a,v}=b.dataset;
   if(a=='clear')this.set({q:''});if(a=='word')this.set({q:v});if(a=='go')this.go();if(a=='row'){if(this.sel==+v&&this.items[+v].web)this.go();else{this.sel=+v;this.draw()}}
   if(this.open)this.in.focus({preventScroll:true})});
  session.views.push(this);this.reset()}
 reset(){clearTimeout(this.t);this.open=true;this.put='';this.set({q:''})}
 set({q}){clearTimeout(this.t);this.q=q;this.online='';this.find();this.draw()}
 // What the list holds: rows a person can stand on, and the headings between them.
 find(){const ws=words(this.q),web={web:1},n=this.o.way;this.ws=ws;this.lines=[];this.miss=false;
  const all=MINE.filter(p=>ws.every(w=>where(p,w))).sort((a,b)=>ws.filter(w=>where(b,w)=='row').length-ws.filter(w=>where(a,w)=='row').length);
  if(this.online=='done')this.lines=[{ttl:`Online, for “${this.q.trim()}”`},...ONLINE.map(p=>({p,ws,net:1}))];
  else if(this.online)this.lines=[{wait:`Looking for “${this.q.trim()}”`}];
  else if(!ws.length)this.lines=[{ttl:'Cited here recently'},...[9,0,2,6,3].map(i=>({p:MINE[i],ws:[]}))];
  else if(all.length)this.lines=[{ttl:'Your papers'},...all.slice(0,5).map(p=>({p,ws}))];
  else{this.miss=true;
   const by=ws.map(w=>({w,ps:MINE.filter(p=>where(p,w))})).filter(g=>g.ps.length),none=ws.length>1?`None of your papers has ${ws.length==2?'both words':'all of these words'}`:'None of your papers has this word';
   const near=[];for(let i=0;i<4;i++)for(const g of by)if(g.ps[i]&&!near.some(r=>r.p==g.ps[i]))near.push({p:g.ps[i],ws:ws.filter(w=>where(g.ps[i],w)),tag:1});
   const one=near.slice(0,innerWidth<600?3:4);
   if(n=='words'&&by.length){let room=by.length>1?3:4;by.slice(0,2).forEach((g,i)=>{const take=Math.min(g.ps.length,i?Math.max(1,room):by[1]?Math.max(2,3-by[1].ps.length):room);room-=take;this.lines.push({grp:g.w,n:g.ps.length},...g.ps.slice(0,take).map(p=>({p,ws:[g.w]})))});this.lines.push(web)}
   else if(n=='first')this.lines=[{...web,top:1},{cut:1},{ttl:by.length?'Yours, with only some of the words':none},...one];
   else this.lines=[{ttl:none+(one.length?'. These come close:':'')},...one,one.length?web:{...web,top:1}]}
  this.items=this.lines.filter(l=>l.p||l.web);const w=this.items.findIndex(l=>l.web);this.sel=w<0?0:w}
 move(d){this.sel=Math.max(0,Math.min(this.items.length-1,this.sel+d));this.draw()}
 go(){const it=this.items[this.sel];if(!it)return;if(it.web){this.online='wait';this.find();this.draw();this.t=setTimeout(()=>{this.online='done';this.find();this.draw()},900);return}
  this.put=cite(it.p);this.open=false;this.draw()}
 row(l){const i=this.items.indexOf(l),on=i==this.sel?' on':'',A=`data-a="row" data-v="${i}" tabindex="-1"`;
  if(l.web)return `<button class="rw web${l.top?' top':''}${on}" ${A}>${WEB}<span class="w"><b>Look online for “${esc(this.q.trim())}”</b></span></button>`;
  const p=l.p,at=l.ws.map(w=>[w,where(p,w)]).find(x=>x[1]&&x[1]!='row'),said=!l.net&&at&&p[at[1]];
  const top=said?mark(said,l.ws):mark(p.t,l.ws),low=said?`${esc(p.a)}, ${p.y} · ${esc(p.t)} · p. ${p.p}`:`${esc(p.a)} · ${p.y} · ${esc(p.j)}`;
  const tag=l.tag&&this.ws.length>1?`<span class="has">${this.ws.map(w=>l.ws.includes(w)?'':`<s aria-label="without ${esc(w)}">${esc(w)}</s>`).join('')}</span>`:'';
  return `<button class="rw${on}" ${A}>${l.net?WEB:DOC}<span class="w"><b>${top}</b><small>${low}</small></span>${tag}</button>`}
 draw(){const it=this.items[this.sel];
  this.doc.innerHTML=`<h4>Steering by ear</h4><p>On cold mornings the far bank disappears, and we steer by ear${this.put?` <span class="put">${esc(this.put)}</span>.`:''}&#8288;<span class="car"></span></p>`;
  this.pan.hidden=!this.open;if(!this.open)return;
  if(this.in.value!=this.q)this.in.value=this.q;this.el.querySelector('[data-a=clear]').hidden=!this.q;
  this.lst.innerHTML=this.lines.map(l=>l.ttl?`<div class="ttl">${esc(l.ttl)}</div>`:l.cut?'<div class="cut"></div>':l.wait?`<div class="wait" role="status">${esc(l.wait)}</div>`:l.grp?`<button class="grp" data-a="word" data-v="${esc(l.grp)}" tabindex="-1"><span>Only <strong>${esc(l.grp)}</strong></span><span class="all">${l.n==1?'1 paper':`See all ${l.n}`}</span></button>`:this.row(l)).join('');
  const s=esc(this.q.trim()),go=t=>`<button class="go" data-a="go">${t}<kbd>↩</kbd></button>`;
  this.ret.innerHTML=!it?'<span class="t how">You can go on typing.</span>':it.web?`<span class="t how">Sends only “${s}” to OpenAlex.</span>${go('Look Online')}`:it.net?`${QM}<span class="t">${esc(cite(it.p))}</span>${go('Save and Cite')}`:`${QM}<span class="t">${esc(cite(it.p))}</span>${go('Paste into Word')}`}
}
async function play(s,scene,sig){s.reset();const nap=ms=>new Promise(r=>setTimeout(r,ms));
 for(const st of scene.split(';').map(x=>x.trim())){if(sig.aborted)return;const [v,...r]=st.split(' '),a=r.join(' ');
  if(v=='wait')await nap(+a);else if(v=='type')for(const c of a){if(sig.aborted)return;s.views.forEach(x=>x.set({q:x.q+c}));await nap(110)}
  else{s.views.forEach(x=>v=='up'?x.move(-1):v=='down'?x.move(1):x.go());await nap(300)}}}
window.Near={Session,Stage,play,calm:s=>s.set({q:'winter fog'})};
window.EXPERIMENTS.push({id:'none2',kit:'Near',alone:true,group:'Finding',q:'Nothing matches: near papers and a look online, drawn again',
 say:'You try “winter fog”. In all three, Return never cites a paper that isn’t a match, and the line at the bottom says what Return does.',
 play:'wait 900; type winter; wait 1100; type  fog; wait 4200; return; wait 60000',
 options:[{name:'By word',set:{way:'words'},but:'With many words, only the first two get a group.'},
  {name:'One list',set:{way:'list'},but:'The missing word is crossed out at the end of each row, so there is more to read.'},
  {name:'Online first',set:{way:'first'},but:'Your own papers stand second, though you may have mistyped.'}],
 pick:0,why:'you see at once which word finds something, and one press shows all of it.'});
window.EXPERIMENTS.find(e=>e.id=='none').next='none2';
}
