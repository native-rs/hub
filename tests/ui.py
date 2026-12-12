"""Browser tests for Hub. Prototype data stays outside the shipped UI."""
from pathlib import Path
import os,json,shutil
from playwright.sync_api import sync_playwright
base=Path(__file__).resolve().parents[1]
src=base/'ui'
html=(src/'index.html').read_text().replace('__VERSION__','0.5.0')
for token,file in [('TOKENS','native-ui.v2.css'),('STYLE','style.css'),('ICONS','icons.js'),('CORE','core.js'),('ONLINE','online.js'),('SCRIPT','script.js')]:
    html=html.replace('__'+token+'__',(src/file).read_text())
html=html.replace("__DIRECTORY__",(base/"catalog.v1.json").read_text())
html=html.replace('<script>', '<script>window.calls=[];window.ipc={postMessage:s=>calls.push(JSON.parse(s))}</script><script>',1)
pkgs=json.loads((base/'packages.json').read_text())
actions={'path':['path.folder.open'],'flow':['flow.transfer.get_status'],'pack':['pack.archive.open'],'clip':['clip.history.pause'],'srez':['srez.capture.open','srez.settings.open']}
def state(keys):
    apps=[dict(id='native.'+k,actions=actions.get(k,[]),executable='C:\\Apps\\'+k+'.exe',enabled=True) for k in keys]
    return dict(apps=apps,packages={k:dict(**v,available=True,usable=k.split('.')[1] not in keys) for k,v in pkgs.items()},versions={a['id']:pkgs[a['id']]['version'] for a in apps})
