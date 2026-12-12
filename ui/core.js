"use strict";
let coreTab="general";
const sections=[
  ["general","Общие","appearance"],
  ["startup","Автозапуск","power"],
  ["keys","Горячие клавиши","keys"],
  ["health","Диагностика","health"]
];
function editCore(kind,values){send("core",{change:{kind,...values}})}
function switchCore(title,on,act,key,disabled=false){
  const b=button("",act,"switch");
  b.disabled=disabled;
  b.setAttribute("role","switch");
  b.setAttribute("aria-label",title);
  b.setAttribute("aria-checked",String(!!on));
  b.dataset.focus=key;
  return b;
}
function coreRow(mark,title,info,action){
  const row=el("div","core-row");
  const label=el("div","core-copy");
  label.append(el("strong","",title));
  if(info)label.append(el("span","muted",info));
  row.append(mark,label);
  if(action)row.append(action);
  return row;
}
function coreSelect(key){
  coreTab=key;
  $("main").scrollTop=0;draw();
  items.querySelector('[data-focus="tab-'+key+'"]').focus({preventScroll:true});
}
function previewWindow(mode){
  const preview=el("div","sample "+mode);
  preview.setAttribute("aria-hidden","true");
  for(const style of mode==="system"?["light","dark"]:[mode]){
    const panel=el("div","example "+style);
    const titlebar=el("div","bar");
    titlebar.append(el("i"),el("i"),el("i"));
    const pane=el("div","pane");
    for(let i=0;i<3;i++)pane.append(el("i"));
    panel.append(titlebar,pane);preview.append(panel);
  }
  return preview;
}
function pickShortcut(p,keys){
  modalTarget="shortcut";panel(p.name,artwork(p.key));
  dialog.append(el("p","","Выбери клавишу для запуска. Сочетание работает, пока открыт Hub."));
  const select=el("select","key-choice");
  select.setAttribute("aria-label","Клавиша запуска");
  const used=Object.entries(keys).filter(([id])=>id!==p.id);
  for(const k of "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"){
    const option=el("option","","Ctrl + Alt + "+k);
    option.value=k;
    const owner=used.find(([,key])=>key===k);
    if(owner){option.disabled=true;option.textContent+=" · "+updateName(owner[0])}
    select.append(option);
  }
  const initial=keys[p.id]||p.key[0].toUpperCase();
  if(!used.some(([,k])=>k===initial))select.value=initial;
  dialog.append(select);
  const foot=el("div","panel-foot");
  const commit=key=>{dialog.close();editCore("shortcut",{id:p.id,key})};
  if(keys[p.id])foot.append(button("Снять",()=>commit(null),"simple"));
  else foot.append(button("Отмена",()=>dialog.close(),"simple"));
  foot.append(button("Назначить",()=>commit(select.value),"primary"));
  dialog.append(foot);dialog.showModal();
}
function drawCore(all){
  const data=payload.core||{},settings=data.settings||{};
  const prefs=settings.shared||{},keys=settings.shortcuts||{},active=data.active||[],startup=data.startup||{};
  const installed=all.filter(p=>p.app);
  const hub={id:"native.hub",name:"Hub",key:"hub",version:HUB_VERSION,app:payload.apps.find(a=>a.id==="native.hub")};
  const sidebar=el("aside","core-side");
  sidebar.append(el("h1","","Core"));
  for(const [key,name,symbol] of sections){
    const tab=button(name,()=>coreSelect(key),"",symbol);
    tab.dataset.focus="tab-"+key;
    tab.setAttribute("aria-current",String(coreTab===key));
    sidebar.append(tab);
  }
  const box=el("div","core-body");
  const sub=sections.find(([key])=>key===coreTab);
  box.append(el("h2","",sub[1]));
  const desc=text=>box.append(el("p","core-description",text));
  if(data.broken)box.append(el("p","failure","Нет доступа к профилю Core или файл повреждён. Исходные данные сохранены. Проверь файл settings.v1.json в папке native\\core."));
  const list=el("div","core-list");
  if(coreTab==="general"){
    desc("Все приложения этого комплекта поддерживают общую тему. Если окно не изменилось, открой приложение заново.");
    const themes=el("div","themes");
    themes.setAttribute("role","group");themes.setAttribute("aria-label","Тема оформления");
    for(const [value,name] of [["system","Как в Windows"],["light","Светлая"],["dark","Тёмная"]]){
      const selected=(prefs.theme||"system")===value;
      const b=button("",()=>editCore("appearance",{theme:value}),"theme-card");
      b.dataset.focus="theme-"+value;
      b.setAttribute("aria-pressed",String(selected));b.disabled=!!data.broken;
      const label=el("span","theme-name",name);
      if(selected)label.append(icon("tick"));
      b.append(previewWindow(value),label);
      themes.append(b);
    }
    box.append(themes);
    list.append(coreRow(icon("bell"),"Уведомления","Сообщения о выполненных действиях в Hub, Flow и Run. Ошибки видны всегда.",
      switchCore("Уведомления",prefs.notifications!==false,()=>editCore("notifications",{enabled:prefs.notifications===false}),"notifications",!!data.broken)));
    const jump=button("",()=>navigate("links"),"square","chevron");
    jump.setAttribute("aria-label","Открыть связи");
    list.append(coreRow(icon("link"),"Связи приложений","Подключено "+installed.filter(p=>p.app.enabled).length+" из "+installed.length,jump));
    const details=button("",()=>coreSelect("health"),"square","chevron");
    details.setAttribute("aria-label","Открыть диагностику");
    list.append(coreRow(icon("health"),"Состояние компонентов","Версии, регистрация в SDK и доступные команды",details));
  }else{
    if(coreTab==="startup")desc("Выбери, что откроется при входе в Windows. Clip запускается в фоне.");
    if(coreTab==="keys")desc("Быстрый запуск по Ctrl + Alt и клавише. Работает, пока открыт Hub, в том числе в свёрнутом окне.");
    if(coreTab==="health"&&payload.rejected)desc("Пропущено записей с ошибкой или без исполняемого файла · "+payload.rejected);
    if(coreTab==="health")desc("Данные локального каталога SDK. Автономным приложениям Hub не нужен.");
    const rows=coreTab==="keys"?installed:[hub,...installed];
    if(!rows.length)box.append(el("p","muted","Установи приложение в каталоге, чтобы назначить клавиши."));
    for(const p of rows){
      const id=p.id, mark=artwork(p.key);
      if(coreTab==="startup"){
        const on=startup[id];
        list.append(coreRow(mark,p.name,on==null?"Автозапуск недоступен или запись занята":id==="native.clip"?"В фоне":p.help||"Лаунчер",
          switchCore("Автозапуск · "+p.name,on,()=>editCore("startup",{id,enabled:!on}),id,on==null)));
      }else if(coreTab==="keys"){
        const enabled=p.app.enabled;
        const assigned=keys[id];
        const shortcut=button(assigned?"Ctrl + Alt + "+assigned:"Назначить",()=>{
          if(enabled)pickShortcut(p,keys);
          else editCore("shortcut",{id,key:null})
        },"simple");
        if(!enabled&&assigned)shortcut.textContent="Снять · "+assigned;
        shortcut.dataset.focus=id;
        shortcut.disabled=!!data.broken||(!enabled&&!assigned);
        const info=!enabled?"Связь отключена":assigned&&!active.includes(id)?"Клавиши заняты в Windows":p.help;
        list.append(coreRow(mark,p.name,info,shortcut));
      }else{
        const app=p.app,actions=app?.actions||[];
        const info=!app?"Не зарегистрирован":!app.enabled?"Связь отключена":!actions.length?"Только запуск":"Команд SDK · "+actions.length;
        const more=el("details","diagnostic");
        const line=el("summary");
        const version=el("span","version",p.version||"Версия неизвестна");
        const row=coreRow(mark,p.name,info,version);
        row.append(icon("chevron"));line.append(row);more.append(line);
        if(app)more.append(el("p","location",app.executable));
        if(actions.length)more.append(el("p","commands",actions.join("   ·   ")));
        if(keys[id])more.append(el("p","muted","Ctrl + Alt + "+keys[id]+(active.includes(id)?" · работает":" · неактивно")));
        list.append(more);
      }
    }
    if(coreTab==="keys"){
      for(const [id,key] of Object.entries(keys)){
        if(!installed.some(p=>p.id===id)){
          list.append(coreRow(icon("keys"),updateName(id),"Приложение удалено",button("Снять · "+key,()=>editCore("shortcut",{id,key:null}),"simple")));
        }
      }
    }
  }
  if(list.childElementCount)box.append(list);
  if(coreTab==="health")box.append(button("Проверить ещё раз",()=>send("refresh"),"simple","refresh"));
  items.append(sidebar,box);
}
