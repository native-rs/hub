"use strict";
const $=id=>document.getElementById(id);
const query=$("query"), items=$("items"), menu=$("menu"), dialog=$("dialog");
const send=(cmd,args={})=>window.ipc.postMessage(JSON.stringify({cmd,...args}));
const products=[
  ["path","Path","files","Файловый менеджер","Переходи между папками во вкладках, просматривай файлы и передавай их через Flow.","проводник папки zip"],
  ["flow","Flow","files","Копирование и перенос","Переноси файлы с проверкой копии. Приостанавливай передачу и возвращайся к ней из очереди.","передача очередь файлы"],
  ["pack","Pack","files","Работа с архивами","Просматривай содержимое ZIP, распаковывай файлы и собирай архивы.","zip архиватор распаковка"],
  ["srez","Срез","tools","Снимки и запись экрана","Выделяй область экрана, добавляй пометки или записывай видео.","скриншот srez видео"],
  ["clip","Clip","tools","История буфера обмена","Находи скопированный текст и изображения. Историю можно временно приостановить.","буфер clipboard вставка"],
  ["run","Run","system","Быстрый запуск команд","Находи приложения native. и запускай частые действия с клавиатуры.","поиск команды"],
  ["shift","Shift","system","Управление окнами","Планируется размещение окон по зонам рабочего стола.","раскладка"],
  ["ctrl","Ctrl","system","Быстрые настройки","Планируется панель частых настроек поверх рабочего стола.","переключатели"]
].map(([key,name,group,help,about,tags])=>({key,id:"native."+key,name,group,help,about,tags}));
const planned=new Set(["shift","ctrl"]);
const pages={core:"Core",apps:"Приложения",links:"Связи",updates:"Обновления"};
let page="apps", group="all", view="grid", sort=false;
let payload={apps:[],packages:{},versions:{}}, flow="", initialized=false;
let toastTimer, menuTarget, modalTarget, pending="";
const el=(tag,cls="",value="")=>{
  const n=document.createElement(tag); n.className=cls; n.textContent=value; return n;
};
function button(label,act,cls="",symbol=""){
  const b=el("button",cls,label);
  if(symbol)b.prepend(icon(symbol));
  b.onclick=act;
  return b;
}
function square(name,title,act){
  const b=button("",act,"square",name);
  b.title=title;b.setAttribute("aria-label",title);return b;
}
function notify(text){
  if(!text)return;
  clearTimeout(toastTimer);
  $("status").textContent=text;
  toastTimer=setTimeout(()=>$("status").textContent="",3500);
}
function catalog(){
  return products.map(product=>{
    const {id,key}=product;
    const app=payload.apps.find(a=>a.id===id);
    const pkg=payload.packages?.[id];
    return {...product,app,pkg,version:payload.versions?.[id],later:!app&&planned.has(key),
      update:!!(app&&pkg?.usable),busy:(payload.installing||pending)===id};
  });
}
function switchLink(p){
  const b=button("",()=>send("link",{id:p.id,enabled:!p.app.enabled}),"switch");
  b.setAttribute("role","switch");
  b.setAttribute("aria-label","Связь с "+p.name);
  b.setAttribute("aria-checked",String(p.app.enabled));
  return b;
}
function transferBusy(){return !!(payload.online?.downloading||payload.online?.ready)}
function remoteBusy(){
  const o=payload.online;
  return !!(o?.checking||o?.downloading||o?.ready);
}
function begin(p){
  if(payload.installing||pending||transferBusy()||!p.pkg?.usable)return;
  pending=p.id;
  if(dialog.open)dialog.close();
  send("install",{id:p.id});draw();
  setTimeout(()=>{if(pending===p.id){pending="";draw();send("refresh")}},8000);
}
function actions(p){
  const box=el("div","actions");
  if(page==="links"){
    box.append(el("span","state",p.app.enabled?"Включена":"Отключена"),switchLink(p));
    return box;
  }
  if(p.app){
    if(p.app.enabled)box.append(button("Открыть",()=>send("open",{id:p.id}),"launch"));
    else box.append(button("Включить связь",()=>send("link",{id:p.id,enabled:true}),"launch","link"));
  }
  if(p.busy||p.pkg?.usable){
    const cta=button(p.busy?"Установка…":p.update?"Обновить":"Установить",()=>begin(p),"primary",p.busy?"refresh":"install");
    cta.disabled=!!(payload.installing||pending||transferBusy());
    if(p.busy)cta.classList.add("busy");
    box.append(cta);
  }else if(!p.app&&!p.later){
    box.append(button("Где взять сборку",()=>details(p),"launch","info"));
  }
  return box;
}
function info(p){
  if(p.later)return "";
  if(p.update)return p.version+" → "+p.pkg.version;
  if(p.app)return p.version||"Установлено";
  if(!p.pkg?.available)return "Нет пакета";
  return p.pkg.version+"  ·  "+(p.pkg.size/1048576).toLocaleString("ru",{maximumFractionDigits:1})+" МБ";
}
function flowState(p){
  return p.key==="flow" && p.app?.enabled && p.app.actions.includes("flow.transfer.get_status");
}
function row(p){
  const card=el("article","card"+(p.later?" later":""));
  card.dataset.id=p.id;
  const summary=button("",()=>details(p),"summary");
  summary.setAttribute("aria-label","Подробнее о "+p.name);
  const title=el("span","label");
  title.append(el("strong","",p.name));
  const links={path:"Передаёт файлы в Flow и открывает ZIP в Pack",flow:"Принимает задания из Path и показывает ход передачи",pack:"Открывает архивы из Path",clip:"Позволяет управлять историей из Hub и Run",srez:"Принимает команды съёмки от Hub и Run",run:"Запускает приложения и быстрые действия"};
  const help=el("span","help",page==="links"?(links[p.key]||p.help):p.help);
  if(page==="links"&&!p.app.actions.length&&p.app.enabled)help.textContent="Доступен только запуск";
  if(page!=="links"&&p.app&&!p.app.enabled)help.textContent="Связь отключена";
  if(page!=="links"&&flowState(p)){
    help.dataset.flow="true";
    if(flow)help.textContent=flow;
  }
  title.append(help);
  const version=el("span","version"+(p.update?" newer":""),info(p));
  if(p.update)title.append(version.cloneNode(true));
  summary.append(artwork(p.key),title);
  card.append(summary,version,actions(p));
  const more=square("more","Действия · "+p.name,()=>showMenu(p,more));
  more.classList.add("more");more.setAttribute("aria-haspopup","true");
  card.append(more);
  return card;
}
function showMenu(p,target){
  if(menu.matches(":popover-open"))menu.hidePopover();
  menuTarget=target;menu.replaceChildren();
  const entry=(name,symbol,act)=>menu.append(button(name,()=>{
    menu.hidePopover();target.focus({preventScroll:true});act();
  },"",symbol));
  entry("О приложении","info",()=>details(p));
  if(p.app){
    const cmds=p.app.enabled?p.app.actions:[];
    if(cmds.includes("srez.capture.open"))entry("Сделать снимок","scan",()=>send("capture"));
    if(cmds.includes("srez.settings.open"))entry("Настройки Среза","settings",()=>send("settings"));
    if(cmds.includes("clip.history.pause")){
      entry("Приостановить историю","pause",()=>send("pause",{paused:true}));
      entry("Возобновить историю","play",()=>send("pause",{paused:false}));
    }
    entry("Папка приложения","folder",()=>send("folder",{id:p.id}));
    entry(p.app.enabled?"Отключить связь":"Включить связь","link",()=>send("link",{id:p.id,enabled:!p.app.enabled}));
  }
  menu.showPopover();
  const r=target.getBoundingClientRect();
  menu.style.left=Math.max(6,Math.min(innerWidth-menu.offsetWidth-6,r.right-menu.offsetWidth))+"px";
  menu.style.top=Math.max(6,r.bottom+menu.offsetHeight+10>innerHeight?r.top-menu.offsetHeight-4:r.bottom+4)+"px";
  menu.firstElementChild.focus({preventScroll:true});
}
function panel(title,art){
  dialog.replaceChildren();
  const header=el("div","panel-head");
  if(art)header.append(art);
  const name=el("h2","",title);name.id="dialog-title";
  header.append(name,square("close","Закрыть",()=>dialog.close()));
  dialog.append(header);
}
function details(p){
  modalTarget=p.id;panel(p.name,artwork(p.key));
  dialog.append(el("p","",p.about));
  if(p.later)dialog.append(el("p","muted","Приложение в планах. Сборки пока нет."));
  if(p.app){
    const line=el("div","option");
    line.append("Связь с другими приложениями",switchLink(p));
    dialog.append(line,el("p","location",p.app.executable));
    dialog.append(button("Открыть папку",()=>send("folder",{id:p.id}),"simple","folder"));
  }else if(!p.later&&!p.pkg?.available){
    dialog.append(el("p","muted","Установи Hub из полного комплекта native. или поставь приложение отдельно. Оно появится здесь автоматически."));
  }
  if(p.pkg?.usable)dialog.append(el("p","muted","Откроется мастер установки. Перед обновлением закрой приложение."));
  const foot=el("div","panel-foot");
  const primary=actions(p);
  if(p.app&&!p.app.enabled)primary.querySelector(".launch")?.remove();
  foot.append(el("span","version",info(p)),primary);
  if(page==="links")foot.lastChild.remove();
  dialog.append(foot);
  if(!dialog.open)dialog.showModal();
}
function settings(){
  modalTarget="settings";panel("Настройки Hub");
  const sortRow=el("label","option","Сортировка по алфавиту");
  const checkbox=el("input");checkbox.type="checkbox";checkbox.checked=sort;
  checkbox.onchange=()=>{sort=checkbox.checked;save();draw()};
  sortRow.append(checkbox);
  dialog.append(sortRow,accountSettings(),el("p","muted","Тема и сочетания клавиш настраиваются в Core."),
    button("Открыть Core",()=>{dialog.close();navigate("core")},"simple","settings"),
    button("Установленные приложения Windows",()=>send("installed_apps"),"simple","arrow"),
    el("p","muted","native. Hub  "+HUB_VERSION+"  ·  Windows x64"));
  dialog.showModal();
}
function section(name,groupItems,cls=""){
  if(!groupItems.length)return;
  const block=el("section",cls);
  const heading=el("h2","",name);
  heading.append(el("span","count",String(groupItems.length)));
  const cards=el("div","cards");
  for(const p of groupItems)cards.append(row(p));
  block.append(heading,cards);items.append(block);
}
function draw(){
  const focused=document.activeElement;
  const coreFocus=focused?.dataset.focus;
  const focusId=focused?.closest("article")?.dataset.id;
  const focusIndex=focusId?[...focused.closest("article").querySelectorAll("button")].indexOf(focused):-1;
  if(menu.matches(":popover-open"))menu.hidePopover();
  const all=catalog();
  const ids=new Set(Object.keys(payload.online?.offers||{}));
  const count=ids.size+all.filter(p=>p.update&&!ids.has(p.id)).length;
  $("badge").hidden=!count;$("badge").textContent=count;
  document.querySelectorAll("[data-page]").forEach(b=>b.setAttribute("aria-current",b.dataset.page===page?"page":"false"));
  document.querySelectorAll("[data-group]").forEach(b=>b.setAttribute("aria-pressed",b.dataset.group===group));
  document.querySelectorAll("[data-view]").forEach(b=>b.setAttribute("aria-pressed",b.dataset.view===view));
  $("filters").hidden=page!=="apps";$("views").hidden=page==="links"||page==="core";
  document.querySelector(".search").hidden=page==="core";
  $("settings").classList.toggle("end",page==="core");
  document.querySelector(".toolbar").hidden=page==="core";
  $("page-title").hidden=page==="apps";$("page-title").textContent=pages[page];
  $("subtitle").hidden=page!=="links";
  $("subtitle").textContent=page==="links"?"Отключённое приложение можно запускать отдельно. Другие компоненты native. перестанут его вызывать.":"";
  items.className=page==="links"?"list links":view;
  items.replaceChildren();
  showUpdates();
  if(page==="core"){
    items.className="core";
    drawCore(all);
    if(coreFocus)items.querySelector('[data-focus="'+CSS.escape(coreFocus)+'"]')?.focus({preventScroll:true});
    return;
  }
  const q=query.value.trim().toLocaleLowerCase("ru");
  const visible=all.filter(p=>(page!=="apps"||group==="all"||p.group===group)&&
    [p.name,p.help,p.key,p.tags].join(" ").toLocaleLowerCase("ru").includes(q));
  if(sort)visible.sort((a,b)=>a.name.localeCompare(b.name,"ru"));
  if(page==="apps"){
    section("Установлено",visible.filter(p=>p.app));
    section("Доступно для установки",visible.filter(p=>!p.app&&p.pkg?.available));
    section("Без пакета",visible.filter(p=>!p.app&&!p.later&&!p.pkg?.available));
    section("В планах",visible.filter(p=>p.later),"plans");
  }else if(page==="updates"){
    section("Обновления из комплекта",visible.filter(p=>p.update&&!ids.has(p.id)));
    section("Версия из комплекта",visible.filter(p=>!ids.has(p.id)&&p.app&&p.version&&p.version===p.pkg?.version&&p.pkg?.available));
    section("Без подходящего обновления",visible.filter(p=>!ids.has(p.id)&&p.app&&!p.update&&(!p.version||p.version!==p.pkg?.version||!p.pkg?.available)));
  }else{
    section("Приложения на этом ПК",visible.filter(p=>p.app));
  }
  if(!items.children.length&&!(page==="updates"&&$("offers").childElementCount)){
    const empty=el("div","empty");
    empty.append(el("h2","",q?"Ничего не найдено":"Нет установленных приложений"),
      button(q?"Сбросить поиск":"Все приложения",()=>navigate("apps"),"launch"));
    items.append(empty);
  }
  if(focusId)items.querySelector('article[data-id="'+focusId+'"]')?.querySelectorAll("button")[focusIndex]?.focus({preventScroll:true});
}
function navigate(next){
  page=next;group="all";query.value="";$("main").scrollTop=0;draw();
}
function save(){send("preferences",{list:view==="list",alphabetical:sort})}
window.updateFlow=value=>{
  flow=value||"";
  const label=document.querySelector("[data-flow]");
  if(label)label.textContent=flow||products.find(p=>p.key==="flow").help;
};
window.render=data=>{
  if(!initialized){
    view=data.preferences?.list?"list":"grid";sort=!!data.preferences?.alphabetical;
    initialized=true;items.setAttribute("aria-busy","false");
  }
  pending="";
  const snapshot=d=>JSON.stringify({...d,online:{...d.online,percent:0},status:null,flow:null,preferences:null});
  const changed=snapshot(payload)!==snapshot(data);
  payload=data;window.updateFlow(data.flow);
  const shared=data.core?.settings?.shared;
  document.documentElement.dataset.theme=shared?.theme||"system";
  if(shared?.notifications!==false||!["Команда передана","Связь включена","Связь отключена. Файлы и настройки сохранены.","Мастер завершил работу","Папка открыта"].includes(data.status))notify(data.status);
  if(!changed)updateProgress();
  if(changed){
    draw();
    if(dialog.open&&products.some(p=>p.id===modalTarget))details(catalog().find(p=>p.id===modalTarget));
  }
};
for(const i of document.querySelectorAll("[data-icon]"))i.replaceWith(icon(i.dataset.icon));
for(const b of document.querySelectorAll("[data-page]"))b.onclick=()=>navigate(b.dataset.page);
for(const b of document.querySelectorAll("[data-group]"))b.onclick=()=>{group=b.dataset.group;$("main").scrollTop=0;draw()};
for(const b of document.querySelectorAll("[data-view]"))b.onclick=()=>{view=b.dataset.view;save();draw()};
$("settings").onclick=settings;
function refresh(){
  if(page==="updates"){
    if(!remoteBusy()&&!payload.installing)send("check_updates");
  }else{send("refresh");notify("Проверяем компоненты…")}
}
$("refresh").onclick=refresh;
query.oninput=()=>{$("main").scrollTop=0;draw()};
query.onkeydown=e=>{
  if(e.key==="Enter"&&!e.repeat){
    const first=items.querySelector("article");
    (first?.querySelector(".launch")?.textContent==="Открыть"?first.querySelector(".launch"):first?.querySelector(".summary"))?.click();
  }
};
document.addEventListener("keydown",e=>{
  if(dialog.open)return;
  if(menu.matches(":popover-open")){
    const keys=[...menu.children];
    if(e.key==="Escape"){e.preventDefault();menu.hidePopover();menuTarget.focus()}
    if(["ArrowDown","ArrowUp"].includes(e.key)){e.preventDefault();keys[(keys.indexOf(document.activeElement)+(e.key==="ArrowDown"?1:-1)+keys.length)%keys.length].focus()}
    return;
  }
  if(e.ctrlKey&&["KeyK","KeyF"].includes(e.code)){e.preventDefault();if(page==="core")navigate("apps");query.focus();query.select()}
  if(e.key==="Escape"&&query.value){query.value="";query.oninput()}
  if(e.key==="F5"){e.preventDefault();refresh()}
});
window.addEventListener("resize",()=>{if(menu.matches(":popover-open"))menu.hidePopover()});
send("refresh");
