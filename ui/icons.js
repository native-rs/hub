// Local vector artwork. Each instance gets its own paint servers so dialogs and lists can coexist.
const paths={
  appearance:'M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0ZM12 4v16m3-14v12m2.8-9.6v7.2',
  keys:'M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2ZM6 9h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M6 12h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M8 15h8',
  power:'M12 2v9m-5-6a9 9 0 1 0 10 0',
  health:'M2 12h5l3-8 4 16 3-8h5',
  bell:'M5 10a7 7 0 0 1 14 0v4l2 3H3l2-3Zm5 10q2 2 4 0',
  tick:'m5 12 4 4 10-10',
  chevron:'m10 6 6 6-6 6',
  grid:'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z',
  list:'M4 5h1m4 0h11M4 12h1m4 0h11M4 19h1m4 0h11',
  refresh:'M20 5v5h-5M4 19v-5h5m11-4A8.3 8.3 0 0 0 5 7m-1 7a8.3 8.3 0 0 0 15 3',
  search:'M17 10.5a6.5 6.5 0 1 1-13 0 6.5 6.5 0 1 1 13 0Zm-1.6 4.9 5 5',
  settings:'m9 4 1-2h4l1 2 2 1 2 .1 2 3.6-1.2 1.8v3l1.2 1.8-2 3.6-2 .1-2 1-1 2h-4l-1-2-2-1-2-.1-2-3.6 1.2-1.8v-3L3 8.7l2-3.6L7 5Zm6.3 8a3.3 3.3 0 1 0-6.6 0 3.3 3.3 0 1 0 6.6 0',
  more:'M5 12h.1M12 12h.1M19 12h.1',
  install:'M12 3v12m-5-5 5 5 5-5M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4',
  folder:'M3 8V5a1 1 0 0 1 1-1h6l2 2h8a1 1 0 0 1 1 1v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8h7l2-2',
  link:'M8 11 5 14a3.54 3.54 0 0 0 5 5l3-3m3-3 3-3a3.54 3.54 0 0 0-5-5l-3 3m-2 7 6-6',
  close:'m6 6 12 12M6 18 18 6',
  info:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M11 11h1v5m0-9v.3',
  arrow:'M6 18 18 6H8m10 0v10',
  play:'M7 4v16l12-8Z',pause:'M8 5v14m8-14v14',
  scan:'M4 9V4h5m6 0h5v5M4 15v5h5m6 0h5v-5M8 12h8'
};
function icon(name){
  const el=document.createElementNS("http://www.w3.org/2000/svg","svg");
  el.setAttribute("viewBox","0 0 24 24");
  el.setAttribute("aria-hidden","true");
  el.setAttribute("class","icon");
  const path=document.createElementNS(el.namespaceURI,"path");
  path.setAttribute("d",paths[name]);
  if(name==="more")path.setAttribute("stroke-width","3.4");
  el.append(path);
  return el;
}
const art={
  path:['#FFCD55','#F29313',
    '<path fill="#E98C0B" d="M3 20Q3 13 10 13H24L31 19H54Q61 19 61 26V50Q61 56 54 56H10Q3 56 3 49Z"/><rect x="7" y="22" width="50" height="27" rx="4" fill="#FFF2CD"/><rect x="4" y="26" width="56" height="30" rx="6" fill="url(#ink)"/><path d="M7 28H57" stroke="#fff" opacity=".35"/>'],
  flow:['#65B9FF','#2460EB',
    '<path fill="url(#ink)" d="M7 15H36V7Q36 3 40 6L58 21Q61 24 58 27L40 41Q36 44 36 40V31H7Q4 31 4 28V18Q4 15 7 15Z"/><path fill="#193DCD" opacity=".44" d="M27 29H36V31H7L12 27H23Q27 27 27 29Z"/><path fill="url(#snow)" d="M57 35H26V26Q26 22 22 25L5 39Q2 42 5 45L22 59Q26 62 26 58V50H57Q60 50 60 47V38Q60 35 57 35Z"/>'],
  pack:['#C2A0FF','#7953DA',
    '<path fill="#7242C6" d="M8 18 32 6 56 18V46L32 59 8 46Z"/><path fill="url(#ink)" d="M8 18 32 30V59L8 46Z"/><path fill="#D4BCFF" d="M8 18 32 6 56 18 32 30Z"/><path fill="url(#snow)" d="m18 13 8-4 24 12-8 4Z"/><path fill="#E7DAFF" d="M42 25 50 21V34L46 33 42 38Z"/><path stroke="#fff" stroke-width="2.4" stroke-linecap="round" d="m14 41 9 4.5"/>'],
  clip:['#56D6B0','#11977D',
    '<rect x="10" y="9" width="44" height="51" rx="8" fill="url(#ink)"/><rect x="15" y="15" width="34" height="39" rx="4" fill="url(#snow)"/><rect x="21" y="7" width="22" height="12" rx="5" fill="#087A69"/><circle cx="32" cy="8" r="5" fill="#087A69"/><circle cx="32" cy="8" r="2" fill="#D6FFF3"/><path d="M22 28h20M22 35h20M22 42h12" stroke="#32AD91" stroke-width="3" stroke-linecap="round"/>'],
  srez:['#FF867C','#E64356',
    '<path d="M7 23V13Q7 7 13 7H23M41 7H51Q57 7 57 13V23M57 41V51Q57 57 51 57H41M23 57H13Q7 57 7 51V41" fill="none" stroke="url(#ink)" stroke-width="6" stroke-linecap="round"/><rect x="15" y="18" width="34" height="28" rx="6" fill="url(#ink)"/><path d="m18 41 9-11 6 7 5-5 8 9Z" fill="url(#snow)"/><circle cx="38" cy="26" r="3" fill="white"/>'],
  run:['#667487','#253043',
    '<rect x="4" y="10" width="56" height="44" rx="10" fill="url(#ink)"/><path d="m16 23 10 9-10 9m16-1h13" stroke="url(#snow)" fill="none" stroke-width="4.3" stroke-linecap="round" stroke-linejoin="round"/>'],
  shift:['#8A99AF','#627089',
    '<rect x="4" y="10" width="56" height="44" rx="8" fill="url(#ink)"/><path stroke="white" d="M36 10v44m0-22h24" stroke-width="3"/>'],
  ctrl:['#8A99AF','#627089',
    '<g stroke="url(#ink)" stroke-linecap="round" stroke-width="5"><path d="M7 21h50M7 43h50"/><g fill="white"><circle cx="42" cy="21" r="8"/><circle cx="22" cy="43" r="8"/></g></g>']
};
let instance=0;
function artwork(key){
  const [light,dark,shapes]=art[key];
  const id="a"+(++instance);
  const el=document.createElementNS("http://www.w3.org/2000/svg","svg");
  el.setAttribute("viewBox","0 0 64 64");
  el.setAttribute("class","art "+key);
  el.setAttribute("aria-hidden","true");
  // Only embedded shapes reach this template. IPC strings are always plain text.
  el.innerHTML=('<defs><linearGradient id="ink" x2="0.22" y2="1"><stop stop-color="'+light+'"/><stop offset="1" stop-color="'+dark+'"/></linearGradient><linearGradient id="snow" x2="0" y2="1"><stop stop-color="white"/><stop offset="1" stop-color="'+(key==="flow"?"#83c2ff":"#edf6ff")+'" /></linearGradient></defs>'+shapes)
    .replaceAll('id="ink"','id="'+id+'ink"').replaceAll('id="snow"','id="'+id+'snow"').replaceAll('url(#','url(#'+id);
  return el;
}
