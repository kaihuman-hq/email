import { chromium } from 'playwright';
const base='http://127.0.0.1:8097';
const b=await chromium.launch(); const p=await (await b.newContext({viewport:{width:1440,height:960}})).newPage();
const owner=new Set(['9900','9901','9902','9903','9904','9905','9906','9907','9908','9909','9910','9911','9912','9913','183','184','185']);
const na=async()=>{const h=await (await fetch(base+'/containers/needs-answer?limit=500',{headers:{'HX-Request':'true'}})).text(); return [...h.matchAll(/id="t-(\d+)"/g)].map(m=>m[1]);};
const before=await na(); console.log('needs-answer', before.length, 'owner notices there', before.filter(x=>owner.has(x)).length);
await p.goto(base+'/#needs-answer'); await p.waitForSelector('[data-island=keys][data-mounted]',{state:'attached'}); await p.waitForTimeout(800);
let keys=0; await p.keyboard.press('g'); await p.keyboard.press('q'); keys+=2;
await p.waitForSelector('#sweep-batches > li.cursor',{timeout:8000}); await p.waitForTimeout(400);
let ownerDone=0;
for(let i=0;i<40;i++){ const t=await p.$eval('#sweep-batches > li.cursor',l=>l.dataset.batch).catch(()=>null); if(!t)break;
 const r=p.waitForResponse(x=>x.url().endsWith('/sweep/act'),{timeout:6000}); await p.keyboard.press('Enter'); keys++; await r.catch(()=>{}); await p.waitForTimeout(350);
 const now=await na(); const left=now.filter(x=>owner.has(x)).length; const notices=await p.$$eval('#sweep-batches > li.sweep-batch:not(.leaving)',ls=>ls.filter(l=>/^(notice|expired|superseded|proposed)/.test(l.dataset.batch)).length);
 console.log(keys, t, 'owner left', left, 'notice batches left', notices);
 if(!ownerDone && left===0) ownerDone=keys; if(notices===0) {console.log('ALL notice batches gone at', keys); break;}
}
console.log('owner notices out of Needs answer at', ownerDone, 'keys; Needs answer now', (await na()).length);
await b.close();
