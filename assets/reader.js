import * as pdf from "/pdf.min.mjs";
pdf.GlobalWorkerOptions.workerSrc="/pdf.worker.min.mjs";
const $=id=>document.getElementById(id);
const {key,occurrence,title}=await (await fetch("/selection")).json();
const {targets,lines}=await (await fetch("/index.json")).json();
const target=targets[key]?.[occurrence]??targets[key]?.[0]??[1,0,0];
$("label").textContent=title;
if(!target[2]) $("note").textContent="Точная строка не подтверждена. Сверьте название и дома с оригиналом вручную.";
const doc=await pdf.getDocument({data:await (await fetch("/order.pdf")).arrayBuffer(),isEvalSupported:false}).promise;
const view=$("view"), paper=$("paper"), count=doc.numPages;
$("pos").max=count;
$("total").textContent="/ "+count;
$("label").title=title;
const mark=document.createElement("div");
mark.id="mark";
const sheets=Array.from({length:count},(_,i)=>{
 const box=document.createElement("section");
 box.className="sheet";
 box.setAttribute("aria-label","Страница "+(i+1));
 paper.append(box);
 return {box};
});
let width=0, height=0, zoom=1, visible=1, results=[], current=0;
const pageAt=y=>Math.max(1,Math.min(count,1+Math.floor((y-3)/(height+14))));
const middle=()=>view.scrollTop+view.clientHeight/2;

// Keep the full scroll range, but release distant pages at high zoom.
function release(sheet){
 sheet.task?.cancel();
 sheet.task=null;
 sheet.token=null;
 sheet.box.querySelector("canvas")?.remove();
}
async function render(n){
 const sheet=sheets[n-1];
 if(sheet.token)return;
 const token=sheet.token={};
 try{
  const page=await doc.getPage(n);
  if(token!==sheet.token)return;
  const scale=Math.min(2400,width*Math.max(1.7,devicePixelRatio))/page.getViewport({scale:1}).width;
  const viewport=page.getViewport({scale});
  const canvas=document.createElement("canvas");
  canvas.width=Math.ceil(viewport.width);
  canvas.height=Math.ceil(viewport.height);
  sheet.task=page.render({canvasContext:canvas.getContext("2d"),viewport});
  await sheet.task.promise;
  if(token===sheet.token){
   sheet.task=null;
   sheet.box.prepend(canvas);
  }
 }catch(err){
  if(token===sheet.token)$("note").textContent="Не удалось показать страницу "+n+". Откройте скачанный PDF.";
 }
}
function refresh(){
 visible=pageAt(middle());
 if(document.activeElement!==$("pos"))$("pos").value=visible;
 $("prev").disabled=visible===1;
 $("next").disabled=visible===count;
 const first=Math.max(1,pageAt(view.scrollTop)-1);
 const last=Math.min(count,pageAt(view.scrollTop+view.clientHeight)+1);
 for(let n=1;n<=count;n++){
  if(n>=first&&n<=last)render(n);
  else if(sheets[n-1].token)release(sheets[n-1]);
 }
}
function jump(n,fraction){
 const start=10+(n-1)*(height+14);
 view.scrollTop=start+height*fraction-view.clientHeight/2;
 view.scrollLeft=(view.scrollWidth-view.clientWidth)/2;
 refresh();
}
function layout(){
 const fraction=height && height>view.clientHeight && zoom>1
   ? Math.max(0,Math.min(1,(middle()-10-(visible-1)*(height+14))/height))
   : .5;
 const fit=Math.max(100,Math.min(view.clientWidth-20,(view.clientHeight-20)*595/842));
 const next=Math.floor(fit*zoom);
 if(next===width)return;
 width=next;
 height=Math.round(width*842/595);
 for(const sheet of sheets){
  release(sheet);
  sheet.box.style.width=width+"px";
  sheet.box.style.height=height+"px";
 }
 jump(visible,fraction);
}
function show([n,y,h]){
 sheets[n-1].box.append(mark);
 mark.hidden=!h;
 mark.style.top=(y-.24)+"%";
 mark.style.height=(h+.48)+"%";
 jump(n,height <= view.clientHeight ? .5 : h ? (y+h/2)/100 : view.clientHeight/(2*height));
}
function turn(n){
 const page=Math.max(1,Math.min(count,Math.round(n)||1));
 $("pos").value=page;
 jump(page,Math.min(.5,view.clientHeight/(2*height)));
}
$("prev").onclick=()=>turn(visible-1);
$("next").onclick=()=>turn(visible+1);
$("pos").onchange=e=>turn(+e.target.value);
$("pos").onkeydown=e=>{if(e.key==="Enter")e.target.blur()};
$("plus").onclick=()=>{zoom=Math.min(4,zoom*1.25);layout()};
$("minus").onclick=()=>{zoom=Math.max(.65,zoom/1.25);layout()};
$("fit").onclick=()=>{zoom=1;layout();turn(visible)};
view.addEventListener("scroll",refresh,{passive:true});
new ResizeObserver(layout).observe(view);
layout();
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
show(target);
