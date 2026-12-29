const test = require('node:test');
const assert = require('node:assert/strict');
const {differences, relative, setBaseline, comparisonCsv, csvCell} = require('../experiments.js');

test('relative changes use the selected baseline and preserve missing measurements', () => {
 const report = {runs:[{median_latency:100, throughput:null},{median_latency:125, throughput:10}]};
 setBaseline(report,0);
 assert.equal(report.runs[1].delta.median_latency,25);
 assert.equal(report.runs[1].delta.throughput,null);
 setBaseline(report,1);
 assert.equal(report.runs[0].delta.median_latency,-20);
 assert.equal(report.runs[0].delta.throughput,null);
 assert.equal(relative(10,0),null);
 assert.equal(relative(0,10),-100);
});

test('unknown settings or unequal model artifacts prevent a controlled comparison', () => {
 const target = {model:'A',digest:'hash',revision:'v1',precision:'fp16',
  tokenizer:'a',template:'b',hardware:'M4',settings:'default'};
 assert.match(differences([target,target]).kind,/Matched/);
 const result = differences([target,{...target,digest:'other',precision:null}]);
 assert.deepEqual(result.different,['Model digest']);
 assert.deepEqual(result.unknown,['Precision / quantization']);
 assert.match(result.kind,/Deployment/);
});

test('CSV preserves workload, escapes quotes and protects spreadsheet text', () => {
 const report=setBaseline({name:'=1+1',kind:'Deployment comparison',unknown:[],different:[],
  workload:{prompt:'a, "b"\nc'},runs:[{median_latency:100},{median_latency:80}]},0);
 const csv=comparisonCsv(report);
 assert.ok(csv.includes('"a, ""b""\nc"'));
 assert.ok(csv.includes("'=1+1"));
 assert.ok(csv.includes('"-20"'));
 assert.equal(csvCell('  +1'),'"\'  +1"');
 assert.equal(csvCell(null),'""');
});
