// Workloads deliberately exclude connection settings, credentials and model IDs.
function readWorkload(){
 return {
  prompt:$('prompt').value, count:+$('count').value, limit:+$('limit').value,
  concurrency:+$('concurrency').value, cold:$('cold').value==='cold',
  unique_prompts:$('unique').value==='unique'
 };
}

const metrics={
 median_first:'First text (ms)', median_latency:'Response (ms)',
 p95_latency:'P95 (ms)', throughput:'Output tok/s', wall_ms:'Wall (ms)'
};
const attributes={
 revision:'Model revision', precision:'Precision / quantization', tokenizer:'Tokenizer',
 template:'Chat template', hardware:'Hardware', settings:'Runtime settings'
};

function differences(runs){
 const unknown=[],different=[];
 for(const [key,label] of Object.entries({model:'Model ID',digest:'Model digest',...attributes})){
  const values=runs.map(r=>r[key]);
  if(values.some(v=>!v))unknown.push(label);
  if(new Set(values.filter(Boolean)).size>1)different.push(label);
 }
 const controlled=!different.length && unknown.every(label=>label==='Model digest');
 return {unknown,different,kind:controlled?'Matched settings · user reported':'Deployment comparison'};
}

function relative(value,base){
 return value==null||base==null||base===0?null:100*(value-base)/base;
}

function setBaseline(report,index){
 report.baseline=index;
 for(const run of report.runs){
  run.delta={};
  for(const key of Object.keys(metrics))run.delta[key]=relative(run[key],report.runs[index][key]);
 }
 return report;
}

function csvCell(value){
 let text=String(value??'');
 // Prevent untrusted model IDs and prompts from becoming spreadsheet formulas.
 if(typeof value==='string' && /^[\s]*[=+@-]|^[\t\r\n]/.test(text))text="'"+text;
 return '"'+text.replaceAll('"','""')+'"';
}

function comparisonCsv(report){
 const records=report.runs.map((run,index)=>{
  const {delta,profile,...target}=run;
  const fields={experiment:report.name,kind:report.kind,baseline:index===report.baseline,
   ...report.workload,...target,unknown:report.unknown.join(' | '),different:report.different.join(' | ')};
  if(report.runs.some(r=>r.profile)){
   for(const key of ['client_gpu_pct','client_cpu_pct','server_waiting','server_kv_pct'])
    fields[key+'_peak']=profile?.metrics[key]?.peak??null;
   fields.prefix_hit_pct=profile?.prefix_hit_pct??null;
  }
  for(const key of Object.keys(metrics))fields[key+'_change_pct']=delta[key];
  return fields;
 });
 return [Object.keys(records[0]),...records.map(Object.values)]
  .map(values=>values.map(csvCell).join(',')).join('\r\n');
}

