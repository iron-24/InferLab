// Import data only. Never use a file's destination to select a server.
function experimentInfo(data){
 const requireValue=(ok,message='Choose an InferLab run, comparison or workload JSON file.')=>{
  if(!ok)throw Error(message);
 };
 const integer=(n,min,max)=>Number.isInteger(n)&&n>=min&&n<=max;
 function settings(c){
  requireValue(c&&typeof c.prompt==='string'&&c.prompt.trim()&&Array.from(c.prompt).length<=4000&&
   integer(c.count,1,50)&&integer(c.limit,8,512)&&integer(c.concurrency??1,1,50)&&
   ['cold','unique_prompts','profile'].every(k=>c[k]===undefined||typeof c[k]==='boolean'),'Invalid workload settings.');
  return {prompt:c.prompt,count:c.count,limit:c.limit,concurrency:c.concurrency??1,
   cold:c.cold??false,unique_prompts:c.unique_prompts??false,profile:c.profile??false};
 }
 function result(r){
  requireValue(r&&typeof r.model==='string'&&['ollama','external','demo'].includes(r.mode));
  for(const key of ['median_first','median_latency','p95_latency','throughput','wall_ms']){
   if((key==='throughput'||key==='wall_ms')&&r[key]==null)continue;
   requireValue(Number.isFinite(r[key])&&r[key]>=0,'Invalid benchmark measurements.');
  }
 }
 function single(r){
  requireValue(r?.config&&Array.isArray(r.rows)&&r.rows.length&&
   (r.schema_version==null||integer(r.schema_version,1,4)));
  const c=settings(r.config);
  requireValue(c.concurrency<=c.count&&r.rows.length+(r.failures?.length??0)===c.count&&
   r.rows.every(row=>typeof row?.text==='string'&&Number.isFinite(row.latency_ms)&&row.latency_ms>0));
  result({...r,model:r.config.model,mode:r.config.mode});
  return c;
 }
 requireValue(data&&typeof data==='object');
 if(Array.isArray(data.runs)){
  requireValue(data.schema===1&&integer(data.runs.length,2,100)&&integer(data.baseline,0,data.runs.length-1));
  const base=settings(data.workload);
  requireValue(base.concurrency<=base.count);
  data.runs.forEach(result);
  return {kind:'Comparison',base,entries:data.runs,baseline:data.baseline};
 }
 if(Array.isArray(data.steps)){
  requireValue(data.schema===1&&integer(data.steps.length,1,10)&&data.recipe&&typeof data.recipe.steps==='string'&&
   ['concurrency','context','output','rate','sustained','dataset'].includes(data.recipe.kind));
  requireValue(typeof data.model==='string'&&['ollama','demo','external'].includes(data.mode));
  const base=settings(data.base);
  const recipe={kind:data.recipe.kind,steps:data.recipe.steps};
  if(recipe.kind==='dataset'){
   requireValue(typeof data.recipe.dataset==='string'&&data.recipe.dataset.length<=32000);
   recipe.dataset=data.recipe.dataset;
  }
  if(recipe.kind==='sustained'){requireValue(integer(data.recipe.seconds,1,50));recipe.seconds=data.recipe.seconds}
  const entries=data.steps.map(step=>{
   if(!step.result){requireValue(typeof step.error==='string');return null}
   single(step.result);
   return step.result;
  });
  return {kind:'Workload',base,recipe,entries};
 }
 const base=single(data);
 const plan=data.config.load;
 if(plan?.prompts?.length)requireValue(Array.isArray(plan.prompts)&&plan.prompts.length===base.count&&
  plan.prompts.every(p=>typeof p==='string'&&p.trim()&&!/[\r\n]/.test(p)&&Array.from(p).length<=4000));
 if(plan?.requests_per_second!=null)requireValue(integer(plan.requests_per_second,1,50));
 return {kind:'Run',base,entries:[data]};
}

function escapeReport(value){
 return String(value).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
}

