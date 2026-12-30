// A recipe changes one dimension of a fixed workload. Model selection stays local.
const recipes={
 concurrency:['1, 2, 4','Concurrent requests','Increase the number in flight. Requests per step must cover the largest value.'],
 context:['256, 1024, 3072','Prompt lengths (characters)','Prepend repeatable filler to the prompt. Lengths are characters before any request numbering, not tokenizer counts.'],
 output:['16, 32, 64','Output token caps','Measure different generation limits. A model can finish before the cap.'],
 rate:['1, 2, 5','Requests per second','Schedule evenly spaced arrivals. Requests that find all slots busy are counted as dropped.'],
 sustained:['1','Requests per second','Hold one arrival rate for the selected duration. Rate × seconds must be at most 50.'],
 dataset:['','','Run each nonempty line once in order, up to 50 prompts. Saving includes the full dataset.']
};

function buildSteps(base,recipe){
 const {kind,steps,dataset,seconds}=recipe;
 const prompts=kind==='dataset'?dataset.split(/\r?\n/).map(s=>s.trim()).filter(Boolean):[];
 if(kind==='dataset'&&!prompts.length)throw Error('Enter at least one prompt or choose a text file.');
 const values=kind==='dataset'?[prompts.length]:steps.split(',').map(s=>Number(s.trim()));
 if(values.length>10||values.some(n=>!Number.isInteger(n)||n<1))
  throw Error('Use 1–10 positive whole numbers separated by commas.');
 if(kind==='sustained'&&(values.length!==1||!Number.isInteger(seconds)||seconds<1))
  throw Error('Enter one request rate and a whole number of seconds.');
 if(!Object.hasOwn(recipes,kind))throw Error('Choose a test type.');
 return values.map(value=>{
  const config={...base,load:{}};
  delete config.sweep;
  let label;
  switch(kind){
   case 'concurrency':config.concurrency=value;label=value+' in flight';break;
   case 'output':config.limit=value;label=value+' tokens';break;
   case 'context':{
    const extra=value-Array.from(base.prompt).length;
    if(extra<0||value>4000)throw Error('Use lengths between your prompt length and 4000 characters.');
    const filler='Example context. ';
    config.prompt=filler.repeat(Math.ceil(extra/filler.length)).slice(0,extra)+base.prompt;
    label=value+' chars';break;
   }
   case 'dataset':
    if(!prompts.length||prompts.some(p=>Array.from(p).length>4000))throw Error('Enter one prompt per line, up to 4000 characters each.');
    config.load.prompts=prompts;
    config.prompt=prompts[0];
    config.count=prompts.length;
    label=prompts.length+' prompts';break;
   case 'sustained':
   case 'rate':
    if(value>50)throw Error('Use rates up to 50 requests per second.');
    config.load.requests_per_second=value;
    if(kind==='sustained')config.count=seconds*value;
    label=value+' req/s'+(kind==='sustained'?' × '+seconds+'s':'');break;
  }
  if(!config.prompt.trim())throw Error('Enter a prompt in Configuration.');
  for(const [n,min,max,message] of [
   [config.count,1,50,'Use 1–50 requests per step.'],
   [config.limit,8,512,'Use output caps from 8 to 512 tokens.'],
   [config.concurrency,1,config.count,'Set concurrency between 1 and the number of requests per step.']
  ])if(!Number.isInteger(n)||n<min||n>max)throw Error(message);
  if(new TextEncoder().encode(JSON.stringify(config)).length>32000)throw Error('Use fewer or shorter dataset prompts to fit the 32 KB request limit.');
  return {label,value,config};
 });
}

function measureStep(result){
 const times=result.rows.map(r=>r.latency_ms).sort((a,b)=>a-b);
 const failures=result.failures||[];
 const dropped=failures.filter(f=>f.dropped).length;
 const {count,load}=result.config;
 return {
  offered_rps:load.requests_per_second??null,
  achieved_rps:times.length*1000/result.wall_ms,
  successful:times.length,dropped,failed:failures.length-dropped,
  failure_pct:100*(failures.length-dropped)/count,loss_pct:100*failures.length/count,
  p50_ms:result.median_latency,p95_ms:result.p95_latency,
  p99_ms:times[Math.ceil(times.length*.99)-1],
  output_tps:result.throughput
 };
}

