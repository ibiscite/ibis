/* The five small parts behind every idea (briefs/parts.md). One line of parts; a source with its page and words travels through it.
   STATE says what Ibis has: 1 yes, 2 partly, 0 not yet. The command line in C is invented. */
{
const esc=s=>String(s).replace(/[&<>"]/g,c=>'&#'+c.charCodeAt(0)+';');
const S={
 gull:{a:'Reed',i:'L.',y:2023,t:'Gulls in harbour towns',j:'Shoreline Studies',p:39,w:'Gulls preferred lamps near water to lamps inland.'},
 lamp:{a:'Vale',i:'J.',y:2022,t:'Lamps along the shore',j:'Shoreline Studies',p:12,w:'Forty lamps burned until midnight.'},
 chan:{a:'Calder',i:'T.',y:2020,t:'The shape of tidal channels',j:'Coastal Field Notes',p:412,w:'The smallest channels moved the most.'},
 ice:{a:'Fen',i:'N.',y:2020,t:'Tidal currents beneath winter ice',j:'Draft',p:6,w:'The current turned an hour before the surface showed it.'},
 night:{a:'Tarn',i:'O.',y:2024,t:'Night birds and harbour light',j:'Coastal Field Notes',p:7,w:'Birds gathered where the lamps met the water.'}
};
const PARTS=[
 ['take','Take','What do you have?',[['words','A few words',1],['claim','A sentence of yours',2],['doi','A DOI',1],['draft','Your draft',1],['list','A colleague’s list',2],['photo','A photo of a page',0]]],
 ['find','Find','Where to look?',[['title','By title and name',1],['said','By what it says',2],['online','Online',1],['cites','What cites it',0]]],
 ['check','Check','What to make sure of?',[['real','Is it withdrawn?',1],['says','Does the page say so?',2],['differs','What differs from mine?',2],['newer','Is there a newer one?',2]]],
 ['write','Write','In which form?',[['cite','A citation',1],['quote','A quotation',1],['refs','A list',1],['bib','A .bib entry',1],['link','A link to the page',2]]],
 ['put','Put','Where to?',[['word','Into Word',1],['copy','On the clipboard',1],['file','Into your .bib',1],['folder','In a folder to send',1],['show','Only show me',1]]]
];
const ORDER=PARTS.map(p=>p[0]),part=k=>PARTS[ORDER.indexOf(k)],opt=(k,v)=>part(k)[3].find(o=>o[0]==v);
const LINES=[
 ['Cite what you half remember','words said - cite word'],
 ['Where is this sentence from?','claim said says quote show'],
 ['Paste a DOI and cite it','doi online real cite word'],
 ['Bring dead citations back','draft title - cite word'],
 ['Hand over a draft','draft title real refs folder'],
 ['See what a colleague changed','list - differs bib file'],
 ['Link to the exact page','words said - link copy'],
 ['Quote a printed book','photo said - quote word'],
 ['Is there something newer?','draft title newer refs show']
].map(([n,l])=>[n,Object.fromEntries(l.split(' ').map((v,i)=>[ORDER[i],v=='-'?null:v]))]);

// What each part hands on: a list of places {s: source, p: page, w: words, ...}, or q: words nobody has found yet
function run(set){
 let x={words:[{q:'lamps near water'}],claim:[{q:'Gulls keep to lamps by the water.',claim:1}],doi:[{q:'10.1234/tarn.2024',id:1}],
  draft:[{s:'chan',p:412},{s:'ice'},{q:'(Vale 2022)',dead:1,no:'Only text'}],list:[{s:'chan',from:'chan'},{s:'gull',theirs:1}],photo:[{q:'Gulls preferred lamps near water',p:39,photo:1}]}[set.take];
 const out=[x],F=set.find,C=set.check;
 x=x.flatMap(o=>{
  if(!F)return [o];
  if(F=='cites')return o.s?[{s:'night',rel:1}]:[{...o,no:'Start from a paper'}];
  if(F=='said'&&o.s)return [{...o,p:S[o.s].p,w:1}];
  if(o.s)return [o];
  if(o.dead)return [{s:'lamp',found:1}];
  if(o.id)return F=='online'?[{s:'night',found:1}]:[{...o,no:'Not in your papers'}];
  if(F=='online')return [{s:'night',found:1}];
  if(F=='title')return [{s:o.claim||o.photo?'gull':'lamp',p:o.p,found:1}];
  return [{s:'gull',p:39,w:1,found:1,claim:o.claim}]});
 out.push(x);
 x=x.map(o=>{if(!C)return o;if(!o.s)return {...o,no:'No source to check yet'};
  if(C=='real')return {...o,ok:'Not withdrawn'};
  if(C=='newer')return o.s=='ice'?{...o,ok:'Published in 2021',now:2021}:{...o,ok:'The newest'};
  if(C=='differs')return o.theirs?{...o,ok:'Page 39 is new to you',p:39,mark:1}:{...o,ok:set.take=='list'?'The same':'Nothing to compare'};
  return o.p?{...o,ok:'The page says so',w:1}:{...o,bad:'No page to look at'}});
 out.push(x);
 const marked=x.filter(o=>o.mark),known=marked.length?marked:x.filter(o=>o.s),lost=x.filter(o=>!o.s).length,W=set.write||'cite';let text=null;
 if(known.length){const pg=o=>o.p?`, p. ${o.p}`:'',yr=o=>o.now||S[o.s].y,c='('+known.map(o=>`${S[o.s].a}, ${yr(o)}${pg(o)}`).join('; ')+')';
  const q=known.find(o=>o.w||o.p&&W=='quote');
  text=W=='cite'?[c]:W=='quote'?(q?[`“${S[q.s].w}” (${S[q.s].a}, ${yr(q)}${pg(q)})`]:[c]):W=='refs'?known.map(o=>`${S[o.s].a}, ${S[o.s].i} (${yr(o)}). ${S[o.s].t}. ${S[o.s].j}.`)
   :W=='bib'?known.map(o=>`@article{${S[o.s].a.toLowerCase()}${yr(o)},\n  title = {${S[o.s].t}}${o.mark?',\n  pages = {39}':''}\n}`):known.map(o=>`${S[o.s].a} ${yr(o)}${pg(o)}`)}
 return {out,text,lost,W,known}
}
const card=o=>{if(!o.s)return `<span class="tk q">${esc(o.q)}${o.no?`<em>${esc(o.no)}</em>`:''}</span>`;const s=S[o.s];
 return `<span class="tk"><b>${s.a} ${o.now||s.y}</b>${o.p?` p. ${o.p}`:''}${o.w?`<i>“${esc(s.w)}”</i>`:''}${o.ok?`<u>${esc(o.ok)}</u>`:''}${o.bad?`<em>${esc(o.bad)}</em>`:''}</span>`};
const flag=n=>n==1?'':`<small class="fl">${n?'Partly there':'Not yet'}</small>`;

function result(set,r,own,may){
 if(!r.text)return `<div class="rs stop"><h3>Ibis doesn’t know the source yet</h3><p>${set.find?'Try another way to find it.':'Find is switched off.'}</p>${may?'<button data-part="find">Change Find</button>':''}</div>`;
 const t=r.text.map(x=>r.W=='link'?`<a>${esc(x)}</a>`:r.W=='bib'?`<pre>${esc(x)}</pre>`:r.W=='refs'?`<p class="ref">${esc(x)}</p>`:`<mark>${esc(x)}</mark>`).join(' '),block=r.W=='refs'||r.W=='bib';
 const lost=r.lost?`<p class="lost">${r.lost==1?'One is':r.lost+' are'} still not found, and left out.</p>`:'',P=set.put||'show';
 const h={word:'In Word',copy:'On the clipboard',file:'In your .bib, after you have seen the change',folder:'In one folder',show:'On the screen, nothing is changed'}[P];
 const body=P=='word'?(set.take=='draft'&&r.W=='cite'?`<p class="doc">The channel moved after the storm, the ice held, and the lamps burned until midnight ${t}.</p>`:block?`<div class="doc"><p>At dusk the birds gather under the harbour lamps.</p>${t}</div>`:`<p class="doc">At dusk the birds gather under the harbour lamps ${t}.</p>`)
  :P=='folder'?`<div class="fo"><span>Reading list</span>${r.known.map(o=>`<span>${S[o.s].a} ${S[o.s].y}.pdf</span>`).join('')}<span>Sources.bib</span></div>${block?t:''}`
  :P=='file'&&r.W!='bib'?`<pre>${esc(r.known.map(o=>`@article{${S[o.s].a.toLowerCase()}${S[o.s].y}, …}`).join('\n'))}</pre>`:block?t:`<p class="${P=='copy'?'':'doc'}">${t}</p>`;
 return `<div class="rs"><h3>${h}${own?'<span class="own">Your own line</span>':''}</h3>${body}${lost}</div>`
}
const same=(a,b)=>ORDER.every(k=>(a[k]||null)==(b[k]||null));

class Session{
 constructor(){this.views=[];this.reset()}
 reset(){this.set({line:0,parts:{...LINES[0][1]},open:null,at:5})}
 set(o){Object.assign(this,o);this.draw()}
 pick(i){this.set({line:i,parts:{...LINES[i][1]},open:null,at:5})}
 swap(k,v){this.set({parts:{...this.parts,[k]:v},at:5})}
 draw(){this.views.forEach(v=>v.draw())}
 calm(){this.reset()}
}
class Stage{
 constructor(el,session,set){this.el=el;this.s=session;this.way=set.way;el.classList.add('pt');session.views.push(this);
  el.onclick=e=>{const b=e.target.closest('button');if(!b)return;const d=b.dataset;session.onTouch?.();
   if(d.line)session.pick(+d.line);if(d.part)session.set({open:session.open==d.part?null:d.part,at:5});if(d.v!=null)session.swap(session.open,d.v||null)};
  this.draw()}
 chain(r){const s=this.s;return `<div class="ch">${PARTS.map(([k,n],i)=>{const v=s.parts[k],o=v&&opt(k,v),on=i<s.at;
   return `<div class="bk ${on?'':'wait'}"><button class="pa ${o?o[2]==0?'new':'':'off'}" data-part="${k}" aria-expanded="${s.open==k}"><span>${n}</span><b>${o?o[1]:'Skipped'}</b>${o?flag(o[2]):''}</button><div class="tks">${on&&o?i<3?r.out[i].map(card).join(''):i==3?(r.text?`<span class="tk tx">${esc(r.text[0].split('\n')[0])}${r.text.length>1?`<u>and ${r.text.length-1} more</u>`:''}</span>`:''):r.text?'<span class="tk done">Done</span>':'':''}</div></div>${s.open==k?this.menu():''}`}).join('')}</div>${s.open?'':'<p class="hint">Press a part to swap it.</p>'}`}
 menu(){const s=this.s;const p=part(s.open),may=!['take','put','write'].includes(s.open);
  return `<div class="mn" role="group" aria-label="${p[1]}"><h3>${p[1]}. ${p[2]}</h3><div>${p[3].map(o=>`<button data-v="${o[0]}" aria-pressed="${s.parts[s.open]==o[0]}">${o[1]}${flag(o[2])}</button>`).join('')}${may?`<button data-v="" aria-pressed="${!s.parts[s.open]}">Skip</button>`:''}</div></div>`}
 typed(){const p=this.s.parts;return `<pre class="cl">$ ibis take ${p.take=='words'?'"lamps near water"':p.take=='claim'?'"Gulls keep to lamps by the water."':p.take=='doi'?'10.1234/tarn.2024':{draft:'chapter-3.docx',list:'from-jo.bib',photo:'page.jpg'}[p.take]}${['find','check','write','put'].filter(k=>p[k]).map(k=>` \\\n  | ibis ${k} ${{said:'--said',title:'--title',online:'--online',cites:'--citing',real:'withdrawn',says:'page',differs:'--with mine.bib',newer:'newer',cite:'apa',quote:'quote',refs:'list',bib:'bib',link:'link',word:'word',copy:'clipboard',file:'mine.bib',folder:'to-send/',show:'screen'}[p[k]]}`).join('')}</pre>`}
 draw(){const s=this.s,r=run(s.parts),held=this.el.contains(document.activeElement)&&document.activeElement.dataset,left=this.el.querySelector('.ln')?.scrollLeft||0;
  const own=LINES.findIndex(l=>same(l[1],s.parts));
  this.el.innerHTML=`<div class="ln" role="group" aria-label="What Ibis can do">${LINES.map((l,i)=>`<button data-line="${i}" aria-pressed="${i==own}">${l[0]}</button>`).join('')}</div>`+
   (this.way=='swap'?this.chain(r):this.way=='typed'?this.typed():'')+(s.at>4?result(s.parts,r,own<0,this.way=='swap'):'<div class="rs wait"></div>');
  const ln=this.el.querySelector('.ln');ln.scrollLeft=left;
  if(held){const k=['line','part','v'].find(k=>held[k]!=null);if(k)[...this.el.querySelectorAll(`[data-${k}]`)].find(b=>b.dataset[k]==held[k])?.focus({preventScroll:true})}}
}
async function play(s,_,sig){
 const nap=ms=>new Promise(r=>setTimeout(r,ms)),go=async(o,ms)=>{if(sig.aborted)return;typeof o=='function'?o():s.set(o);await nap(ms)};
 s.reset();await go({at:0},500);for(let i=1;i<=5;i++)await go({at:i},i==5?2600:850);
 await go({open:'write'},1000);await go(()=>s.swap('write','link'),1200);await go({open:'put'},800);await go(()=>s.swap('put','copy'),2400);
 await go({open:null},300);await go(()=>s.pick(4),0)
}
window.Parts={Session,Stage,play,LINES,run};
window.EXPERIMENTS.unshift({id:'parts',kit:'Parts',group:'How it all fits',many:true,alone:true,
 q:'Five small parts make almost every idea. Who may join them?',
 say:'Your thought about building blocks. A source with its page and words travels through five parts. Press something Ibis should do, then swap one part and see what comes out. You can keep more than one.',
 options:[{name:'Anyone can swap a part',set:{way:'swap'},but:'One more thing to understand, so it stays one press away.'},
 {name:'Ready-made only',set:{way:'ready'},but:'The parts stay hidden. Whatever we didn’t think of has to wait for us.'},
 {name:'Typed, like curl',set:{way:'typed'},but:'For scripts and AI apps. Most people never open a terminal. These commands are invented.'}],
 pick:0,why:'you mostly press a name, and can still make Ibis do something nobody planned.'});
}
