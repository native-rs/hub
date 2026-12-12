"use strict";
// This file has no access to credentials, release URLs or installer paths.
function accountSettings(){
  const box=el("div","account");
  const auto=el("label","option","Проверять обновления при запуске");
  const check=el("input");
  check.type="checkbox";
  check.checked=!!payload.preferences?.automatic;
  check.disabled=!payload.online?.connected;
  check.onchange=()=>send("auto_check",{enabled:check.checked});
  auto.append(check);
  const info=el("p","muted","Пока Hub открыт, проверка повторяется каждые 6 часов. Загрузка и установка запускаются вручную.");
  box.append(auto,info,button(payload.online?.connected?"Доступ к GitHub":"Подключить GitHub",access,"simple","link"));
  return box;
}
function access(){
  modalTarget="access";panel("Доступ к GitHub");
  const connected=payload.online?.connected;
  const text=el("p","",connected?"Токен хранится в диспетчере учётных данных Windows. Можно заменить его или удалить с этого ПК.":"Для закрытых выпусков native-rs нужен fine-grained token GitHub. Выбери только нужные репозитории и выдай право Contents → Read-only.");
  dialog.append(text,el("p","muted","Вставь токен в поле пароля в системном окне Windows. Пароль от GitHub не нужен. Локальные пакеты доступны без подключения."));
  const foot=el("div","panel-foot");
  const connect=button(connected?"Заменить токен":"Продолжить",()=>{dialog.close();send("connect")},"primary");
  if(connected)foot.append(button("Удалить с ПК",()=>{dialog.close();send("disconnect")},"simple"));
  else foot.append(button("Отмена",()=>dialog.close(),"simple"));
  foot.append(connect);
  dialog.append(foot);
  if(!dialog.open)dialog.showModal();
}
function updateName(id){
  return id==="native.hub"?"Hub":products.find(p=>p.id===id)?.name||id;
}
function askInstall(id,offer){
  modalTarget="install";
  panel("Обновить "+updateName(id)+" до "+offer.version+"?");
  const message=id==="native.hub"?"Hub закроется после запуска мастера. Открой его снова после установки.":
    offer.migration?"Новый Path Preview устанавливается отдельно. Старый останется на ПК. Закрой оба окна Path и проверь параметры интеграции с Проводником в мастере.":
    "Сохрани работу и закрой приложение, включая значок в трее. Откроется мастер установки.";
  dialog.append(el("p","",message),el("p","muted","Размер и SHA-256 сверены с данными выпуска GitHub."));
  const foot=el("div","panel-foot");
  foot.append(button("Назад",()=>dialog.close(),"simple"),button("Открыть мастер",()=>{
    dialog.close();send("apply",{id,version:offer.version});
  },"primary"));
  dialog.append(foot);dialog.showModal();
}
function onlineRow(id,offer,s){
  const row=el("article","release");
  const name=updateName(id);
  const version=id==="native.hub"?HUB_VERSION:payload.versions[id];
  const heading=el("div","sync-label");
  heading.append(el("strong","",name+"  "+version+" → "+offer.version));
  const ready=s.ready===id, loading=s.downloading===id;
  const size=(offer.size/1048576).toLocaleString("ru",{maximumFractionDigits:1})+" МБ";
  heading.append(el("span","",ready?"Проверено · SHA-256":loading?"Загрузка · "+size:offer.migration?"Отдельная установка Path Preview · "+size:"GitHub Releases · "+size));
  if(id==="native.hub")row.append(icon("grid"));
  else row.append(artwork(id.slice(7)));
  row.append(heading);
  const controls=el("div","actions");
  if(loading){
    const meter=el("progress");meter.max=100;meter.id="download-progress";meter.setAttribute("aria-label","Загрузка");
    heading.append(meter);controls.append(el("span","progress-number"));
  }
  if(ready||loading)controls.append(button("Отменить",()=>send("cancel_download"),"simple"));
  if(!loading){
    const action=button(ready?"Установить":"Скачать",()=>{
      if(ready)askInstall(id,offer);
      else send("download",{id,version:offer.version});
    },"primary",ready?"play":"install");
    action.disabled=!!payload.installing||(!ready&&remoteBusy());
    controls.append(action);
  }
  row.append(controls);return row;
}
function updateProgress(){
  const meter=$("download-progress");
  if(!meter)return;
  meter.value=payload.online?.percent||0;
  document.querySelector(".progress-number").textContent=meter.value+"%";
}
function showUpdates(){
  const s=payload.online||{};
  $("online").hidden=page!=="updates";
  $("refresh").hidden=page==="updates";
  if(page!=="updates")return;
  const busy=remoteBusy()||!!payload.installing;
  const check=$("check"),account=$("account");
  check.onclick=refresh;
  check.textContent=s.checking?"Проверяем…":"Проверить";
  check.disabled=busy;
  account.textContent=s.connected?"Доступ":"Подключить GitHub";
  account.disabled=busy;
  account.onclick=access;
  const errors=Object.entries(s.issues||{}), offers=Object.entries(s.offers||{});
  $("sync-head").textContent=s.checking?"Ищем новые выпуски":!s.checked?"Проверка через GitHub":offers.length?"Доступны обновления":errors.length?"Проверка завершена с замечаниями":"Новых версий нет";
  const time=s.checked?new Date(s.checked*1000).toLocaleString("ru",{day:"numeric",month:"short",hour:"2-digit",minute:"2-digit"}):"";
  $("sync-info").textContent=[time,s.connected?"Токен сохранён в Windows":"Для закрытых выпусков нужен доступ GitHub"].filter(Boolean).join(" · ");
  const warnings=$("errors"), rows=$("offers");
  warnings.replaceChildren();rows.replaceChildren();
  if(s.error)warnings.append(el("p","failure",s.error));
  if(errors.length){
    const detail=el("details");
    detail.append(el("summary","","Не удалось проверить · "+errors.length));
    for(const [id,message] of errors)detail.append(el("p","muted",updateName(id)+" — "+message));
    warnings.append(detail);
  }
  const q=query.value.trim().toLowerCase();
  for(const [id,offer] of offers){
    if(s.downloading===id||s.ready===id||[updateName(id),id,products.find(p=>p.id===id)?.help].join(" ").toLowerCase().includes(q)){
      rows.append(onlineRow(id,offer,s));
    }
  }
  updateProgress();
}
