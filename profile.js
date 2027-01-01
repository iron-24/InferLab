// Local hardware describes the benchmark client, even for remote servers.
const profiledRuns=new WeakMap();
const profileLabels={
 client_gpu_pct:'Client · GPU activity (%)', client_cpu_pct:'Client · CPU activity (%)',
 client_wired_gib:'Client · wired memory (GiB)', client_compressor_gib:'Client · compressor memory (GiB)',
 client_vram_gib:'Client · GPU memory (GiB)',client_power_w:'Client · GPU power (W)',
 client_gpu_c:'Client · GPU temperature (°C)',server_running:'Server · running requests',
 server_waiting:'Server · waiting requests',server_kv_pct:'Server · KV cache (%)'
};

function profileButton(run){
 if(!run.profile)return '—';
 const button=document.createElement('button');
 button.textContent='Inspect';
 button.onclick=()=>{
  const original=profiledRuns.get(run.profile);
  if(original)view(original);
  else showProfile(run.profile,run.model||run.config.model);
  $('profilePanel').scrollIntoView({block:'center'});
 };
 return button;
}

function showProfile(profile,model){
 const panel=$('profilePanel');
 panel.hidden=!profile;
 if(!profile)return;
 $('profileTitle').textContent='Profile · '+model;
 $('profileCaption').textContent=profile.points.length+' samples over '+(profile.duration_ms/1000).toFixed(2)+' s · Client counters describe the computer running InferLab. Server counters include other traffic.';
 const notes=[...profile.notes];
 if(profile.prefix_hit_pct!=null)notes.unshift('Server prefix cache hit rate during this run · '+fmt(profile.prefix_hit_pct)+'%');
 if(profile.tokens_per_client_gpu_joule!=null)notes.push('Estimated output per client GPU joule · '+profile.tokens_per_client_gpu_joule.toFixed(2));
 $('profileNotes').replaceChildren(...notes.map(note=>{const li=document.createElement('li');li.textContent=note;return li}));
 const select=$('counter'),previous=select.value;
 const keys=Object.keys(profileLabels).filter(k=>profile.metrics[k]);
 select.replaceChildren(...keys.map(k=>new Option(profileLabels[k],k)));
 $('profilePlot').hidden=!keys.length;
 if(!keys.length)return;
 select.value=keys.includes(previous)?previous:keys[0];
 const range=$('profileRange');
 range.max=1000;
 function nearest(ms){
  return profile.points.reduce((best,p,i)=>Math.abs(p.ms-ms)<Math.abs(profile.points[best].ms-ms)?i:best,0);
 }
 const svg=$('profileSvg');
 const width=800,height=120;
 const x=ms=>width*ms/Math.max(profile.duration_ms,.001);
 function add(tag,attrs){
  const node=document.createElementNS('http://www.w3.org/2000/svg',tag);
  for(const [key,val] of Object.entries(attrs))node.setAttribute(key,val);
  svg.append(node);
  return node;
 }
 function plot(){
  const key=select.value,stats=profile.metrics[key];
  const maximum=key.endsWith('_pct')?100:Math.max(1,stats.peak);
  $('profileStats').textContent='Mean '+stats.mean.toFixed(2)+' · Peak '+stats.peak.toFixed(2)+' · '+stats.count+' readings';
  const bottom=height+12+profile.requests.length*8;
  svg.replaceChildren();
  svg.setAttribute('viewBox','0 0 '+width+' '+bottom);
  for(const y of [0,height/2,height])add('line',{x1:0,x2:width,y1:y,y2:y,stroke:'#d9dfec'});
  let path='',last=null,peak=0;
  profile.points.forEach((p,i)=>{
   const v=p.values[key];
   if(v==null){last=null;return}
   if(v===stats.peak)peak=i;
   const px=x(p.ms),py=height*(1-v/maximum);
   path+=(last!=null&&p.ms-last<=750?'L':'M')+px+' '+py+' ';
   last=p.ms;
   add('circle',{cx:px,cy:py,r:3,fill:'#5146dc'});
  });
  add('path',{d:path,fill:'none',stroke:'#5146dc','stroke-width':3});
  profile.requests.forEach((r,i)=>{
   const bar=add('rect',{x:x(r.start_ms),y:height+10+i*8,width:Math.max(2,x(r.end_ms-r.start_ms)),height:6,rx:2,fill:'#19847d'});
   const title=document.createElementNS(svg.namespaceURI,'title');
   title.textContent='Request '+r.request+' · '+fmt(r.end_ms-r.start_ms)+' ms';
   bar.append(title);
  });
  const cursor=add('line',{y1:0,y2:bottom,stroke:'#17253c','stroke-width':1.5,'stroke-dasharray':'4 3'});
  function inspect(index){
   const p=profile.points[index];
   if(!p)return;
   range.value=Math.round(x(p.ms)*1000/width);
   cursor.setAttribute('x1',x(p.ms));
   cursor.setAttribute('x2',x(p.ms));
   const active=profile.requests.filter(r=>r.start_ms<=p.ms&&p.ms<=r.end_ms).map(r=>'#'+r.request);
   $('profileValue').textContent=(p.ms/1000).toFixed(3)+' s · '+(p.values[key]?.toFixed(2)??'No reading')+' · '+(active.length?'Active '+active.join(', '):'No active requests');
  }
  range.oninput=()=>inspect(nearest(+range.value*profile.duration_ms/1000));
  range.onkeydown=e=>{
   if(!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key))return;
   e.preventDefault();
   const i=nearest(+range.value*profile.duration_ms/1000);
   inspect(i+(['ArrowLeft','ArrowDown'].includes(e.key)?-1:1));
  };
  svg.onpointermove=e=>{
   const bounds=svg.getBoundingClientRect();
   const ms=(e.clientX-bounds.left)/bounds.width*profile.duration_ms;
   inspect(nearest(ms));
  };
  inspect(peak);
 }
 select.onchange=plot;
 plot();
}
