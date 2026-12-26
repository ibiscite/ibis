{
const {PAPERS:P,ICONS:I,esc}=Finder;
const papers=[P[0],P[3],P[1]], hints=['channels','mud','ice'];
const claims=['Small channels moved most after storms','One storm left a decade’s worth of mud','Under ice the current turned early'];
const by=p=>p.a+' '+p.y;
const button=(act,label,style='',extra='')=>`<button type="button" data-act="${act}" class="${style}" ${extra}>${label}</button>`;
const primary=(act,label)=>button(act,label,'go','data-focus');
const free=/\(ref\)|\[citation needed\]/ig, clue=/\?\?\s*([\p{L}\p{N}]+)/gu;
const prose=['Small channels moved most','One storm left more mud than ten quiet years','Under ice the current turned early'];
const tail=`<p>At low tide we walked the length of the bank. The stakes we had driven into the mud in March were still there, but the water now passed on the other side of them.</p>
<p>From the road the marsh looked much as it had in spring. Only the fishermen knew how far the channel had moved. They took us out in a small boat to show us the new passage.</p>
<p>We returned every month and marked the waterline at six stations. By winter the reeds had closed over the old course. Even at low water it was hard to see where the boats had been.</p>
<p>The following account draws on those visits and on the older surveys kept at the harbour.</p>`;
const raw=['(REF)','[citation needed]','(REF)'];

class Session extends Finder.Session{
 reset(){
  const fill=this.id=='hole-fill';
  super.reset({open:fill,q:fill?'channels':'',at:0,body:'',written:[],extra:[],filled:[],choose:false,
   check:false,linked:[],ticks:[true,true,false],history:[],join:null,lines:[...claims],
   count:this.id=='holes'?0:3,typing:null,progress:1,paused:false,key:false,pressed:false})
 }
 next(){return Array.from({length:this.count},(_,i)=>i).find(i=>!this.filled[i])}
 start(i,choose=false){this.set({at:i,open:true,choose,paused:false,key:false,q:hints[i]||this.extra[i-3]?.hint||''})}
 cite(){
  if(!this.list1)return;
  this.filled[this.at]=this.text();
  const i=this.next();
  if(i==null)this.set({open:false,paused:false,q:''});else this.start(i,this.id=='hole-fill')
 }
 pending(){return papers.map((_,i)=>i).filter(i=>!this.linked[i])}
 make(ids){
  this.history.push(this.linked.slice());
  for(const i of ids)this.linked[i]=true;
  this.justLinked=ids;
  this.set({at:this.pending()[0]??0});
  this.justLinked=null
 }
 mark(v){
  const m=[...this.body.matchAll(v===0?free:clue)].at(-1);
  if(v!==2&&!m)return false;
  const end=v===2?this.body.length:m.index;
  this.extra.push({before:this.body.slice(0,end),hint:v===1?m[1]:'',raw:v===0?m[0]:'(REF)'});
  this.set({count:3+this.extra.length,body:v===2?'':this.body.slice(end+m[0].length),key:v===2});return true
 }
 act(a,v){
  const [op,num]=a.split(':'),i=+num;
  switch(op){
   case 'find':this.start(i);break;
   case 'close':this.set({open:false,paused:false,key:false});break;
   case 'row':this.set({sel:i});break;
   case 'clear':this.set({q:''});break;
   case 'cite':this.cite();break;
   case 'check':this.set({check:true,pressed:false,at:this.pending()[0]??0});break;
   case 'yes':this.make([this.at]);break;
   case 'skip':{const at=this.pending().find(k=>k>this.at);this.set({at:at??0,check:at!=null});break}
   case 'dismiss':this.set({check:false});break;
   case 'tick':this.ticks[i]=!this.ticks[i];this.draw();break;
   case 'apply':this.make(this.pending().filter(k=>this.ticks[k]));break;
   case 'undo':this.linked=this.history.pop();this.set({at:this.pending()[0]??0});break;
   case 'join':this.set({join:true,pressed:false});break;
   case 'apart':this.set({join:false});break;
   case 'pair':this.set({at:i});break
  }
 }
}
class Stage{
 constructor(el,s,{id,v}){
  this.el=el;this.s=s;this.v=v;s.id=id;s.views.push(this);
  el.classList.add('fk','writing',id=='pairs'?'comparison':'desk');
  el.onpointerdown=el.onfocusin=()=>s.onTouch();
  el.onclick=e=>{
   const b=e.target.closest('[data-act]');
   if(!b){if(e.target.closest('.page')&&!e.target.isContentEditable)el.querySelector('[contenteditable]')?.focus();return}
   s.onTouch();s.act(b.dataset.act,v);
   if(!b.dataset.act.startsWith('tick:'))this.focus()
  };
  el.oninput=e=>{
   s.onTouch();const t=e.target;this.editing=t;
   if(t.type=='search')s.set({q:t.value});
   else if(t.dataset.line!=null){s.lines[+t.dataset.line]=t.value;s.set({at:+t.dataset.line})}
   else s.set({body:t.innerText,key:false});
   this.editing=null
  };
  el.onkeydown=e=>{
   const t=e.target,k=e.key;
   if(!t.matches('textarea,input,[contenteditable]'))return;
   e.stopPropagation();if(e.isComposing)return;
   s.onTouch();
   if(t.type=='search'){
    if(k=='ArrowDown'||k=='ArrowUp'){e.preventDefault();s.move(k=='ArrowDown'?1:-1);return}
    if(k=='Enter'||k=='Escape'){e.preventDefault();s.act(k=='Enter'?'cite':'close',v);this.focus()}
   }else if(t.isContentEditable&&k=='Enter'&&!e.shiftKey){
    e.preventDefault();
    if(id=='hole-mark'&&s.mark(v))this.focus();
    else if(id=='holes'&&s.count<3){
     const i=s.count;
     s.written[i]=((s.typing??prose[i])+' '+s.body).trim()||prose[i];
     s.set({count:i+1,paused:true,at:s.next()??i,q:'',typing:'',body:''});this.focus()
    }else if(s.next()!=null){s.start(s.next());this.focus()}
   }
  };
  new ResizeObserver(()=>this.place()).observe(el)
 }
 focus(){const el=this.el;(el.querySelector('.pk input[type=search],.jump')||el.querySelector('[data-focus]')||el.querySelector('button'))?.focus({preventScroll:true})}
 place(){
  const el=this.el,pk=el.querySelector('.pk');if(!pk||!el.clientWidth)return;
  const page=el.querySelector('.page'),anchor=page.querySelector('.anchor');
  page.style.top='18px';
  const bottom=(anchor||page.querySelector('p')).getBoundingClientRect().bottom-el.getBoundingClientRect().top+(anchor&&this.s.id=='hole-fill'?2:10);
  if(!anchor&&pk.classList.contains('note'))page.querySelector('p').style.marginBottom=pk.offsetHeight+22+'px';
  const y=Math.min(bottom,el.clientHeight-pk.offsetHeight-18);
  page.style.top=18+y-bottom+'px';pk.style.top=y+'px'
 }
 picker(){
  const s=this.s,from=Math.max(0,s.sel-1);
  const rows=s.list.slice(from,from+2).map((p,j)=>{
   const k=from+j;
   return button('row:'+k,`${I.doc}<span class="tx"><b>${esc(p.t)}</b><small>${esc(p.f+' '+by(p))}</small></span>`,'r'+(k==s.sel?' on strong':''),'tabindex="-1"')
  }).join('');
  return `<div class="pk"><div class="main">${this.list()}<div class="find">${I.bird}<div class="box"><input data-focus type="search" aria-label="Search references" placeholder="Search references" value="${esc(s.q)}"></div>${s.q?button('clear','×','x','aria-label="Clear search"'):''}</div>
   <div class="head">${s.head} <span>${s.list.length}</span></div><div class="rows">${rows||'<p>No matches. Try another word.</p>'}</div>
   ${rows?`<div class="cite">${I.q}<span class="t">${esc(s.text())}</span></div>`:''}
   <div class="foot">${button('close','Close','chip')}<span class="sp"></span>${rows?button('cite','Paste into Word <kbd>↩</kbd>','go'):''}</div></div></div>`
 }
 list(){
  const s=this.s;if(!this.v||s.id!='hole-fill')return '';
  if(s.choose&&s.open)return `<div class="choices">${prose.map((t,i)=>s.filled[i]?'':button('find:'+i,esc(t),'jump')).join('')}</div>`;
  return `<div class="marks">${hints.map((h,i)=>s.filled[i]?'':button('find:'+i,esc(h),'jump '+(s.at==i&&!s.choose?'chosen':''))).join('')}</div>`
 }
 draft(){
  const s=this.s,v=this.v,mark=s.id=='hole-mark',stop=v&&s.paused,choose=v&&s.choose&&s.open;
  const open=stop||s.open,mode=mark?v:0;
  const slot=i=>{
   const x=s.extra[i-3],label=mode==1?'??'+(x?.hint||hints[i]):x?.raw||raw[i];
   if(s.filled[i])return `<span class="landed">${esc(s.filled[i])}</span>`;
   if(v&&s.id=='holes'&&open&&i==s.at)return '<span class="caret anchor"></span>';
   const n=i==s.count-1?s.progress:1;
   return button('find:'+i,mode==2?'':esc(label.slice(0,Math.ceil(n*label.length))),'slot m'+mode+(open&&s.at==i?' anchor':''),`aria-label="Find source ${i+1}"`)
  };
  const lines=prose.map((t,i)=>{
   if(stop&&i>s.at)return '';
   if(v&&s.id=='holes'&&s.open&&i>s.at)return '';
   if(s.id=='holes'&&!stop&&i>=s.count)return i==s.count?esc(s.typing??t):'';
   const press=mode==2&&s.key&&i==s.count-1?'<kbd>↩</kbd>':'';
   return esc(s.written[i]??t)+(i<s.count?' <span class="keep">'+slot(i)+'.'+press+'</span>':'.')
  }).filter(Boolean).join(' ');
  const more=s.extra.map((x,j)=>esc(x.before)+' '+slot(j+3)).join('');
  const editor=open?(stop?'':esc(s.body)):`<span data-focus role="textbox" aria-label="Continue writing" contenteditable="plaintext-only">${esc(s.body)}</span>`;
  const key=s.key&&!stop&&!mark&&s.count==3&&s.progress>=.9?'<kbd>↩</kbd>':'';
  const win=choose?`<div class="pk note"><div class="main"><div class="find">${I.bird}Choose a mark</div>${this.list()}</div></div>`:open?this.picker():'';
  return this.paper(lines+' '+more+editor+key,win)
 }
 paper(text,win){
  return `<div class="page"><h4>How a shoreline remembers</h4><p>Salt marshes keep a record of every storm. We traced the new channels as the water fell. ${text}</p>${tail}</div>${win}`
 }
 returned(){
  const s=this.s,v=this.v,typed=s.id=='repair-typed',double=s.id=='doubled',joined=double&&(s.join??!!(v&&s.check));
  const lines=double?[prose[0],'Each channel had been cut twice',prose[2]]:prose;
  const doc=lines.map((t,i)=>{
   const p=double&&i<2?papers[0]:papers[i],suffix=double&&!joined&&i<2?'ab'[i]:'';
   const label='('+esc(by(p))+suffix+')',live=double||s.linked[i]||(typed&&i>0);
   const cite=live?`<span class="landed ${joined&&i<2?'changed':s.justLinked?.includes(i)?'glow':''}">${label}</span>`:typed&&i==0&&(!v||s.check)?button('check',label,'hint'):`<span class="plain">${label}</span>`;
   return esc(t)+' <span class="keep">'+cite+'.</span>'
  }).join(' ');
  let title='Chapter 3',body='',actions=primary('check','Check citations');
  if(s.check){
   const left=s.pending();
   if(double){
    title=joined?'Joined both copies of Calder 2020':'These are the same paper';
    body=joined?'':`<b>${esc(P[0].t)}</b><p>Calder 2020a · Your library</p><p>Calder 2020b · Jo’s library</p>`;
    actions=joined?button('apart','Undo','chip','data-focus'):primary('join','Join citations')
   }else if(typed?s.linked[0]:!left.length){
    title=typed?'Calder 2020 is live':'All citations are live';actions=''
   }else if(typed||!v){
    const i=typed?0:s.at,p=papers[i];
    title=typed?'Typed by hand':'Make this citation live?';
    body=`<b>${esc(by(p))}</b><p>${esc(p.t)}</p>${i==2?'Two possible papers':''}`;
    actions=button(typed?'dismiss':'skip',typed?'Leave as text':'Skip','chip')+primary('yes','Make live')
   }else{
    title=left.length==1?'Two citations are live':'Make citations live';
    body=left.map(i=>`<label><input type="checkbox" data-act="tick:${i}" ${s.ticks[i]?'checked':''}><span>${esc(by(papers[i]))} · ${esc(papers[i].t)}${i==2?'<small>Two possible papers</small>':''}</span></label>`).join('');
    actions=button('apply','Make live','go',left.some(i=>s.ticks[i])?'data-focus':'disabled')
   }
  }
  if(s.history.length)actions=button('undo','Undo','chip')+actions;
  return this.paper(doc,`<div class="pk note ${s.pressed?'pressed':''}"><div class="main"><div class="find">${I.bird}${title}</div>${body?'<div class="detail">'+body+'</div>':''}<div class="foot">${actions}</div></div></div>`)
 }
 pairs(){
  const s=this.s;
  return `<header>Chapter 3 · Sources <span>${s.at+1} of 3</span></header><article class="pairs ${this.v?'large':''}">
   <div class="pair labels"><b>Your words</b><b>In the paper</b></div>
   ${papers.map((p,i)=>this.v&&i!=s.at?'':`<div class="pair ${i==s.at?'active':''}"><textarea rows="1" aria-label="Your sentence ${i+1}" data-line="${i}" ${s.at==i?'data-focus':''}>${esc(s.lines[i])}</textarea><div>${esc(p.s)}<small>${esc(by(p))}, p. ${p.p}</small></div></div>`).join('')}</article>
   <footer>${button('pair:'+((s.at+2)%3),'Previous','chip')}${button('pair:'+((s.at+1)%3),'Next','chip')}</footer>`
 }
 draw(){
  const el=this.el,s=this.s,old=document.activeElement;
  const html=s.id=='pairs'?this.pairs():s.id.startsWith('hole')?this.draft():this.returned();
  if(this.last==html)return;this.last=html;
  if(this.editing){
   if(this.editing.type=='search'){
    const node=document.createElement('div');node.innerHTML=html;
    const box=el.querySelector('.main'),next=node.querySelector('.main');
    box.querySelectorAll(':scope > :not(.find),.x').forEach(n=>n.remove());
    const clear=next.querySelector('.x');if(clear)box.querySelector('.find').append(clear);
    box.append(...next.querySelectorAll(':scope > :not(.find)'));this.place()
   }else if(s.id=='pairs'){
    el.querySelector('header span').textContent=(s.at+1)+' of 3';
    el.querySelectorAll('[data-line]').forEach(t=>t.parentElement.classList.toggle('active',t==this.editing));
    el.querySelector('footer').innerHTML=this.pairs().split('<footer>')[1].split('</footer>')[0]
   }else el.querySelector('kbd')?.remove();
   return
  }
  const had=el.contains(old);
  el.innerHTML=html;this.place();
  if(had){
   const match=[...el.querySelectorAll('[data-act]')].find(t=>t.dataset.act==old.dataset.act);
   if(match)match.focus({preventScroll:true});else this.focus()
  }
 }
}
function step(s,a,n=1){
 switch(a){
  case 'wait':break;
  case 'write':s.set({key:false,typing:prose[s.count].slice(0,Math.ceil(n*prose[s.count].length))});break;
  case 'one':case 'two':case 'three':{
   const count=['one','two','three'].indexOf(a)+1,paused=s.id=='holes';
   s.set({count,progress:n,typing:'',key:true,paused,...(paused&&count==2?{q:'channels'}:{})});break
  }
  case 'release':s.set({key:false});break;
  case 'first':s.start(0);break;
  case 'press':s.set({pressed:true});break;
  case 'second':s.set({at:1});break;
  case 'third':s.set({at:2});break;
  default:s.act(a,0)
 }
}
async function play(s,scene,sig){
 s.reset();if(s.id=='hole-mark')s.set({count:0});
 for(const cmd of scene.split(' ')){
  const [a,ms]=cmd.split('/'),frames=a=='write'?prose[s.count].length:['one','two','three'].includes(a)?18:1;
  for(let i=1;i<=frames;i++){
   if(sig.aborted)return;
   step(s,a,i/frames);await new Promise(r=>setTimeout(r,(+ms||1100)/frames))
  }
 }
}
function calm(s,e){s.reset();for(const a of e.still.split(' '))step(s,a)}
window.Writing={Session,Stage,play,calm};
window.EXPERIMENTS.push(...[
{id:'holes',q:'You write fast and don\'t remember the source. What then?',say:'Press Return where a source belongs.',
 play:'write/1000 one/950 write two/1000 write three/950 wait/950 first cite cite cite',still:'three',
 options:[{name:'Leave a mark',but:'You have to come back and fill the marks.'},{name:'Open Ibis now',but:'The next sentence has to wait.'}],
 pick:0,why:'you can finish the thought while it is fresh.'},
{id:'hole-mark',q:'How do you mark a missing source?',say:'Type (REF) or ??ice and press Return. In C, just press Return.',
 play:'wait one release two release three release',still:'three',
 options:[{name:'Your usual words',but:'Ibis may miss a mark you spell differently.'},{name:'?? and a clue',but:'You have to remember the two question marks.'},{name:'A key leaves a gap',but:'A blank gives you no clue about the paper.'}],
 pick:0,why:'you can keep typing the way you do now.'},
{id:'hole-fill',q:'After you fill a mark, how do you move on?',say:'Three marks, three papers. Return puts Calder in the first gap.',
 play:'wait/1700 cite wait find:1 cite wait find:2 cite',still:'cite',
 options:[{name:'Jump to the next',but:'You have to stop Ibis to go out of order.'},{name:'Choose from a list',but:'Each move takes a press and the list takes room.'}],
 pick:0,why:'one press keeps you moving through the draft.'},
{id:'repair-typed',q:'When should Ibis point out a citation typed by hand?',say:'Jo typed (Calder 2020) into the draft.',
 play:'wait/1800 press check wait yes wait',still:'wait',
 options:[{name:'Underline it now',but:'Ordinary names and dates may get a line too.'},{name:'Wait for a check',but:'You might send the file with plain text still in it.'}],
 pick:1,why:'you decide when to look for mistakes.'},
{id:'doubled',q:'Two copies of one paper. Should Ibis join them?',say:'Jo and you cited Calder from different libraries.',
 play:'wait check wait press join wait',still:'check',
 options:[{name:'Ask first',but:'Even an obvious match takes a press.'},{name:'Join and offer Undo',but:'You have to notice a mistake to undo it.'}],
 pick:0,why:'two editions can look almost alike.'},
{id:'pairs',q:'How much of the chapter do you want to check at once?',say:'Compare your words with the sentences you cited.',
 play:'wait second wait third wait',still:'second',
 options:[{name:'All pairs together',but:'Long passages push the next pair down.'},{name:'One pair in large type',but:'You lose sight of the neighbouring sentences.'}],
 pick:1,why:'a small difference in wording is easier to catch.'}
].map(e=>({...e,kit:'Writing',group:'Writing and repairing',base:{id:e.id},options:e.options.map((o,v)=>({...o,set:{v}}))})));
}
