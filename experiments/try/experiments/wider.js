/* Searching wider (thread "Explore wider search in Ibis"): online answers, time, journals, other kinds of sources, a reader's list.
   Scenes for the People stage: {start, act, html}. Invented papers only. */
{
const esc=s=>String(s).replace(/[&<>"]/g,c=>'&#'+c.charCodeAt(0)+';');
const btn=(d,t,main,i)=>`<button class="${main?'b1 main1':'b2'}" data-do="${d}" ${i==null?'':`data-i="${i}"`}>${t}</button>`;
const field=(t,chip='')=>`<div class="sf">${chip?`<span class="chip">${chip}</span>`:''}<span>${esc(t)}</span><span class="caret"></span></div>`;
const row=(b,small,tag='',cls='',d,i)=>{const on=cls=='on'?' on':'';const x=`<span class="wo"><b>${esc(b)}</b><small>${esc(small)}</small></span>${tag?`<span class="tg ${tag[1]}">${tag[0]}</span>`:''}`;
 return d?`<button class="ro${on}" data-do="${d}" data-i="${i}">${x}</button>`:`<div class="ro${on}">${x}</div>`};
const hd=t=>`<p class="hd">${t}</p>`;
const panel=(f,body,foot='')=>`<section class="pn wdp">${f}<div class="bd">${body}</div>${foot?`<footer>${foot}</footer>`:''}</section>`;
const HAVE=['Yours','have'],T=t=>[t,''];
const cited=(s,t)=>`<section class="pn wdp"><div class="bd"><p class="say">${t}</p><p class="say"><span class="c live">${s}</span></p></div><footer>${btn('back','Back to the search')}</footer></section>`;
const FOUND=[
 ['Harbour lamps and the birds of Reed Bank','Vale, Moss · 2019 · Shoreline Studies · cited 412 times'],
 ['Lamps, harbours and birds: a review','Fen · 2022 · Coastal Field Notes · cited 96 times'],
 ['Do harbour lamps move birds?','Calder, Wren · 2016 · Shoreline Studies · cited 88 times'],
 ['Birds under lamp light','Sedge · 2011 · book · cited 61 times'],
 ['Lamp hours in small harbours','Brae · 2020 · thesis · cited 4 times']];
const wrong=(s,way)=>{};
const JR=[['Storm marks in reed beds','Marsh · December 2026'],['Tides after the new wall','Dale · December 2026'],['Tidal pools at dusk','Fen · November 2026',1]];
const LIST=[
 ['Vale 2019, Harbour lamps and the birds','Shoreline Studies 12','Found',''],
 ['Fen 2021, Winter currents','The list says 2021. It came out in 2020.','Differs','off'],
 ['Calder 2016, Do harbour lamps move birds?','Shoreline Studies 9','Found',''],
 ['Moss 2023, Tides and lamps: a new theory','No record in the four places Ibis looked','Not found','no'],
 ['Sedge 2011, Birds under lamp light','Book. A free copy can be read online','Found','']];
const OTHER={
 all:[['Harbour lamps and the birds of Reed Bank','Vale, Moss · 2019 · Shoreline Studies','Paper'],['The Harbour Lamp Act','1887, amended 1931','Law'],['Reed Bank Harbour v. Dale','1954 · Coastal Court','Court decision'],['The lamp keeper’s book','Aster · 1902 · 3rd edition','Book'],['Lamp hours, 1900 to 1950','Harbour Office · version 2','Data set']],
 Books:[['The lamp keeper’s book','Aster · 1902 · 3rd edition','Book'],['Harbours and their lamps','Wren · 1978','Book'],['Birds under lamp light','Sedge · 2011','Book']],
 Law:[['The Harbour Lamp Act','1887, amended 1931','Law'],['Reed Bank Harbour v. Dale','1954 · Coastal Court','Court decision'],['Order on harbour lights','2008 · Coast Office','Regulation']],
 Data:[['Lamp hours, 1900 to 1950','Harbour Office · version 2','Data set'],['lampcount','moss/lampcount · version 1.4','Software']]};
const Y=[['1980s',2],['1990s',4],['2000s',7],['2010s',12],['2020s',9]];
const S=window.People.scenes;
S['online-many']={start:{on:false,at:0,done:null},
 act(s,d,i){if(d=='go')s.on=true;else if(d=='not')s.at=(s.at+1)%3;else if(d=='cite')s.done=i==null?[1,2,0][s.at]:+i;else if(d=='back')s.done=null;else return false;return true},
 html(s,way){if(s.done!=null)return cited(['(Vale & Moss, 2019)','(Fen, 2022)','(Calder & Wren, 2016)','(Sedge, 2011)','(Brae, 2020)'][s.done],'Saved to your list and cited.');
  const f=field('vale lamps birds');
  if(!s.on)return panel(f,`<p class="say">Nothing in your library matches.</p>`,btn('go','Look online',1)+`<p class="sent">Sends “vale lamps birds” to OpenAlex.</p>`);
  if(way=='one'){const r=FOUND[[1,2,0][s.at]];return panel(f,hd('Best match online')+row(r[0],r[1],'','on')+`<p class="say">Is this the paper you mean?</p>`,btn('cite','Save and cite',1)+btn('not','Not this one'))}
  return panel(f,hd('Online')+FOUND.map((r,i)=>row(r[0],r[1],'',i==0?'on':'','cite',i)).join(''))}};
S['when-online']={start:{n:0,done:false},
 act(s,d){if(d=='type')s.n=Math.min(3,s.n+1);else if(d=='go')s.n=4;else return false;return true},
 html(s,way){const q=['lamp','lamps','lamps har','lamps harbour birds','lamps harbour birds'][s.n],f=field(q),mine=s.n<3;
  const online=s.n==4||way=='self'&&s.n==3;
  return panel(f,mine?hd('Yours')+row('Lamps along the shore','Vale · 2022 · Shoreline Studies',HAVE,'on')+(s.n<2?row('Gulls and lamps','Reed · 2023 · Shoreline Studies',HAVE):'')
   :online?hd('Online')+FOUND.slice(0,4).map((r,i)=>row(r[0],r[1],'',i?'':'on')).join(''):`<p class="say">Nothing of yours matches.</p>`,
   mine?btn('type','Type on')+'<p class="sent">Nothing has left your computer.</p>':online?`<p class="sent">“${q}” was sent to OpenAlex${way=='self'?', because nothing of yours matched':''}.</p>`:btn('go','Look online',1)+'<p class="sent">Nothing has left your computer.</p>')}};
S['time']={start:{t:0,from:0},
 act(s,d,i){if(d=='type')s.t=Math.min(2,s.t+1);else if(d=='from')s.from=s.from==+i?0:+i;else return false;return true},
 html(s,way){const all=[['Tidal exchange in sheltered bays','Wren · 1988',0],['The shape of tidal channels','Calder · 2020',4],['Sediment in tidal creeks','Dale · 1997',1],['A century of tidal records','Aster · 2025',4],['Tidal flats at low light','Fen · 2021',4]];
  const on=way=='words'?(s.t==2?4:0):s.from,list=all.filter(r=>r[2]>=on),rest=Y.slice(on).reduce((n,y)=>n+y[1],0)-list.length;
  const f=way=='words'?field(['tidal','tidal since','tidal'][s.t],s.t==2?'Since 2020':''):field('tidal',s.from?'Since '+Y[s.from][0].slice(0,4):'');
  return panel(f,(way=='bars'?`<div class="bars">${Y.map((y,i)=>`<button data-do="from" data-i="${i}" class="${i>=s.from?'in':''}" aria-label="Since the ${y[0]}, ${y[1]} papers"><i style="height:${y[1]*4.6}px"></i>${y[0]}</button>`).join('')}</div>`:'')+hd('Yours')+list.map((r,i)=>row(r[0],r[1],'',i?'':'on')).join('')+hd(`and ${rest} more`),
   way=='words'&&s.t<2?btn('type',s.t?'Type “2020”':'Type “since”'):'')}};
S['journal-row']={start:{open:false},
 act(s,d){if(d=='open')s.open=true;else if(d=='back')s.open=false;else return false;return true},
 html(s,way){const f=field('shoreline');
  const mine=[['Lamps along the shore','Vale · 2022 · Shoreline Studies'],['The changing shoreline of Reed Bank','Brae · 2021 · Coastal Field Notes'],['Tidal flats at low light','Fen · 2020 · Shoreline Studies'],['Sediment in tidal creeks','Dale · 2015 · Shoreline Studies']];
  if(way=='papers')return panel(f,hd('Yours')+mine.map((r,i)=>row(r[0],r[1],'',i?'':'on')).join(''));
  if(!s.open)return panel(f,hd('Journal')+row('Shoreline Studies','14 of your papers · see what’s new',T('Journal'),'on','open',0)+hd('Yours')+mine.slice(0,3).map(r=>row(r[0],r[1])).join(''));
  return panel(field('','Shoreline Studies'),hd('New this month')+JR.map(r=>row(r[0],r[1],r[2]?HAVE:'')).join('')+hd('Yours, 14')+row(mine[0][0],'Vale · 2022')+row(mine[2][0],'Fen · 2020'),btn('back','Back')+'<p class="sent">Only the journal’s name was sent.</p>')}};
S['kinds']={start:{k:null,on:false},
 act(s,d,i){if(d=='go')s.on=true;else if(d=='kind'){s.k=i;s.on=true}else if(d=='all'){s.k=null;s.on=false}else return false;return true},
 html(s,way){const f=field('harbour lamp',way=='pick'&&s.k?s.k:'');const chips=`<div class="pick2">${['Books','Law','Data'].map(k=>btn('kind',k,0,k)).join('')}</div>`;
  if(!s.on)return panel(f,`<p class="say">Nothing in your library matches.</p>`+(way=='pick'?`<p class="say">What are you looking for?</p>`+chips:''),way=='pick'?'<p class="sent">Each one asks only the places for it.</p>':btn('go','Look everywhere',1)+'<p class="sent">Asks five services at once.</p>');
  const L=way=='pick'?OTHER[s.k]:OTHER.all;return panel(f,hd('Online')+L.map((r,i)=>row(r[0],r[1],T(r[2]),i?'':'on')).join(''),(way=='pick'?btn('all','Another kind'):'')+`<p class="sent">${way=='pick'?{Books:'Asked Open Library.',Law:'Asked CourtListener and the Federal Register.',Data:'Asked DataCite and GitHub.'}[s.k]:'Asked OpenAlex, Open Library, CourtListener, the Federal Register and DataCite.'}</p>`)}};
S['reader-list']={start:{at:0,copied:false,all:false},
 act(s,d){if(d=='check')s.all=true;else if(d=='step')s.at=Math.min(4,s.at+1);else if(d=='copy')s.copied=true;else return false;return true},
 html(s,way){const head=`<div class="sf"><b>Five references from an e-mail</b></div>`,r=LIST[s.at];
  if(!s.all)return panel(head,LIST.map(r=>row(r[0],'')).join(''),btn('check','Check them',1)+'<p class="sent">Sends titles, authors and years.</p>');
  if(way=='one')return panel(head,hd(`${s.at+1} of 5`)+row(r[0],r[1],[r[2],r[3]||'have'],'on'),(s.at<4?btn('step','Next',1):btn('copy',s.copied?'Copied':'Copy the answer',1)));
  return panel(head,LIST.map(r=>row(r[0],r[1],[r[2],r[3]||'have'])).join(''),btn('copy',s.copied?'Copied':'Copy the answer',1)+'<p class="sent">“Not found” is not proof that it doesn’t exist.</p>')}};
const Base=window.People.Stage;
window.Wider={...window.People,Stage:class extends Base{constructor(el,s,o){super(el,s,o);el.classList.add('wd')}}};
const make=(id,q,say,options,pick,why)=>({id,kit:'Wider',group:'Searching wider',q,say,options:options.map(([name,way,play,but])=>({name,but,set:{scene:id,way,play}})),pick,why});
window.EXPERIMENTS.push(
make('online-many','Ibis looked online. One answer, or a few?','You remember a name and two words. The paper isn’t in your library.',
 [['The best one','one','wait 1500; go; wait 1800; not; wait 1200; not; wait 1200','When the first is wrong, you press again and again.'],['Five to choose from','five','wait 1500; go; wait 3500','You have to look before you press.']],1,'in 44 real searches for well-known papers the right one was in the first three 33 times, but first only 28 times.'),
make('when-online','When may your words leave the computer?','Watch the line at the bottom. It always says what was sent.',
 [['Only when I press','press','wait 1000; type; wait 700; type; wait 700; type; wait 1500; go; wait 2500','One more press.'],['By itself, when nothing of mine matches','self','wait 1000; type; wait 700; type; wait 700; type; wait 3500','A half-typed or private word can be sent without you meaning to.']],0,'you always know what leaves, and when.'),
make('time','How would you ask for recent or old papers?','You only want the newer ones on tides.',
 [['Type it','words','wait 1200; type; wait 900; type; wait 3000','You have to know that you can.'],['Press on the years','bars','wait 1500; from 3; wait 1600; from 4; wait 2600','It takes the room of two papers.']],0,'your hands stay on the keyboard: “last 5 years”, “since 2015”, “before 1950”.'),
make('journal-row','You type the name of a journal. What should come up?','The same would work for a person: type a name, see their papers.',
 [['Papers only','papers','wait 4000','You can’t see what the journal has published since.'],['The journal itself, then papers','journal','wait 1800; open; wait 3600; back','One paper fewer fits below.']],1,'you can see what is new there in one press.'),
make('kinds','Books, laws, data sets: how should Ibis look for them?','For librarians, lawyers, journalists and anyone who cites more than papers.',
 [['Everywhere at once','all','wait 1600; go; wait 4000','Your words go to five services, and the slowest holds up the list.'],['Say what you look for','pick','wait 1600; kind Law; wait 2600; all; wait 1000; kind Books; wait 2400','One press more, or a word such as “book” in the search.']],1,'the list stays short, and fewer places see your words.'),
make('reader-list','Someone sends you five references. Do they exist?','Librarians get such lists more and more, some invented by an AI.',
 [['All on one page','list','wait 1500; check; wait 3400; copy','Less room for each one.'],['One after another','one','wait 1500; check; wait 1300; step; wait 1300; step; wait 1100; step; wait 1500; step','You don’t see at once how many are wrong.']],0,'the two that need you stand out, and you can send the answer back.'));
}