with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=os.getenv("CHROMIUM") or shutil.which("chromium"),args=['--no-sandbox','--disable-gpu'])
    errors=[]
    p=browser.new_page(viewport=dict(width=1104,height=838),color_scheme="light",device_scale_factor=float(os.getenv('SCALE','1')),reduced_motion="reduce")
    p.set_default_timeout(2500)
    p.on('pageerror',lambda e: errors.append(str(e)))
    p.set_content(html)
    def render(d):p.evaluate('d=>window.render(d)',d)
    def shot(name):
        if folder:=os.getenv("SHOTS"):
            p.screenshot(path=str(Path(folder)/('hub-'+name+'.png')))
    demo=state(["path","flow","pack","srez","clip","run"])
    render(demo)
    p.evaluate('document.fonts.ready')
    assert p.locator('.help').evaluate_all("labels=>labels.every(l=>l.clientHeight<24)")
    assert p.locator(".card .art").count()==17
    assert p.evaluate("""() => [...document.querySelectorAll('.card .art')].every(svg =>
        svg.getAttribute('viewBox')==='0 0 24 24' && svg.querySelector('path').getBBox().width>=12
        && ['fill','stroke'].some(k=>svg.querySelector('path').getAttribute(k)==='currentColor'))""")
    def check_theme():
        assert p.evaluate("""() => {
            const css=getComputedStyle(document.documentElement);
            return ['bg','ink','line','quiet','card'].every((name,i)=>
              css.getPropertyValue('--'+name).trim()===css.getPropertyValue('--native-'+['canvas','ink','rule','muted','paper'][i]).trim())
        }""")
    check_theme()
    shot("light")
    p.emulate_media(color_scheme="dark")
    check_theme()
    shot("dark")
    demo=state(["path","flow","pack"])
    render(demo)

    assert p.locator('.card').count()==17

    p.click('[data-view="list"]')
    p.set_viewport_size(dict(width=1104,height=860))
    shot("list")
    p.set_viewport_size(dict(width=1104,height=765))
    p.click('[data-page="links"]')
    shot("links")
    def last():
        return p.evaluate("calls.at(-1)")
    def click(key, selector):
        p.locator('[data-id="native.'+key+'"] '+selector).click()
    click("flow",".switch")
    assert last()==dict(cmd='link',id='native.flow',enabled=False)
    p.click('[data-page="apps"]')
    p.click('[data-view="grid"]')
    click('path','.launch')
    assert last()==dict(cmd='open',id='native.path')
    click('srez','.primary')
    assert last()==dict(cmd='install',id='native.srez')
    render(dict(demo,installing='native.srez'))
    assert p.locator('#items .primary:disabled').count()==6
    render(demo)
    click('flow','.more')
    p.evaluate("updateFlow('Передача · 67 %')")
    assert p.locator('#menu').is_visible()
    assert p.locator('[data-flow]').inner_text()=='Передача · 67 %'
    p.locator('#menu button').nth(1).click()
    assert last()==dict(cmd='folder',id='native.flow')
    click('ctrl','.summary')
    assert p.locator('dialog').is_visible()
    assert p.locator('dialog .primary').count()==0
    p.keyboard.press('Escape')
    p.keyboard.press('Control+k')
    p.keyboard.type('zip')
    assert p.locator('.card').count()==2
    p.fill('#query','буфер')
    assert p.locator('.card').count()==1
    p.keyboard.press("Enter")
    assert p.locator('#dialog-title').inner_text()=='Clip'
    p.keyboard.press("Escape")
    p.keyboard.press("Escape")
    p.click('[data-group="tools"]')
    assert p.locator('.card').count()==3
    p.click('[data-group="all"]')
    render(state([]))
    assert p.locator('#items .primary').count()==9
    shot('fresh')
    full=state(['srez','path','flow','clip','run','pack','peek','find','disk'])
    full["versions"]["native.flow"]="0.2.0"
    full["packages"]["native.flow"]["usable"]=True
    full["apps"][1]["enabled"]=False
    render(full)
    click('srez','.more')
    p.locator("#menu").get_by_text('Сделать снимок').click()
    assert last()==dict(cmd='capture')
    click('clip','.more')
    p.locator("#menu").get_by_text('Приостановить историю').click()
    assert last()==dict(cmd='pause',paused=True)
    p.click('[data-page="updates"]')
    assert p.locator('#badge').inner_text()=='1'
    assert p.locator('#items .primary').count()==1
    assert p.locator('.summary .newer').is_visible()
    assert p.locator('.summary .newer').inner_text()=="0.2.0 → "+pkgs["native.flow"]["version"]
    shot("updates")
    render(dict(full,online=dict(checking=True)))
    assert p.locator('#items .primary').is_enabled()
    render(full)
    p.click('#check')
    assert last()==dict(cmd='check_updates')
    p.click('#account')
    assert p.locator('dialog input').count()==0
    p.keyboard.press("Escape")
    data=state(['path','flow','pack','run','srez','clip'])
    remote=dict(connected=True,checking=False,checked=1797072840,issues={},offers={
        'native.path':dict(version="0.3.52",size=50000000,migration=True),
        'native.hub':dict(version="0.5.0",size=35000000,migration=False)})
    def update(**state):
        render(dict(data,online=dict(remote,**state)))
    update(checking=True)
    assert p.locator('#check').is_disabled()
    update()
    assert p.locator('#badge').inner_text()=='2'
    assert p.locator('#offers .release').count()==2
    p.locator("#offers .primary").first.click()
    assert last()==dict(cmd="download",id="native.path",version="0.3.52")
    update(downloading="native.path",percent=53)
    assert p.locator('#download-progress').evaluate('p=>p.value')==53
    update(downloading="native.path",percent=68)
    assert p.locator('#download-progress').evaluate('p=>p.value')==68
    shot('online')
    p.locator('#offers .simple').first.click()
    assert last()==dict(cmd='cancel_download')
    update(ready="native.path")
    p.locator('#offers .primary').first.click()
    assert "отдельно" in p.locator("dialog").inner_text()
    p.locator('dialog .primary').click()
    assert last()==dict(cmd="apply",id="native.path",version="0.3.52")
    update(ready="native.hub")
    p.locator('#offers .primary').last.click()
    assert "Hub закроется" in p.locator("dialog").inner_text()
    p.keyboard.press('Escape')
    update(offers={},issues={"native.path":"Нет доступа к выпуску"})
    assert "замечаниями" in p.locator("#sync-head").inner_text()
    assert p.locator("#errors summary").count()==1
    update()
    p.click('#settings')
    p.locator('dialog input').last.check()
    assert last()==dict(cmd='auto_check',enabled=True)
    p.keyboard.press('Escape')
    render(full)
    p.click("#settings")
    p.locator('dialog input').first.check()
    assert last()==dict(cmd='preferences',alphabetical=True,list=False)
    p.keyboard.press('Escape')
    core=dict(settings=dict(shared=dict(theme="light",notifications=True),shortcuts={"native.flow":"F","native.path":"P"}),active=["native.path"],startup={a["id"]:a["id"]=="native.clip" for a in data["apps"]},broken=False)
    core["startup"]["native.hub"]=False
    profile=dict(data,core=core)
    profile["apps"]=data["apps"]+[dict(id="native.hub",enabled=True,actions=["hub.open"],executable=r"C:\Apps\Hub.exe")]
    render(profile)
    p.click('[data-page="core"]')
    def target(key):return p.locator('[data-focus="'+key+'"]')
    assert target("theme-light").get_attribute("aria-pressed")=="true"
    assert p.evaluate("getComputedStyle(document.documentElement).colorScheme")=="light"
    shot("core-light")
    target("theme-dark").click()
    assert last()==dict(cmd='core',change=dict(kind='appearance',theme='dark'))
    core["settings"]["shared"]["theme"]="dark"
    p.emulate_media(color_scheme="light")
    render(profile)
    assert p.evaluate("getComputedStyle(document.documentElement).colorScheme")=="dark"
    assert p.evaluate('document.activeElement.dataset.focus')=='theme-dark'
    shot("core-dark")
    target('notifications').click()
    assert last()==dict(cmd='core',change=dict(kind='notifications',enabled=False))
    target("tab-startup").click()
    target("native.clip").click()
    assert last()==dict(cmd='core',change=dict(kind='startup',id='native.clip',enabled=False))
    target("tab-keys").click()
    assert "заняты" in p.locator('#items').inner_text()
    shot('core-keys')
    target("native.flow").click()
    assert p.locator('option[value="P"]').is_disabled()
    p.select_option('.key-choice','G')
    p.click("dialog .primary")
    assert last()==dict(cmd='core',change=dict(kind='shortcut',id='native.flow',key='G'))
    target("native.path").click()
    p.click("dialog .simple")
    assert last()['change']['key'] is None
    target('tab-health').click()
    p.locator('.diagnostic summary').nth(1).click()
    assert 'path.folder.open' in p.locator('details[open]').inner_text()
    shot("core-health")
    target("tab-general").click()
    render(dict(profile,core=dict(core,broken=True)))
    assert target("theme-light").is_disabled()
    render(profile)
    for width in (1104,878,722,650,591,535,444,395,1440):
        p.set_viewport_size(dict(width=width,height=740))
        render(profile)
        p.click('[data-page="core"]')
        for part in ('startup','keys','health','general'):
            target('tab-'+part).click()
            assert p.evaluate('["header","main",".core-body"].every(s=>{let e=document.querySelector(s);return e.scrollWidth<=e.clientWidth+1})'),(width,part)
        if width==444:shot('core-narrow')
        p.click('[data-page="updates"]')
        update(ready='native.path')
        assert p.locator('main').evaluate('e=>e.scrollWidth<=e.clientWidth+1')
        render(full)
        for mode in ('grid','list','links'):
            p.click('[data-page="apps"]')
            if mode=='links':p.click('[data-page="links"]')
            else:p.click('[data-view="'+mode+'"]')
            if width==444:shot("narrow-"+mode)
            bad=p.evaluate("""() => [...document.querySelectorAll('header,.toolbar,article,.actions,.summary,.label,main,button')].filter(e=>e.scrollWidth>e.clientWidth+2||e.getBoundingClientRect().right>innerWidth+2).map(e=>[e.className,e.innerText.slice(0,20),e.scrollWidth,e.clientWidth])""")
            if bad:errors.append([width,mode,bad[:4]])
    p.set_viewport_size(dict(width=1104,height=765))
    p.click('[data-page="apps"]')
    render(dict(apps=[],packages={}))
    assert not p.locator('#items .primary').count()
    ext=state([])
    ext['apps'].append(dict(id='native.example',name='Example',actions=['file.preview'],enabled=True,executable='X:/example.exe'))
    ext['manifests']=[dict(id='native.example',name='Example',version='0.8.1',group='tools',help='Проверка',about='<img src=x>',tags='обнаружение')]
    render(ext)
    p.fill('#query','обнаружение')
    assert p.locator('.card').count()==1
    click('example','.launch')
    assert last()==dict(cmd='open',id='native.example')
    click('example','.summary')
    assert '<img src=x>' in p.locator('dialog').inner_text() and not p.locator('dialog img').count()
    render(state([]))
    assert not p.locator('dialog').is_visible()
    browser.close()
    assert not errors,errors
    print("Hub UI passed: grid, list, links, search, setup, versions, focus, 9 viewport widths")
