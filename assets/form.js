(async (address)=>{
 if(location.origin!=="https://fssp.gov.ru"||!/^\/iss\/osp\/?$/.test(location.pathname)||window.top!==window)return;
 const pause=ms=>new Promise(r=>setTimeout(r,ms));
 const norm=s=>s.toLowerCase().replaceAll("ё","е").trim().replace(/\s+/g," ");
 const find=()=>{
   for(let el=document.querySelector(".vs__search");el;el=el.parentElement){
     for(let v=el.__vue__;v;v=v.$parent)if(v.filters?.region&&v.handleSelectChange)return v;
   }
 };
 let form;
 for(let i=0;i<180;i++){
   form=find();
   if(form?.filters.region.options?.length)break;
   await pause(250);
 }
 const notice=document.createElement("aside");
 Object.assign(notice.style,{position:"fixed",bottom:"14px",left:"14px",background:"#142d49",color:"white",font:"14px Segoe UI",zIndex:2147483647,padding:"12px 18px",maxWidth:"75%",borderRadius:"8px",cursor:"pointer"});
 document.body.appendChild(notice);
 notice.onclick=()=>notice.remove();
 const msg=s=>{notice.textContent=s+"   ×"};
 if(!form?.filters.region.options?.length){msg("Не удалось открыть форму ФССП. Проверьте соединение и повторите попытку.");return}
 const codes={"курганская область":"45","тюменская область":"72","свердловская область":"66","оренбургская область":"56","челябинская область":"74","ямало-ненецкий автономный округ":"89","ханты-мансийский автономный округ":"86"};
 const selected=[];
 try{
   document.querySelector(".vs__search").scrollIntoView({block:"center"});
   for(const [name,target] of Object.entries(address)){
     if(!target)continue;
     const filter=form.filters[name];
     msg("Выбираем "+target);
     if(!form.needShowFilter(filter)||form.filters.byDocument.value)throw Error("ФССП не предлагает уточнение");
     let options=filter.options;
     if(name!=="region"){
       const query=target.replace(/^\S+\s+/,"").trim();
       const reply=await form.requestSelectOptions(filter,{search:query});
       if(!Array.isArray(reply?.data))throw Error("Нет ответа ФССП");
       const raw=[...reply.data];
       const total=Number(reply.total??reply.meta?.total??raw.length);
       for(let page=2;raw.length<total;page++){
         if(page>40)throw Error("Слишком много совпадений");
         const more=await form.requestSelectOptions(filter,{search:query,page});
         if(!more?.data?.length)throw Error("Ответ неполный");
         raw.push(...more.data);
       }
       options=[...new Map([...options,...form.normalizeOptions(raw)].map(o=>[o.id,o])).values()];
     }
     const code=name==="region"&&codes[norm(target)];
     const matches=options.filter(o=>code?String(o.id)===code+"00000000000":norm(o.title)===norm(target));
     if(matches.length!==1)throw Error(matches.length?"Несколько одинаковых вариантов":"Точное совпадение не найдено");
     if(selected.some(([f,id])=>f.value?.id!==id))throw Error("Выбор изменён");
     filter.options=options;
     await form.handleSelectChange(matches[0],filter);
     if(filter.value?.id!==matches[0].id)throw Error("Выбор не подтверждён");
     selected.push([filter,filter.value.id]);
   }
   await form.$nextTick();
   document.querySelector(".vs__search").scrollIntoView({block:"center"});
   notice.remove();
 }catch(e){msg((e.message||"Не удалось заполнить форму")+" · Проверьте вручную — "+Object.values(address).filter(Boolean).join(", "))}
})(__ADDRESS__);
