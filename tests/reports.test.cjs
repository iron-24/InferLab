const test=require('node:test');
const assert=require('node:assert/strict');
const {reportHtml,experimentInfo}=require('../reports.js');
const settings={count:1,limit:16,prompt:'Private prompt </pre><script>alert(1)</script>'};
const timing={median_first:1,median_latency:40,p95_latency:41,throughput:5,wall_ms:40};
const target={...timing,model:'Private model',engine:'Private engine',mode:'external',destination:'https://private.example/v1'};
const run={...timing,config:{...settings,mode:'external',model:target.model},rows:[{latency_ms:40,text:'Private output'}]};
const comparison={schema:1,name:'Private name',workload:settings,runs:[target,{...target,median_latency:50}],baseline:0};
const sweep={schema:1,base:settings,model:'Private model',mode:'external',recipe:{kind:'dataset',dataset:'Private text',steps:''},steps:[{result:run}]};

test('shareable HTML excludes free text from every export type',()=>{
 for(const data of [run,comparison,sweep]){
  const html=reportHtml(data,experimentInfo(data));
  assert.doesNotMatch(html,/private|<script|https?:|<img/i);
  assert.match(html,/40.00/);
 }
 assert.match(reportHtml(comparison,experimentInfo(comparison)),/25.00% vs baseline/);
});
test('private HTML escapes content and contains a restrictive policy',()=>{
 const html=reportHtml(run,experimentInfo(run),false);
 assert.match(html,/Private output/);
 assert.match(html,/&lt;script&gt;/);
 assert.doesNotMatch(html,/<script/);
 assert.match(html,/Content-Security-Policy/);
});
test('invalid files, impossible counts and missing results are rejected',()=>{
 for(const input of [{},null,{...run,rows:[]},{...run,config:{...run.config,count:51}},
  {...comparison,baseline:2},{...comparison,schema:2},{...sweep,steps:[]},
  {...sweep,recipe:{kind:'sustained',steps:'1',seconds:'<img>'}}]){
  assert.throws(()=>experimentInfo(input));
 }
});
test('load plans can be restored without server details',()=>{
 const info=experimentInfo(sweep);
 assert.deepEqual(info.recipe,sweep.recipe);
 assert.equal(info.base.prompt,settings.prompt);
 assert.equal(info.base.model,undefined);
 assert.equal(info.base.destination,undefined);
});
