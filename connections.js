// Only connection preferences go into browser storage. Handles live in this tab.
const activeServers = new Map();
const preference = url => saved.find(item => item.url === url);
function serverHeaders(url, settings) {
 const headers = {'X-InferLab-URL':url};
 if(settings?.session) headers['X-InferLab-Session']=settings.session;
 if(settings?.noUsage) headers['X-InferLab-No-Usage']='1';
 return headers;
}
function targetHeaders(url) {
 if(!url) return {};
 const settings=activeServers.get(url)||preference(url);
 if(settings?.protected&&!settings.session) throw Error('Select Reconnect and enter the API key for '+url);
 return serverHeaders(url,settings);
}
function connectionActions(){
 $('forget').hidden=!preference(endpoint())&&!activeServers.has(endpoint());
 $('reconnect').hidden=!endpoint();
}
async function connectRequest(body,headers={}){
 const response=await fetch('/connect',{method:'POST',headers:{
  'Content-Type':'application/json','X-InferLab-Connect':'1',...headers
 },body:JSON.stringify(body)});
 if(!response.ok) throw Error('Cannot contact InferLab. Reopen the dashboard from the terminal link.');
 const info=await response.json();
 if(info.error) throw Error(info.error
  .replace('Check --api-key-env and server access.', 'Check your API key and server access.')
  .replace('try --no-usage','select Skip token counts under Compatibility')
  .replace('Check --url.', 'Check the server address.'));
 return info;
}
async function checkSelected(url){
 const item=preference(url);
 if(item?.stored&&!activeServers.has(url)){
  const info=await connectRequest({action:'test',url,unlock:true,noUsage:item.noUsage});
  activeServers.set(url,{...item,session:info.session});
  return info;
 }
 return inspect(url);
}
function baseAddress(input){
 const raw=input.trim();
 const value=/^[a-z]+:\/\//i.test(raw)?raw:(/^(localhost|127\.0\.0\.1|\[::1\])[:/]/i.test(raw)?'http://':'https://')+raw;
 let url;
 try{url=new URL(value);}catch{throw Error('Enter a server address like http://localhost:8000/v1');}
 if(!['https:','http:'].includes(url.protocol)||url.username||url.password||/[?#]/.test(raw))
  throw Error('Use HTTP or HTTPS without credentials, query parameters or fragments.');
 url.pathname=url.pathname.replace(/\/+$/,'').replace(/\/(chat\/completions|models)$/,'')||'/v1';
 return url.href;
}
function releaseServer(session){
 if(session) connectRequest({action:'disconnect',session}).catch(()=>{});
}
$('forget').onclick=async()=>{
 const url=endpoint(),item=preference(url);
 try{
  await connectRequest({action:'disconnect',url,session:activeServers.get(url)?.session,deleteKey:!!(item||activeServers.get(url))?.stored});
  activeServers.delete(url);
  saved=saved.filter(s=>s.url!==url);
  saveList();
  [...$('mode').options].find(o=>o.value===url)?.remove();
  $('mode').value='demo';
  $('mode').onchange();
 }catch(error){$('hint').textContent=error.message;}
};

let pendingServer;
function connectionStep(checked){
 $('credentials').hidden=checked;
 $('selection').hidden=$('back').hidden=!checked;
 $('connectTitle').textContent=checked?'Choose a model':'Connect a server';
 $('connectButton').textContent=checked?'Use connection':'Test connection';
 $('connectError').textContent='';
 $('manualId').value='';
 if(!checked){
  releaseServer(pendingServer?.session);
  pendingServer=null;
 }
}
function openConnection(url=''){
 $('connectForm').reset();
 connectionStep(false);
 const item=activeServers.get(url)||preference(url);
 $('apiUrl').value=url;
 $('alias').value=item?.name||'';
 $('noUsage').checked=!!item?.noUsage;
 $('connect').showModal();
 if(url) $('apiKey').focus();
}
$('add').onclick=()=>openConnection();
$('reconnect').onclick=()=>openConnection(endpoint());
$('close').onclick=()=>$('connect').close();
$('connect').oncancel=e=>{if($('connectButton').disabled)e.preventDefault();};
$('connect').onclose=()=>{
 $('apiKey').value='';
 connectionStep(false);
};
$('back').onclick=()=>connectionStep(false);
$('remember').onchange=()=>{
 $('saveLabel').hidden=!$('remember').checked||!$('apiKey').value.trim();
};
function resetProbe(){
 $('manualId').hidden=!!$('connectModel').value;
 $('probeStatus').textContent='Optional · Sends one request capped at 16 tokens. Usage charges may apply.';
}
$('connectModel').onchange=$('manualId').oninput=resetProbe;
function selectedServerModel(){
 const id=$('connectModel').value||$('manualId').value.trim();
 if(!id) throw Error('Enter the exact model ID from your server.');
 return id;
}
function connectionBusy(busy){
 for(const el of $('connectForm').elements) el.disabled=busy;
}
$('probe').onclick=async()=>{
 connectionBusy(true);
 $('probeStatus').textContent='Waiting for a streamed response…';
 try{
  const result=await connectRequest({action:'stream',model:selectedServerModel()},serverHeaders(pendingServer.url,pendingServer));
  $('probeStatus').textContent=result.usage?'Streaming works · Token counts available':'Streaming works · Latency only, no token counts';
 }catch(error){$('probeStatus').textContent=error.message+' Check the model or go Back to adjust compatibility.';}
 finally{connectionBusy(false);}
};
async function testServer(){
 const url=baseAddress($('apiUrl').value);
 const noUsage=$('noUsage').checked;
 $('connectError').textContent='Checking server and models…';
 const info=await connectRequest({action:'test',url,key:$('apiKey').value,noUsage});
 pendingServer={...info,url,noUsage};
 $('checkedServer').textContent=info.engine+' · '+info.models.length+' models · '+url;
 $('metricsCheck').textContent=info.metrics?'vLLM metrics available':'No public vLLM metrics detected. You can still benchmark.';
 $('connectModel').replaceChildren(...info.models.map(m=>new Option(m,m)),new Option('Enter a model ID…',''));
 if(endpoint()===url&&info.models.includes($('model').value)) $('connectModel').value=$('model').value;
 resetProbe();
 $('remember').onchange();
 connectionStep(true);
}
async function useServer(){
 const model=selectedServerModel();
 const {url,noUsage}=pendingServer;
 const name=$('alias').value.trim()||new URL(url).host;
 const remember=$('remember').checked;
 const old=activeServers.get(url)||preference(url);
 let stored=!!old?.stored;
 if(stored&&(!remember||!pendingServer.session)){
  if(!confirm('Remove the previously saved key for '+url+' from the system credential store?')) return;
  await connectRequest({action:'disconnect',url,deleteKey:true});
  stored=false;
 }
 if(remember&&$('saveKey').checked&&pendingServer.session){
  $('connectError').textContent='Saving key…';
  const info=await connectRequest({action:'test',url,key:$('apiKey').value,noUsage,persist:true});
  releaseServer(pendingServer.session);
  pendingServer={...info,url,noUsage};
  stored=!!info.stored||stored;
 }
 const item={url,name,noUsage,protected:!!pendingServer.session,stored};
 releaseServer(activeServers.get(url)?.session);
 activeServers.set(url,{...item,session:pendingServer.session});
 saved=saved.filter(s=>s.url!==url);
 if(remember)saved.push(item);
 const existing=[...$('mode').options].find(o=>o.value===url);
 if(existing) existing.textContent=name;
 else addOption(name,url);
 $('mode').value=url;
 $('model').value=model;
 revision++;
 $('refresh').disabled=false;
 connectionActions();
 showInfo(pendingServer);
 saveList();
 if(pendingServer.warning) $('hint').textContent=pendingServer.warning;
 else if(stored&&!$('saveKey').checked) $('hint').textContent='Using this key for the session. Your previously saved key is unchanged.';
 pendingServer=null;
 $('connect').close();
}
$('connectForm').onsubmit=async e=>{
 e.preventDefault();
 connectionBusy(true);
 try{
  if(pendingServer) await useServer();
  else await testServer();
 }catch(error){$('connectError').textContent=error.message;}
 finally{connectionBusy(false);}
};
discover();
historyList();
