/* A document whose citations are only text, with Ibis beside it in Word. Two ways to repair it.
   Unlike the picker, each version keeps its own state and plays its own scene, so the effort can be compared. */
{
const P=window.Likeness.PAPERS,esc=s=>String(s).replace(/[&<>"]/g,c=>'&#'+c.charCodeAt(0)+';');
const at=(a,y)=>P.find(p=>p.a==a&&p.y==y);
// t: what stands in the text. m: the papers it fits. or: what it may mean instead.
const FOUND=[{t:'(Calder, 2020)',m:[at('Calder',2020)]},{t:'(Fen, 2021, p. 88)',m:[at('Fen',2021)]},{t:'(Vale, 2022)',m:[at('Vale',2022)]},{t:'(Dale, 2015; Wren, 2016)',m:[at('Dale',2015),at('Wren',2016)]},
 {t:'(Sedge, 2012)',or:[at('Sedge',2022),at('Sedge',2021),at('Sedge',2020)]},{t:'(Harrow, 2018)'}];
const TEXT=['Salt marshes keep a record of every season. After a storm the smallest channels move the most @0. Under winter ice the current turns before the surface shows it @1.',
 'People keep records too. The lamps along the shore were lit earlier each winter @2. Storms leave mud, and pilots leave few notes @3.',
 'Where a wall is opened, the meadow takes back its old channels @4. Nobody has yet counted the reeds @5.'];
const BIRD='<svg viewBox="150 170 760 820" aria-hidden="true"><g transform="translate(-40.103 -81.002) scale(10.71527)"><path d="M36 80C35 70 30 62 32 52 33.5 45 36.5 40.5 41 38" fill="none" stroke="#C23A1C" stroke-width="8.5" stroke-linecap="round"/><path d="M41 25C62 25.5 77 39 84.5 69 75 50 63 41.5 43 43.2z" fill="#C23A1C"/><circle cx="41" cy="34.5" r="9.5" fill="#C23A1C"/></g></svg>';
const TICK='<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4.5 10.5l3.6 3.6 7.4-8"/></svg>';
const n=(k,one,many)=>`${k} ${k==1?one:many}`;

class Session{
 constructor(){this.views=[]}
 reset(){this.views.forEach(v=>v.reset())}
 draw(){this.views.forEach(v=>v.fit())}
 calm(){}
}
class Stage{
 constructor(el,session,set){this.s=session;this.o=set;this.el=el;el.classList.add('lk','rp');el.innerHTML='<div class="in"><div class="bar">Chapter 2.docx</div><div class="doc"></div><section class="fl"></section></div>';
  this.$=c=>el.querySelector(c);el.onclick=e=>{const b=e.target.closest('[data-do]');if(!b)return;session.onTouch?.();this.act(b.dataset.do,b.dataset.i,b.dataset.v)};
  new ResizeObserver(()=>this.fit()).observe(el);session.views.push(this);this.reset()}
 fit(){const w=this.el.clientWidth;if(!w)return;const tall=w<560,W=tall?460:860,H=tall?940:620;this.el.classList.toggle('tall',tall);this.el.style.aspectRatio=`${W}/${H}`;const s=this.$('.in').style;s.width=W+'px';s.height=H+'px';s.transform=`scale(${w/W})`}
 // state per citation: text, live or left (stays as text because you said so)
 reset(){this.st=FOUND.map(()=>'text');this.tick=FOUND.map(f=>!!f.m);this.choice=FOUND.map(()=>null);this.now=0;this.past=[];this.draw();this.fit()}
 keep(){this.past.push(JSON.stringify([this.st,this.tick,this.choice,this.now]))}
 can(i){return !!FOUND[i].m||this.choice[i]!=null}
 next(){const k=this.st.indexOf('text',this.now+1);this.now=k>=0?k:this.st.indexOf('text')}
 act(d,i,v){i=+i;
  if(d=='yes'){this.keep();this.st[this.now]='live';this.next()}
  if(d=='leave'){this.keep();this.st[this.now]='left';this.next()}
  if(d=='choose'){this.choice[i]=+v;this.tick[i]=true;this.now=i}
  if(d=='tick'){this.tick[i]=!this.tick[i];this.now=i}
  if(d=='show')this.now=i;
  if(d=='go'){this.keep();this.st=this.st.map((s,k)=>s=='text'&&this.tick[k]&&this.can(k)?'live':s);const k=this.st.indexOf('text');this.now=k}
  if(d=='undo'&&this.past.length)[this.st,this.tick,this.choice,this.now]=JSON.parse(this.past.pop());
  this.draw()}
 words(i){return this.choice[i]!=null&&FOUND[i].or?`(Sedge, ${FOUND[i].or[this.choice[i]].y})`:FOUND[i].t}
 paper(p){return `<b>${esc(p.t)}</b><small>${esc(p.f)} ${esc(p.a)} · ${p.y} · ${esc(p.j)}</small>`}
 choices(i){return `<div class="ch" role="radiogroup" aria-label="Which paper is it?">${FOUND[i].or.map((p,k)=>`<button role="radio" aria-checked="${this.choice[i]==k}" data-do="choose" data-i="${i}" data-v="${k}"><i></i><span>${esc(p.a)}, ${p.y}<small>${esc(p.t)}</small></span></button>`).join('')}</div>`}
 draw(){const f=document.activeElement,held=this.el.contains(f)?f.dataset:null,key=held&&[held.do,held.i,held.v].join();
  const live=this.st.filter(s=>s=='live').length,open=this.st.filter(s=>s=='text').length;
  this.$('.doc').innerHTML='<div class="sheet2"><h4>How a shoreline remembers</h4>'+TEXT.map(t=>`<p>${t.replace(/@(\d)/g,(_,i)=>`<span class="c ${this.st[i]} ${i==this.now&&open?'now':''}">${esc(this.st[i]=='live'?this.words(i):FOUND[i].t)}</span>`)}</p>`).join('')+'</div>';
  this.$('.fl').innerHTML=`<header>${BIRD}<h5>Repair citations</h5></header>`+(this.o.way=='one'?this.one(live,open):this.all(live,open));
  if(key){const b=[...this.el.querySelectorAll('[data-do]')].find(b=>[b.dataset.do,b.dataset.i,b.dataset.v].join()==key);(b||this.$('.main1')||this.$('[data-do]'))?.focus({preventScroll:true})}}
 undo(){return `<button class="b2" data-do="undo" ${this.past.length?'':'disabled'}>Undo</button>`}
 one(live,open){
  if(!open)return `<div class="mid2"><p class="big">${n(live,'citation works','citations work')} again</p><p class="dim">${n(6-live,'stays','stay')} as text.</p></div><footer>${this.undo()}</footer>`;
  const i=this.now,x=FOUND[i],w=this.words(i),done=6-open;
  return `<div class="mid2"><div class="steps" aria-hidden="true">${this.st.map((s,k)=>`<i class="${s} ${k==i?'now':''}"></i>`).join('')}</div><p class="dim">${done+1} of 6</p><p class="lab">In your text</p><p class="big">${esc(x.t)}</p>`+
  (x.m?`<p class="lab">In your library</p>${x.m.map(p=>`<div class="pa">${this.paper(p)}</div>`).join('')}`:
   x.or?`<p class="lab">No paper by Sedge from 2012. Which one is it?</p>${this.choices(i)}${w!=x.t?`<p class="dim">Your text will say ${esc(w)}.</p>`:''}`:
   `<p class="lab">Not in your library</p><p class="dim">Add the paper, then check the document again.</p>`)+
  `</div><footer>${this.can(i)?`<button class="b1 main1" data-do="yes">Yes, repair it</button><button class="b2" data-do="leave">No</button>`:x.or?`<button class="b1" disabled>Yes, repair it</button><button class="b2 main1" data-do="leave">No</button>`:`<button class="b1 main1" data-do="leave">Leave as text</button>`}<span></span>${this.undo()}</footer>`}
 all(live,open){const go=this.st.filter((s,k)=>s=='text'&&this.tick[k]&&this.can(k)).length;
  const row=i=>{const x=FOUND[i],s=this.st[i],t=s=='live'?this.words(i):x.t,t2=this.words(i);const sub=x.m?x.m.map(p=>p.t).join('; '):s=='live'?x.or[this.choice[i]].t:this.choice[i]!=null?`Your text will say ${t2}.`:x.or?'No paper by Sedge from 2012. Which one is it?':'Not in your library. Stays as text.';
   const box=s=='live'?`<span class="ok">${TICK}</span>`:this.can(i)?`<button class="cb" role="checkbox" aria-checked="${this.tick[i]}" aria-label="${esc(x.t)}" data-do="tick" data-i="${i}">${this.tick[i]?TICK:''}</button>`:'<span class="cb no"></span>';
   return `<div class="ro ${s} ${i==this.now&&open?'now':''}">${box}<button class="wo" data-do="show" data-i="${i}"><b>${esc(t)}</b><small>${esc(sub)}</small></button></div>${x.or&&s!='live'?this.choices(i):''}`};
  return `<div class="mid2"><p class="big">${live?`${n(live,'citation works','citations work')} again`:'6 citations are only text'}</p><p class="lab">${live?'Repaired':'Found in your library'}</p>${[0,1,2,3].map(row).join('')}<p class="lab">Please look</p>${[4,5].map(row).join('')}</div>
  <footer>${go?`<button class="b1 main1" data-do="go">Repair ${go}</button>`:''}<span></span>${this.undo()}</footer>`}
 async play(sig){const nap=ms=>new Promise(r=>setTimeout(r,ms));
  for(const st of this.o.play.split(';').map(x=>x.trim().split(' '))){if(sig.aborted)return;if(st[0]=='wait'){await nap(+st[1]);continue}
   const [d,i,v]=st,b=[...this.el.querySelectorAll(`[data-do=${d}]`)].find(b=>(i==null||b.dataset.i==i)&&(v==null||b.dataset.v==v));
   b?.classList.add('press');await nap(260);if(sig.aborted){b?.classList.remove('press');return}this.act(d,i,v)}}
}
function play(session,_,sig){session.reset();session.views.forEach(v=>v.play(sig))}
window.Repair={Session,Stage,play};
window.EXPERIMENTS.splice(1,0,{id:'repair',kit:'Repair',group:'Repairing',q:'A document comes back and its citations are only text. How should Ibis repair it?',
 say:'This happens when a file goes from Word to Google Docs and back, or through a colleague’s hands. The words stay, but nothing updates them any more. Ibis can’t repair this yet.',
 options:[{name:'One after another',set:{way:'one',play:'wait 2000; yes; wait 1500; yes; wait 1500; yes; wait 1500; yes; wait 1900; choose 4 0; wait 1300; yes; wait 1700; leave'},but:'You see each one in its sentence, but a long thesis means a hundred presses.'},
  {name:'All in one list',set:{way:'all',play:'wait 2600; go; wait 2400; choose 4 0; wait 1500; go'},but:'You say yes to several at once, so a wrong match is easier to miss.'}],
 pick:1,why:'one press repairs all the sure ones, and your time goes to the doubtful ones.'});
}