// The shareable variant is constructed only from fixed labels and validated
// numeric settings. Raw files, strings and prompt hashes stay out of the HTML.
function reportHtml(data,info,redact=true){
 const {kind,base,entries,baseline,recipe}=info;
 const number=n=>Number.isFinite(n)?n.toFixed(2):'—';
 const ref=entries[baseline];
 const barMax=Math.max(1,...entries.map(r=>r?.median_latency||0));
 const simulated=entries.some(r=>(r?.config?.mode??r?.mode)==='demo')||data.mode==='demo';
 const title=kind==='Comparison'?'Engine comparison':kind==='Workload'?'Workload results':'Benchmark results';
 const settings=[base.count+' requests',base.concurrency+' in flight',base.limit+' token cap',
  base.cold?'Cold':'Warm',base.unique_prompts?'Numbered prompts':'Repeated prompt'];
 if(recipe){
  const skip={concurrency:1,output:2,dataset:0,sustained:0}[recipe.kind];
  if(skip!==undefined)settings.splice(skip,1);
  if(recipe.kind==='dataset')settings.pop();
 }
 const rows=entries.map((r,i)=>{
  let label=kind==='Comparison'?'Target '+(i+1):kind==='Workload'?'Step '+(i+1):'Run';
  if(i===baseline)label+=' · baseline';
  if(!r)return '<tr><td>'+label+'</td><td colspan="6">Incomplete</td></tr>';
  const c=kind==='Comparison'?null:r.config;
  if(recipe){
   const n=c.load?.requests_per_second;
   const labels={concurrency:(c.concurrency??1)+' in flight',output:c.limit+' token cap',
    context:Array.from(c.prompt).length+' characters',dataset:c.count+' prompts',
    rate:number(n)+' req/s',sustained:number(n)+' req/s × '+recipe.seconds+' s'};
   label=labels[recipe.kind];
  }
  if(!redact)label+=' · '+escapeReport(c?.model??r.model);
  const change=ref?.median_latency>0?100*(r.median_latency/ref.median_latency-1):null;
  const delta=ref&&i!==baseline&&change!=null?'<small>'+(change>0?'+':'')+number(change)+'% vs baseline</small>':'';
  return '<tr><td>'+label+'</td><td>'+number(r.median_first)+'</td><td>'+number(r.median_latency)+delta+
   '<div class="bar" style="width:'+100*r.median_latency/barMax+'%"></div></td><td>'+number(r.p95_latency)+
   '</td><td>'+number(r.throughput)+'</td><td>'+number(r.wall_ms)+'</td><td>'+(Array.isArray(r.failures)?r.failures.length:0)+'</td></tr>';
 }).join('');
 const hardware=entries.map((r,i)=>{
  const m=r?.profile?.metrics;
  if(!m)return '';
  const values=[['Client GPU peak','client_gpu_pct','%'],['Client CPU peak','client_cpu_pct','%'],
   ['Server queue peak','server_waiting',''],['Server KV peak','server_kv_pct','%']]
   .filter(([,k])=>Number.isFinite(m[k]?.peak))
   .map(([label,k,unit])=>label+' '+number(m[k].peak)+unit);
  return values.length?'<p>#'+(i+1)+' · '+values.join(' · ')+'</p>':'';
 }).join('');
 const comparison=ref?'<p>Check model versions, hardware and runtime settings before attributing changes to an engine. Negative latency changes mean faster responses.</p>':'';
 const details=redact?'':'<details><summary>Private experiment data</summary><pre>'+escapeReport(JSON.stringify(data,null,2))+'</pre></details>';
 return '<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">'+
  '<meta http-equiv="Content-Security-Policy" content="default-src &#39;none&#39;; style-src &#39;unsafe-inline&#39;"><title>InferLab · '+title+'</title>'+
  '<style>body{background:#f5f6fa;color:#1a2640;font:15px/1.5 system-ui;margin:0 auto;max-width:1100px;padding:4%}header{font-weight:700;color:#5146dc}h1{letter-spacing:-1px;margin:12px 0 0}p,footer,small{color:#53637e}section{background:white;border:1px solid #dce2ef;border-radius:14px;overflow:auto;margin:16px 0}table{border-collapse:collapse;width:100%;font-size:13px;font-variant-numeric:tabular-nums}td,th{padding:14px 10px;text-align:right;border-bottom:1px solid #e9edf4}td:first-child,th:first-child{text-align:left;overflow-wrap:anywhere;min-width:100px}td:first-child{font-weight:600}.bar{height:5px;background:#5547d9;margin-top:6px;border-radius:4px}small{display:block;white-space:nowrap}footer,details{font-size:13px;margin-top:18px}summary{cursor:pointer}pre{white-space:pre-wrap;overflow-wrap:anywhere}@media print{body{background:white}section{overflow:visible}}</style>'+
  '<body><header>◩ InferLab · '+(redact?'Redacted report':'Private report')+'</header><h1>'+title+'</h1>'+
  (simulated?'<strong>Simulated measurements</strong>':'')+(data.cancelled?'<strong> · Cancelled, partial results</strong>':'')+
  '<p>'+settings.join(' · ')+'</p><section><table><thead><tr><th>Result</th><th>First text (ms)</th><th>Median (ms)</th><th>P95 (ms)</th><th>Output tok/s</th><th>Wall (ms)</th><th>Failed or dropped</th></tr></thead><tbody>'+
  rows+'</tbody></table></section>'+comparison+(hardware?'<h2>Hardware and server counters</h2>'+hardware:'')+
  '<footer>Bars show relative median response time. A dash means unavailable. '+(redact?'Prompts, responses, identifiers and endpoints omitted.':'Contains private data. Review before sharing.')+'</footer>'+details+'</body></html>';
}

