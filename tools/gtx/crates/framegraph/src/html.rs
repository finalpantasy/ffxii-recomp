//! One self-contained HTML page: inline CSS and JS, the report JSON embedded, no network.
use serde_json::Value;

const TEMPLATE: &str = r##"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>gtx framegraph</title>
<style>
:root{--bg:#14161a;--fg:#d8dce2;--dim:#8a919c;--line:#2a2e36;--acc:#6cb6ff}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:13px/1.45 Segoe UI,system-ui,sans-serif}
header{padding:12px 18px;border-bottom:1px solid var(--line);display:flex;gap:18px;align-items:center;flex-wrap:wrap}
h1{font-size:16px;margin:0}h2{font-size:14px;margin:22px 0 8px;color:var(--acc)}
main{padding:0 18px 40px}select,input{background:#1d2026;color:var(--fg);border:1px solid var(--line);padding:3px 6px;border-radius:4px}
.stat{color:var(--dim)}.stat b{color:var(--fg)}
table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:3px 8px;border-bottom:1px solid var(--line);vertical-align:top}
th{color:var(--dim);font-weight:600;cursor:pointer;white-space:nowrap}tr.sel{background:#232a36}tr.row{cursor:pointer}tr.row:hover{background:#1b2028}
.mono{font-family:Consolas,monospace;font-size:12px}.bar{display:inline-block;height:9px;background:var(--acc);border-radius:2px;vertical-align:middle}
.tag{display:inline-block;padding:0 6px;border-radius:9px;background:#262c36;color:var(--dim);margin-right:4px}
#detail{position:sticky;top:0;background:#181b21;border:1px solid var(--line);border-radius:6px;padding:8px 12px;margin-top:12px;min-height:40px}
.sw{display:inline-block;width:10px;height:10px;border-radius:2px;margin-right:6px;vertical-align:middle}
.dim{color:var(--dim)}
</style></head><body>
<header><h1>gtx framegraph</h1><label>Frame <select id="frame"></select></label>
<label>Filter <input id="q" placeholder="hash, name, target, kind"></label><span id="stats" class="stat"></span></header>
<main>
<div id="detail" class="dim">Click a pass for its targets, shaders, draws and buffers.</div>
<h2>Passes</h2><table id="passes"></table>
<h2>Render targets</h2><table id="targets"></table>
<h2>Shaders</h2><table id="shaders"></table>
<h2>Constant buffers bound per pass</h2><table id="buffers"></table>
<h2>Constant-buffer uploads (scan)</h2><table id="cbscan"></table>
<h2>Render-target dumps</h2><table id="dumps"></table>
<p class="dim" id="src"></p>
</main>
<script id="data" type="application/json">__DATA__</script>
<script>
const D=JSON.parse(document.getElementById('data').textContent);
const $=id=>document.getElementById(id);
const esc=s=>String(s==null?'':s).replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));
const pal=['#6cb6ff','#f0883e','#7ee787','#d2a8ff','#ff7b72','#e3b341','#56d4dd','#ffa657','#a5d6ff','#bc8cff'];
let F=null,sel=-1,groupColor={};
function sh(s){return s?'<span class="mono">'+esc(s.hash)+'</span>'+(s.name?' <span class="tag">'+esc(s.name)+'</span>':''):'<span class="dim">-</span>'}
function table(id,head,rows,cls){$(id).innerHTML='<tr>'+head.map(h=>'<th>'+h+'</th>').join('')+'</tr>'+rows.join('')}
function match(q,o){return !q||JSON.stringify(o).toLowerCase().includes(q)}
function render(){
 F=D.frames[+$('frame').value];if(!F)return;const q=$('q').value.toLowerCase();
 const s=F.stats;$('stats').innerHTML=['passes','draws','dispatches','clears','targets','shaders'].map(k=>k+' <b>'+s[k]+'</b>').join(' · ')+(s.same_as_previous?' · <b>same as previous frame</b>':'');
 groupColor={};F.targets.forEach((t,i)=>groupColor[t.target]=pal[i%pal.length]);
 const maxd=Math.max(1,...F.passes.map(p=>p.draws));
 table('passes',['#','kind','target','depth','draws','','clr','vs','ps','buffers'],F.passes.filter(p=>match(q,p)).map(p=>
  '<tr class="row'+(p.index===sel?' sel':'')+'" onclick="pick('+p.index+')"><td>'+p.index+'</td><td>'+esc(p.kind)+'</td><td><span class="sw" style="background:'+groupColor[p.group]+'"></span>'+esc(p.rts?p.target.w+'x'+p.target.h+'/'+p.target.format:'-')+(p.rts>1?' <span class="tag">'+p.rts+' rt</span>':'')+'</td><td>'+esc(p.depth?p.depth.w+'x'+p.depth.h:'-')+'</td><td>'+p.draws+(p.dispatches?' +'+p.dispatches+'cs':'')+'</td><td><span class="bar" style="width:'+Math.round(120*Math.log(1+p.draws)/Math.log(1+maxd))+'px"></span></td><td>'+p.clears+'</td><td>'+sh(p.vs)+'</td><td>'+sh(p.ps)+(p.ps_count>1?' <span class="tag">+'+(p.ps_count-1)+'</span>':'')+'</td><td>'+p.buffers.length+'</td></tr>'));
 table('targets',['target / depth','passes','draws'],F.targets.filter(t=>match(q,t)).map(t=>'<tr><td><span class="sw" style="background:'+groupColor[t.target]+'"></span>'+esc(t.target)+'</td><td class="mono">'+t.passes.join(', ')+'</td><td>'+t.draws+'</td></tr>'));
 table('shaders',['hash','stage','name','draws','passes'],F.shaders.filter(t=>match(q,t)).map(t=>'<tr><td class="mono">'+esc(t.hash)+'</td><td>'+t.stage+'</td><td>'+esc(t.name||'')+'</td><td>'+t.draws+(t.draws_partial?' <span class="tag">first of several</span>':'')+'</td><td class="mono">'+t.passes.join(', ')+'</td></tr>'));
 table('buffers',['size','name','owner','passes'],F.buffers.filter(t=>match(q,t)).map(t=>'<tr><td>'+t.size+'</td><td>'+esc(t.name||'')+'</td><td>'+esc(t.owner)+'</td><td class="mono">'+t.passes.join(', ')+'</td></tr>'));
 if(!F.buffers.length)$('buffers').innerHTML='<tr><td class="dim">This capture has no per-pass buffer lines (see the README: requested log lines).</td></tr>';
 const cb=D.constant_buffer_scan.sizes;
 table('cbscan',['size','name','uploads','what the scan found in it'],cb.filter(t=>match(q,t)).map(t=>'<tr><td>'+t.size+'</td><td>'+esc(t.name||'')+'</td><td>'+t.uploads+'</td><td class="mono">'+t.contents.map(c=>'+0x'+c.offset.toString(16)+' '+esc(c.kind)+' x'+c.count).join('<br>')+'</td></tr>'));
 if(!cb.length)$('cbscan').innerHTML='<tr><td class="dim">No [cbscan] lines in the inputs.</td></tr>';
 const du=D.render_target_dumps;
 table('dumps',['#','size','format','samples','% not black','max','file'],du.filter(t=>match(q,t)).map(t=>'<tr><td>'+t.index+'</td><td>'+t.w+'x'+t.h+'</td><td>'+esc(t.format)+'</td><td>'+t.samples+'</td><td>'+t.percent_not_black+'</td><td class="mono">'+esc(t.max)+'</td><td class="mono">'+esc(t.file)+'</td></tr>'));
 if(!du.length)$('dumps').innerHTML='<tr><td class="dim">No render-target dump lines in the inputs.</td></tr>';
 $('src').textContent='Sources: '+D.sources.join(', ');
}
function pick(i){sel=i;const p=F.passes.find(x=>x.index===i);render();
 $('detail').innerHTML='<b>Pass '+p.index+'</b> '+esc(p.kind)+' · target '+esc(p.rts?p.target.w+'x'+p.target.h+'/'+p.target.format:'none')+' · '+p.draws+' draws · vs '+sh(p.vs)+' · ps '+sh(p.ps)
  +(p.details.length?'<pre class="mono">'+p.details.map(esc).join('\n')+'</pre>':'')
  +(p.buffers.length?'<div>'+p.buffers.map(b=>'<span class="tag">slot '+b.slot+' · '+b.size+' B · '+esc(b.owner||b.name||'')+'</span>').join('')+'</div>':'');}
D.frames.forEach((f,i)=>{const o=document.createElement('option');o.value=i;o.textContent='#'+i+' (frame '+f.frame+', '+f.stats.passes+' passes, '+f.stats.draws+' draws)';$('frame').appendChild(o)});
let best=0;D.frames.forEach((f,i)=>{if(f.stats.draws>D.frames[best].stats.draws)best=i});$('frame').value=best;
$('frame').onchange=()=>{sel=-1;render()};$('q').oninput=render;render();
</script></body></html>"##;

pub fn page(model: &Value) -> String {
    let data = serde_json::to_string(model).unwrap_or_default().replace("</", "<\\/");
    TEMPLATE.replace("__DATA__", &data)
}
