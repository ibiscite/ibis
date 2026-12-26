/* Which experiments come first. About seven wait at a time; the page shows the next ones when these are answered. */
{
const FIRST=['none2','clues','two-lines','holes','words','many','pairs'],
NEXT=[
 ['outside','online-many','when-online','order','printed','hole-mark','around'],
 ['icons','doubled','hole-fill','editions','missing','formats','undo'],
 ['marker','repair-typed','time','journal-row','kinds','reader-list','appear'],
 ['look-open','heading','glass','journal','kind']
];
const all=window.EXPERIMENTS,by=id=>all.find(e=>e.id==id),named=[...FIRST,...NEXT.flat()];
NEXT.forEach((ids,i)=>ids.forEach(id=>by(id).batch=i+1));
window.EXPERIMENTS=[...named.map(by),...all.filter(e=>!named.includes(e.id))];
}
