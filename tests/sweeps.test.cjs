const test=require('node:test');
const assert=require('node:assert/strict');
const {buildSteps,measureStep,saturation}=require('../sweeps.js');
const base={prompt:'Example',count:4,limit:32,concurrency:1,cold:false,unique_prompts:false};

test('saved sweep replays the same configurations without changing the base',()=>{
 const recipe={kind:'concurrency',steps:'1, 2, 4'};
 const plan=buildSteps(base,recipe);
 assert.deepEqual(plan.map(s=>s.config.concurrency),[1,2,4]);
 assert.deepEqual(plan,buildSteps(base,JSON.parse(JSON.stringify(recipe))));
 assert.equal(base.concurrency,1);
 assert.deepEqual(buildSteps(base,{kind:'output',steps:'8, 64'}).map(s=>s.config.limit),[8,64]);
});

test('context counts code points and keeps the user prompt intact',()=>{
 const config=buildSteps({...base,prompt:'Test 🦀'},{kind:'context',steps:'256'})[0].config;
 assert.equal(Array.from(config.prompt).length,256);
 assert.ok(config.prompt.endsWith('Test 🦀'));
});

test('dataset and paced plans derive the right number of requests',()=>{
 const data=buildSteps(base,{kind:'dataset',dataset:'first\r\n\nsecond'})[0].config;
 assert.deepEqual(data.load.prompts,['first','second']);
 assert.equal(data.count,2);
 const sustained=buildSteps(base,{kind:'sustained',steps:'2',seconds:15})[0].config;
 assert.equal(sustained.count,30);
 assert.equal(sustained.load.requests_per_second,2);
});

test('invalid sweeps are rejected before the first request',()=>{
 for(const recipe of [
  {kind:'rate',steps:'1,51'}, {kind:'context',steps:'2'},
  {kind:'output',steps:'7'}, {kind:'concurrency',steps:'5'},
  {kind:'dataset',dataset:' '}, {kind:'sustained',steps:'2',seconds:26}
 ])assert.throws(()=>buildSteps(base,recipe));
});

test('load accounting separates transport failures, drops and successful completions',()=>{
 const summary=measureStep({config:{count:4,load:{requests_per_second:4}},wall_ms:1250,
  failures:[{dropped:true},{dropped:false}],rows:[{latency_ms:80},{latency_ms:20}],
  median_latency:50,p95_latency:80,throughput:null});
 assert.equal(summary.achieved_rps,1.6);
 assert.equal(summary.offered_rps,4);
 assert.equal(summary.p99_ms,80);
 assert.equal(summary.failed,1);
 assert.equal(summary.failure_pct,25);
 assert.equal(summary.loss_pct,50);
 assert.match(saturation('rate',[{label:'4 req/s',summary}]),/dropped/);
});