function openReport(data,format='html',imported=false){
 const info=experimentInfo(data);
 if(info.recipe){
  const plan=buildSteps(info.base,info.recipe);
  if(info.entries.length>plan.length)throw Error('More results than planned steps.');
 }
 const select=$('reportFormat'),redact=$('redact');
 $('shareTitle').textContent=imported?'Reopen '+info.kind.toLowerCase():'Review export';
 $('restoreReport').hidden=!imported;
 select.querySelector('[value="csv"]').disabled=info.kind!=='Comparison'||imported;
 select.value=format;
 redact.checked=true;
 function preview(){
  const html=select.value==='html';
  $('redactLabel').hidden=!html;
  $('shareWarning').textContent=html&&redact.checked?
   'Shareable summary. Names, prompts, responses, addresses and raw details are omitted.':
   'Private file. Review prompts, outputs, server addresses, names and metadata before sharing.';
  $('sharePreview').hidden=!html;
  $('rawPreview').hidden=html;
  const text=html?reportHtml(data,info,redact.checked):select.value==='csv'?comparisonCsv(data):JSON.stringify(data,null,2);
  // Create the sandbox after the dialog is visible so it has a viewport.
  const frame=document.createElement('iframe');
  frame.id='sharePreview';
  frame.title='Offline report preview';
  frame.setAttribute('sandbox','');
  frame.hidden=!html;
  if(html)frame.srcdoc=text;
  $('sharePreview').replaceWith(frame);
  $('rawPreview').textContent=html?'':text;
  const ext=select.value;
  $('downloadReport').textContent='Download '+ext.toUpperCase();
  $('downloadReport').onclick=()=>{
   const link=document.createElement('a');
   const type={html:'text/html',json:'application/json',csv:'text/csv'}[ext];
   link.href=URL.createObjectURL(new Blob([text],{type:type+';charset=utf-8'}));
   link.download='inferlab-'+info.kind.toLowerCase()+(html&&redact.checked?'':'-private')+'.'+ext;
   link.click();
   setTimeout(()=>URL.revokeObjectURL(link.href),1000);
   $('share').close();
  };
 }
 select.onchange=redact.onchange=preview;
 $('restoreReport').onclick=()=>{
  if(controller)return;
  const c=info.base;
  $('presets').value='';
  $('deletePreset').hidden=true;
  for(const key of ['prompt','count','limit','concurrency'])$(key).value=c[key];
  $('cold').value=c.cold?'cold':'warm';
  $('unique').value=c.unique_prompts?'unique':'repeat';
  $('profileEnabled').checked=c.profile;
  if(!$('comparison').hidden)$('toggleCompare').click();
  $('sweepResults').hidden=true;
  $('sweepStatus').textContent='';
  if(info.recipe)restoreSweep(info.recipe);
  else if(info.kind==='Run')restoreStep(data.config);
  else showSweep(false);
  if(data.mode==='demo'||data.config?.mode==='demo'){
   $('mode').value='demo';
   $('mode').onchange();
  }
  if(info.kind==='Comparison'){
   $('clearTargets').click();
   $('toggleCompare').click();
   $('experimentName').value=typeof data.name==='string'?data.name.slice(0,80):'';
  }
  $('share').close();
  const hint=info.kind==='Comparison'?
   'Add the intended targets again before comparing. Original models · '+data.runs.map((r,i)=>r.model+(i===info.baseline?' (baseline)':'')).join(', '):
   'Review the connection, model and prompt before running. Original model · '+(info.kind==='Run'?data.config.model:data.model);
  $('feedback').textContent='Workload restored. '+hint+' No request has been sent.';
 };
 $('share').showModal();
 preview();
}

if(typeof document!=='undefined'){
 $('closeShare').onclick=()=>$('share').close();
 $('importExperiment').onclick=()=>$('experimentFile').click();
 $('experimentFile').onchange=async e=>{
  const file=e.target.files[0];
  e.target.value='';
  if(!file)return;
  try{
   if(file.size>32*1024*1024)throw Error('Choose a JSON file up to 32 MiB.');
   const data=JSON.parse(await file.text());
   openReport(data,'html',true);
  }catch(error){
   $('feedback').textContent=error instanceof SyntaxError||error instanceof TypeError?
    'Cannot open this file. Choose an InferLab experiment JSON export.':error.message;
  }
 };
}
if(typeof module!=='undefined')module.exports={experimentInfo,reportHtml};