function saturation(kind,steps){
 if(!['concurrency','rate','sustained'].includes(kind))return '';
 for(let i=0;i<steps.length;i++){
  const {summary:s,label,value}=steps[i];
  if(!s)continue;
  if(s.dropped)return 'Capacity limit at '+label+' — scheduled arrivals were dropped.';
  if(s.failed)continue;
  if(s.offered_rps&&s.achieved_rps<.9*s.offered_rps)
   return 'Possible saturation at '+label+' — achieved rate below 90% of offered rate. Check end-of-run drain time.';
  const prev=steps[i-1];
  if(kind==='concurrency'&&prev?.summary&&!prev.summary.loss_pct&&value>prev.value&&
     s.achieved_rps<=1.05*prev.summary.achieved_rps&&s.p95_ms>prev.summary.p95_ms)
   return 'Possible saturation at '+label+' — at most 5% more requests/s with higher P95.';
 }
 return 'No clear saturation signal in successful steps.';
}

function sweepSettings(){
 const kind=$('sweepKind').value;
 const recipe={kind,steps:$('steps').value};
 if(kind==='dataset')recipe.dataset=$('dataset').value;
 if(kind==='sustained')recipe.seconds=+$('duration').value;
 return recipe;
}
function showSweep(open){
 if(open&&!$('comparison').hidden)$('toggleCompare').click();
 $('sweepPanel').hidden=!open;
 $('toggleSweep').textContent=open?'Hide generator':'Generate workload';
 $('toggleSweep').setAttribute('aria-expanded',String(open));
 if(open)previewSweep();
}
function restoreSweep(recipe){
 showSweep(!!recipe);
 if(!recipe)return;
 $('sweepKind').value=recipe.kind;
 $('steps').value=recipe.steps;
 if(recipe.dataset!=null)$('dataset').value=recipe.dataset;
 if(recipe.seconds!=null)$('duration').value=recipe.seconds;
 $('datasetFile').value='';
 previewSweep();
}
function restoreStep(c){
 if(!c.load){showSweep(false);return}
 if(c.load.prompts?.length)restoreSweep({kind:'dataset',steps:'',dataset:c.load.prompts.join('\n')});
 else if(c.load.requests_per_second)restoreSweep({kind:'rate',steps:String(c.load.requests_per_second)});
 else restoreSweep({kind:'concurrency',steps:String(c.concurrency||1)});
}

function previewSweep(){
 if($('sweepPanel').hidden)return;
 const recipe=sweepSettings();
 const [,title,hint]=recipes[recipe.kind];
 $('stepsTitle').textContent=title;
 $('stepsLabel').hidden=recipe.kind==='dataset';
 $('datasetBox').hidden=recipe.kind!=='dataset';
 $('durationLabel').hidden=recipe.kind!=='sustained';
 $('sweepHint').textContent=hint;
 try{
  const plan=buildSteps(readWorkload(),recipe);
  const total=plan.reduce((sum,s)=>sum+s.config.count,0);
  const latency=current?.config.model===$('model').value&&current.config.mode===selectedMode()?current.median_latency/1000:null;
  const seconds=plan.reduce((sum,{config:c})=>sum+(c.cold?0:1)* (latency||1)+
   Math.max(c.count/(c.load.requests_per_second||Infinity),Math.ceil(c.count/c.concurrency)*(latency||1)),0);
  const target=selectedMode()==='demo'?'Simulated':$('model').value||'Choose a model below';
  $('planSummary').textContent=target+' · '+plan.length+' steps · '+total+' requests'+(plan[0].config.cold?'':' + '+plan.length+' warm-ups')+
   ' · ~'+Math.ceil(seconds)+'s ('+(latency?'last median':'assumes 1s/request')+', excludes model loading)';
  $('startSweep').disabled=false;
 }catch(e){
  $('planSummary').textContent=e.message;
  $('startSweep').disabled=true;
 }
}

