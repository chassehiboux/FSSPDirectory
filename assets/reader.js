import * as pdf from "/pdf.min.mjs";
pdf.GlobalWorkerOptions.workerSrc="/pdf.worker.min.mjs";
const $=id=>document.getElementById(id);
const {key,occurrence,title}=await (await fetch("/selection")).json();
const {targets,lines}=await (await fetch("/index.json")).json();
const target=targets[key]?.[occurrence]??targets[key]?.[0]??[1,0,0];
$("label").textContent=title;
if(!target[2]) $("note").textContent="Точная строка не подтверждена. Сверьте название и дома с оригиналом вручную.";
const doc=await pdf.getDocument({data:await (await fetch("/order.pdf")).arrayBuffer(),isEvalSupported:false}).promise;
let zoom=1, active=target, serial=0, results=[], current=0;
async function show(where){
 const ticket=++serial;
 active=where;
 const [n,y,h]=where;
 $("pos").value=n;
 const page=await doc.getPage(n);
 const scale=zoom*Math.min(980,window.innerWidth-52)/page.getViewport({scale:1}).width;
 const canvas=document.createElement("canvas");
 const view=page.getViewport({scale:scale*Math.max(1.5,devicePixelRatio)});
 canvas.width=view.width;canvas.height=view.height;
 canvas.style.width=page.getViewport({scale}).width+"px";
 await page.render({canvasContext:canvas.getContext("2d"),viewport:view}).promise;
 if(ticket!==serial)return;
 canvas.id="scan";$("scan").replaceWith(canvas);
 const bar=$("mark");
 bar.hidden=!h;bar.style.top=(y-.24)+"%";bar.style.height=(h+.48)+"%";
 window.scrollTo({top:h?bar.getBoundingClientRect().top+scrollY-innerHeight*.42:0,left:Math.max(0,(canvas.clientWidth-innerWidth)/2)});
}
const turn=n=>show([Math.max(1,Math.min(doc.numPages,Math.round(n)||1)),0,0]);
$("prev").onclick=()=>turn(active[0]-1);
$("next").onclick=()=>turn(active[0]+1);
$("pos").onchange=e=>turn(+e.target.value);
$("plus").onclick=()=>{zoom=Math.min(3,zoom+.2);show(active)};
$("minus").onclick=()=>{zoom=Math.max(.6,zoom-.2);show(active)};
const norm=s=>s.toLowerCase().replaceAll("ё","е").replace(/[^а-яa-z0-9]/g,"");
function move(delta){
 if(!results.length)return;
 current=(current+delta+results.length)%results.length;
 $("matches").textContent=(current+1)+" / "+results.length;
 show(results[current]);
}
$("q").oninput=()=>{
 const q=norm($("q").value);
 results=q?lines.filter(r=>norm(r[3]).includes(q)):[];
 current=0;$("matches").textContent=q?"Нет совпадений":"";
 if(results.length)move(0);else if(!q)show(target);else $("mark").hidden=true;
};
$("original").onclick=()=>{$("q").value="";$("q").oninput()};
$("up").onclick=()=>move(-1);$("down").onclick=()=>move(1);
document.onkeydown=e=>{
 if(e.ctrlKey&&e.code==="KeyF"){e.preventDefault();$("q").select();$("q").focus()}
 if(e.key==="Enter"&&document.activeElement===$("q"))move(e.shiftKey?-1:1);
};
await show(target);
