const fs = require('node:fs'), path = require('node:path'), os = require('node:os');
const {pathToFileURL} = require('node:url');

const browser = process.env.BROWSER_BIN || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'arcadia-ui-'));
const ui = path.resolve(__dirname, '../ui');
const html = fs.readFileSync(path.join(ui,'index.html'),'utf8')
  .replace(/<meta http-equiv=.*?>/, '<base href="'+pathToFileURL(ui+'/')+'">')
  .replace('<script src="tauri-api.js"></script>', '<script>('+mock.toString()+')()</script>')
  .replace('</body>', '<script>setTimeout('+test.toString()+',100)</script></body>');
const file = path.join(tmp,'check.html');
fs.writeFileSync(file,html);
function mock(){
  window.failures=[];
  window.onerror = (msg,url,line)=>failures.push(msg+' '+line);
  window.onunhandledrejection=e=>failures.push(String(e.reason));
  const games = {};
  for(let i=0;i<28;i++) games[i]={id:String(i),name:'Game '+i,source:'steam',installed:i%3!==0,collections:[],playtime:120};
  const state={version:'2.3.0',detectedClients:[{id:'found-ms-codex',name:'Codex',detected:true}],games,settings:{browser:{},sources:{},ignoredIds:[],scanFolders:[]},running:[],platform:'win32',collections:[],net:{zapret:{},vpn:{}},accounts:{steam:{links:[]},epic:{},gog:{},ea:{},ubisoft:{},battlenet:{},battlestate:{}},extras:{monitor:{installed:true,running:true}}};
  window.api=new Proxy({getState:async()=>state,br:{bounds:()=>{}},win:{},updates:async()=>({ok:true,version:'2.10.0',available:true}),ai:{client:async id=>{window.launched=id;return {ok:true}},pick:async()=>'C:/Apps/My Client.exe'}},{get:(obj,k)=>obj[k]||(()=>Promise.resolve({}))});
}
async function test(){
  try {
    let baseline;
    const check=(v)=>{
      const dims=['.sidebar','.topbar','#view','#wClose'].map(s=>{const e=document.querySelector(s);return [e.offsetLeft,e.offsetTop,e.clientWidth,e.clientHeight]});
      baseline ||= JSON.stringify(dims);
      if(JSON.stringify(dims)!==baseline) failures.push(v+' changed dimensions '+JSON.stringify(dims));
      for(const e of document.querySelectorAll('.topbar,#view,.view-head,.filter-bar,.mc-m,.mon-grid,.ai-card,.modal .body,.store-head,.br-bar,.op-col,.lrow,.lhead')){
        if(e.scrollWidth>e.clientWidth+1) failures.push(v+' '+e.className+' overflow '+(e.scrollWidth-e.clientWidth));
      }
    };
    ui.mon.data=['cpu','gpu','ram','disk'].map(kind=>({name:kind.repeat(35),kind,groups:{Load:[{name:'CPU Total',value:'32,1 %',max:'100 %'}],Temperatures:[{name:'GPU Hot Spot',value:'72 °C'},{name:'GPU Core',value:'55 °C'}]}}));
    for(const view of ['all','favorites','recent','stats','downloads','hidden','uninstalled','missing','ai','store','monitor']){
      ui.view=view;render();check(view);
    }
    const overlay=document.querySelector('.osd-settings');
    overlay.open=true;check('overlay');overlay.open=false;
    const height=document.querySelector('.mon-grid').offsetHeight;
    ui.mon.hist['cpu'.repeat(35)+'|Load|CPU Total']=[1,2];render();
    if(height!==document.querySelector('.mon-grid').offsetHeight) failures.push('chart jump');
    ui.view='ai';render();
    document.querySelector('[data-ai="found-ms-codex"] [data-aia="open"]').click();
    if(window.launched!=='found-ms-codex') failures.push('client');
    await addClient();
    if(!document.querySelector('[data-aia="remove-client"]')) failures.push('add');
    document.querySelector('[data-aia="remove-client"]').click();
    if(aiCfg().clients.length) failures.push('remove');
    ui.view='monitor';
    S.extras.monitor={installed:false,running:false};
    render();check('basic');
    if(!document.querySelector('.mon-grid')) failures.push('native sensors');
    let resolve;
    api.x=()=>new Promise(done=>{resolve=done});
    monPoll(true);monPoll(false);
    resolve({ok:true,hardware:[],fps:{apps:[{}]}});
    await Promise.resolve();
    if(ui.mon.fps||ui.mon.data) failures.push('late data');
    api.x=async()=>{throw new Error('offline')};
    monPoll(true);
    await Promise.resolve();
    if(!ui.mon.err||ui.mon.fps||ui.mon.data) failures.push('sensor error');
    monPoll(false);
    S.settings.view='list';ui.view='all';render();check('list');
    settingsModal();
    const modal=document.querySelector('.settings-modal'), heightBefore=modal.offsetHeight;
    for(const tab of modal.querySelectorAll('[data-tab]')){
      tab.click();
      check(tab.dataset.tab);
      if(modal.offsetHeight!==heightBefore) failures.push('settings height');
    }
    const update=api.updates;
    for(const [result,expected] of [[{ok:true,available:false,version:'2.2.0'},'Обновлений нет'],[{ok:false,error:'offline'},'offline']]){
      api.updates=async()=>result;
      await document.querySelector('#checkUpdate').onclick();
      if(!document.querySelector('#updateStatus').textContent.includes(expected)) failures.push('update '+expected);
    }
    api.updates=update;
    await document.querySelector('#checkUpdate').onclick();
    if(!document.querySelector('#updateStatus').textContent.includes('2.10.0')) failures.push('updates');
    S.pendingUpdate='2.10.0';
    document.querySelector('.settings-modal [data-x]').click();
    settingsModal('about');
    if(document.querySelector('#checkUpdate').textContent!=='Выйти и установить') failures.push('signed update');
  } catch(e){ failures.push(e.stack); }
  window.result='RESULT '+innerWidth+' '+JSON.stringify([...new Set(failures)]);
}
async function run(){
  const edge=await require('playwright-core').chromium.launch({executablePath:browser,headless:true});
  try {
    const page=await edge.newPage();
    await page.route('https://**/*',r=>r.abort());
    page.on('pageerror',err=>console.log(err.message));
    for(const [width,height] of [[1000,640],[1152,720],[1280,800],[1440,900],[1920,1080]]){
      await page.setViewportSize({width,height});
      await page.goto(pathToFileURL(file).href);
      await page.waitForFunction(()=>!!window.result,null,{timeout:5000});
      const line=await page.evaluate(()=>window.result);
      console.log(line);
      if(process.env.PREVIEW && width===1000){
        await page.locator('.settings-modal [data-x]').click();
        for(const v of ['ai','monitor','all']){
          await page.evaluate(v=>{S.settings.view='grid';ui.view=v;ui.aiCat='';ui.mon.data=[{kind:'cpu',name:'CPU',groups:{Load:[{name:'CPU Total',value:'32 %'}]}}];render()},v);
          await page.screenshot({path:path.join(process.env.PREVIEW,v+'.png')});
        }
      }
      if(!line.endsWith('[]')) process.exitCode=1;
    }
  } finally { await edge.close(); fs.rmSync(tmp,{recursive:true,force:true}); }
}
run();