function renderSweep(report){
 $('sweepResults').hidden=false;
 $('sweepTitle').textContent=report.model+' · '+report.kind;
 const table=$('sweepTable');
 table.replaceChildren();
 row(table,['Step','OK / total','Offered /s','Achieved /s','Failed','Dropped','Loss','P50 ms','P95 ms','P99 ms','Output tok/s'],true);
 const issues=[];
 for(const step of report.steps){
  const {label,summary:s,result,error}=step;
  if(!s){
   row(table,[label,'Incomplete','—','—','—','—','—','—','—','—','—']);
   issues.push(label+' · '+error);
   continue;
  }
  row(table,[label,s.successful+' / '+result.config.count,s.offered_rps??'Unpaced',s.achieved_rps.toFixed(2),
   s.failed+' ('+fmt(s.failure_pct)+'%)',s.dropped,fmt(s.loss_pct)+'%',fmt(s.p50_ms),fmt(s.p95_ms),fmt(s.p99_ms),optional(s.output_tps)]);
  for(const f of result.failures||[])issues.push(label+' · #'+f.request+' · '+f.error);
 }
 $('sweepIssues').replaceChildren(...issues.map(text=>{const div=document.createElement('div');div.textContent=text;return div}));
 $('sweepNote').textContent=(report.mode==='demo'?'Simulated data only. ':saturation(report.kind,report.steps)+' ')+
  'Loss includes failed and dropped requests. Percentiles use successful responses only.';
 $('sweepJson').onclick=()=>{
  const link=document.createElement('a');
  link.href=URL.createObjectURL(new Blob([JSON.stringify(report,null,2)],{type:'application/json'}));
  link.download='inferlab-workload.json';
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),1000);
 };
}

async function runSweep(){
 if(controller)return;
 const mode=selectedMode(),model=mode==='demo'?'Simulator':$('model').value.trim();
 const status=message=>$('sweepStatus').textContent=message;
 if(mode!=='demo'&&(!model||$('refresh').disabled))return status('Select a model after discovery finishes.');
 if(mode==='ollama'&&!models.includes(model)&&!models.includes(model+':latest'))return status('Choose an installed Ollama model and refresh.');
 const recipe=sweepSettings(),base=readWorkload(),address=endpoint();
 let plan;
 try{plan=buildSteps(base,recipe)}catch(e){status(e.message);return}
 const report={schema:1,mode,model,kind:recipe.kind,recipe,base,steps:[],started:new Date().toISOString(),
  destination:mode==='demo'?null:$('destination').textContent};
 controller=new AbortController();
 $('fields').disabled=$('sweepFields').disabled=$('experimentFields').disabled=true;
 $('stopSweep').hidden=$('sweepProgress').hidden=false;
 $('sweepResults').hidden=true;
 $('sweepProgress').max=plan.length;
 $('sweepProgress').value=0;
 try{
  for(const {label,value,config} of plan){
   const step={label,value};
   const progress=stage=>status('Step '+(report.steps.length+1)+' / '+plan.length+' · '+label+' · '+stage);
   progress('Preparing…');
   try{
    step.result=await runBenchmark({...config,mode,model},address,progress,true);
    step.summary=measureStep(step.result);
    view(step.result);
   }catch(error){
    if(error.name==='AbortError'){report.cancelled=true;break}
    step.error=error.message;
    step.config=config;
   }
   report.steps.push(step);
   $('sweepProgress').value=report.steps.length;
   renderSweep(report);
  }
  const incomplete=report.steps.filter(s=>s.error||s.summary.loss_pct).length;
  status((report.cancelled?'Cancelled':'Finished')+' · '+report.steps.length+' of '+plan.length+' steps processed · '+incomplete+' with issues. Export to keep the full report.');
 }finally{
  controller=null;
  $('fields').disabled=$('sweepFields').disabled=$('experimentFields').disabled=false;
  $('stopSweep').hidden=$('sweepProgress').hidden=true;
  await historyList();
  previewSweep();
 }
}

if(typeof document!=='undefined'){
 $('toggleSweep').onclick=()=>showSweep($('sweepPanel').hidden);
 $('sweepKind').onchange=()=>{
  $('steps').value=recipes[$('sweepKind').value][0];
  previewSweep();
 };
 $('sweepFields').oninput=previewSweep;
 $('fields').addEventListener('input',previewSweep);
 $('fields').addEventListener('change',previewSweep);
 $('datasetFile').onchange=async()=>{
  const file=$('datasetFile').files[0];
  if(!file)return;
  if(file.size>32000){$('dataset').value='';previewSweep();$('planSummary').textContent='Choose a text file under 32 KB.';return}
  try{$('dataset').value=await file.text()}
  catch{$('dataset').value='';previewSweep();$('planSummary').textContent='Could not read this file. Paste your prompts instead.';return}
  previewSweep();
 };
 $('startSweep').onclick=runSweep;
 $('stopSweep').onclick=()=>controller?.abort();
}
if(typeof module!=='undefined')module.exports={buildSteps,measureStep,saturation};