function setupExperiments(){
 const feedback=text=>$('feedback').textContent=text;
 const storage='inferlab.workloads.v1';
 let presets=new Map();
 try{presets=new Map(JSON.parse(localStorage.getItem(storage)||'[]'))}
 catch{feedback('Saved workloads are unavailable in this browser.')}
 function listPresets(name=''){
  $('presets').replaceChildren(new Option('Saved workloads…',''),...Array.from(presets.keys(),key=>new Option(key,key)));
  $('presets').value=name;
  $('deletePreset').hidden=!name;
 }
 function persist(next,name){
  try{localStorage.setItem(storage,JSON.stringify([...next]))}
  catch{feedback('Cannot save here. Check browser storage permissions and space.');return false}
  presets=next;
  listPresets(name);
  return true;
 }
 function validWorkload(){
  for(const key of ['prompt','count','limit','concurrency'])if(!$(key).reportValidity())return false;
  if(!$('prompt').value.trim()){feedback('Enter a prompt.');return false}
  if(+$('concurrency').value>+$('count').value){feedback('Concurrency cannot exceed requests.');return false}
  return true;
 }
 listPresets();
 $('presets').onchange=()=>{
  const name=$('presets').value;
  $('deletePreset').hidden=!name;
  if(!name)return;
  const settings=presets.get(name);
  for(const key of ['prompt','count','limit','concurrency'])$(key).value=settings[key];
  $('cold').value=settings.cold?'cold':'warm';
  $('unique').value=settings.unique_prompts?'unique':'repeat';
  $('experimentName').value=name;
  restoreSweep(settings.sweep);
  feedback('Workload loaded. Your targets are unchanged.');
 };
 function resetPreset(){
  $('presets').value='';
  $('deletePreset').hidden=true;
 }
 for(const key of ['prompt','count','limit','concurrency','cold','unique']){
  $(key).addEventListener('input',resetPreset);
 }
 $('sweepFields').addEventListener('input',resetPreset);
 $('quick').addEventListener('click',resetPreset);
 $('runs').addEventListener('click',e=>{if(e.target.closest('button'))resetPreset()});
 $('savePreset').onclick=()=>{
  const settings=readWorkload();
  if(!$('sweepPanel').hidden){
   try{settings.sweep=sweepSettings();buildSteps(settings,settings.sweep)}
   catch(error){feedback(error.message);return}
  }else if(!validWorkload())return;
  const name=prompt('Name this workload. The prompt and settings will be stored in this browser.',$('presets').value)?.trim();
  if(!name||presets.has(name)&&!confirm('Replace this saved workload?'))return;
  if(persist(new Map(presets).set(name,settings),name)){
   $('experimentName').value=name;
   feedback('Saved workload · '+name);
  }
 };
 $('deletePreset').onclick=()=>{
  if(!confirm('Delete this saved workload?'))return;
  const next=new Map(presets);
  next.delete($('presets').value);
  if(persist(next,''))feedback('Workload removed.');
 };
 $('toggleCompare').onclick=()=>{
  const open=$('comparison').hidden;
  if(open)showSweep(false);
  $('comparison').hidden=$('targetControls').hidden=!open;
  $('toggleCompare').setAttribute('aria-expanded',String(open));
  $('toggleCompare').textContent=open?'Hide comparison':'Compare engines';
 };
 for(const [key,title] of Object.entries(attributes)){
  const label=document.createElement('label'),input=document.createElement('input');
  label.textContent=title;
  input.id='meta-'+key;
  input.maxLength=200;
  label.append(input);
  $('targetInfo').append(label);
 }
 const targets=[];
 let baseline=0,lastReport;
 function resetReport(){
  lastReport=null;
  $('report').hidden=true;
 }
 function showTargets(){
  const table=$('targets');
  table.replaceChildren();
  $('compare').disabled=targets.length<2;
  $('clearTargets').hidden=!targets.length;
  if(!targets.length)return;
  row(table,['Target','Baseline','Model','Destination',''],true);
  targets.forEach((t,index)=>{
   const radio=document.createElement('input');
   radio.type='radio';
   radio.name='baseline';
   radio.checked=index===baseline;
   radio.setAttribute('aria-label','Baseline '+t.engine+' '+t.model);
   radio.onchange=()=>{
    baseline=index;
    if(lastReport)render(setBaseline(lastReport,index));
   };
   const remove=document.createElement('button');
   remove.textContent='Remove';
   remove.onclick=()=>{
    resetReport();
    targets.splice(index,1);
    if(index<baseline)baseline--;
    else if(index===baseline)baseline=0;
    showTargets();
   };
   row(table,[t.engine,radio,t.model,t.destination,remove]);
  });
 }
 showTargets();
 $('clearTargets').onclick=()=>{resetReport();targets.length=baseline=0;showTargets();feedback('')};
 $('addTarget').onclick=()=>{
  const mode=selectedMode(),model=$('model').value.trim(),destination=$('destination').textContent;
  if(mode==='demo'){feedback('Choose a real engine for comparison. Demo uses simulated data.');return}
  if(!model||!destination||$('refresh').disabled){feedback('Wait for discovery or refresh the connection and select a model.');return}
  if(mode==='ollama'&&!models.includes(model)&&!models.includes(model+':latest')){
   feedback('Select an installed Ollama model. Comparisons never download weights automatically.');return
  }
  const metadata={};
  for(const key of Object.keys(attributes))metadata[key]=$('meta-'+key).value.trim()||null;
  if(targets.some(t=>t.destination===destination&&t.model===model)){
   feedback('Already added. Choose another model or server.');return
  }
  resetReport();
  targets.push({mode,model,destination,engine:$('mode').selectedOptions[0].textContent,address:endpoint(),...metadata});
  for(const key of Object.keys(attributes))$('meta-'+key).value='';
  $('targetInfo').open=false;
  showTargets();
  feedback(targets.length===1?'Baseline added. Choose another connection or model.':'Ready to compare. Review the destinations before running.');
 };
 function render(report){
  $('report').hidden=false;
  $('reportTitle').textContent=report.name+' · '+report.workload.count+' requests per target';
  const notes=[report.kind];
  if(report.different.length)notes.push('Different — '+report.different.join(', '));
  if(report.unknown.length)notes.push('Unknown — '+report.unknown.join(', '));
  notes.push('Change vs baseline. Lower times and higher output rates are better. A dash means unavailable.');
  $('comparisonNote').textContent=notes.join('. ');
  const table=$('comparisonRows');
  table.replaceChildren();
  const profiled=report.runs.some(r=>r.profile);
  row(table,['Target',...Object.values(metrics),...(profiled?['Profile']:[])],true);
  report.runs.forEach((run,index)=>{
   const title=document.createElement('b'),model=document.createElement('small');
   title.textContent=run.engine+(index===report.baseline?' · baseline':'');
   model.textContent=run.model;
   title.append(model);
   const cells=Object.keys(metrics).map(key=>{
    const cell=document.createElement('span'),delta=run.delta[key];
    cell.textContent=optional(run[key]);
    if(index!==report.baseline){
     const change=document.createElement('small');
     change.textContent=delta==null?'—':(delta>0?'+':'')+fmt(delta)+'%';
     cell.append(change);
    }
    return cell;
   });
   if(profiled)cells.push(profileButton(run));
   row(table,[title,...cells]);
  });
  $('comparisonReport').onclick=()=>openReport(report);
  $('exportJson').onclick=()=>openReport(report,'json');
  $('exportCsv').onclick=()=>openReport(report,'csv');
 }
 $('stopComparison').onclick=()=>controller?.abort();
 $('compare').onclick=async()=>{
  if(!validWorkload()||targets.length<2||controller)return;
  const settings={...readWorkload(),profile:$('profileEnabled').checked},runs=[];
  const name=$('experimentName').value.trim()||'Engine comparison';
  controller=new AbortController();
  resetReport();
  $('experimentFields').disabled=$('fields').disabled=true;
  $('stopComparison').hidden=false;
  try{
   for(const {address,...target} of targets){
    const progress=stage=>feedback((runs.length+1)+' / '+targets.length+' · '+target.engine+' · '+stage);
    progress('Preparing…');
    const config={...settings,mode:target.mode,model:target.model};
    const result=await runBenchmark(config,address,progress,true);
    const summary={...target,model:result.config.model,digest:result.digest??null,id:result.id,date:result.date};
    for(const key of Object.keys(metrics))summary[key]=result[key]??null;
    if(result.profile)summary.profile=result.profile;
    runs.push(summary);
    view(result);
   }
   lastReport=setBaseline({schema:1,name,workload:settings,runs,...differences(runs)},baseline);
   render(lastReport);
   feedback('Comparison complete. Export to keep the comparison. Individual runs are in history.');
  }catch(error){
   const message=error.name==='AbortError'?'Cancelled':targets[runs.length]?.engine+' — '+error.message;
   feedback(message+'. Completed targets in history · '+runs.length);
  }finally{
   controller=null;
   $('experimentFields').disabled=$('fields').disabled=false;
   $('stopComparison').hidden=true;
   await historyList();
  }
 };
}
if(typeof document!=='undefined')setupExperiments();
if(typeof module!=='undefined')module.exports={differences,relative,setBaseline,comparisonCsv,csvCell};
