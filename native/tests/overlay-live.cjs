// node native/tests/overlay-live.cjs — OBS drawing adapter contract, no npm dependencies.
const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict');
const html=fs.readFileSync(require('node:path').join(__dirname,'../src/output/overlay.html'),'utf8');
const script=html.match(/<script>([\s\S]*?)<\/script>/)[1];
new vm.Script(script); // Parse the full OBS script, including the polling/animation loop.
const calls=[],drawing=new Proxy({measureText:text=>({width:text.length*8}),createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>k in o?o[k]:(...args)=>calls.push([k,...args]),set:(o,k,v)=>(o[k]=v,true)});
const context=vm.createContext({document:{querySelector:()=>({getContext:()=>drawing})},Date:{now:()=>10000},Image:class{},performance:{now:()=>1},setTimeout(){},requestAnimationFrame(){}});
vm.runInContext(script.slice(0,script.lastIndexOf("fetch('catalog'")),context);
vm.runInContext(`
project={live:{decay:true,globalScale:100,maxGiftSize:150,names:true,avatars:true,heartTotal:1200,heartTestTotal:300},objects:[]};
const gift={id:1,type:'ball',live:true,size:100,x:360,y:640,opacity:80,liveTTL:10000,liveExpireAt:15000,sender:'Người tặng',liveQty:3};
globalThis.result=liveVisual(gift);globalThis.manual=liveVisual({type:'media',size:200,src:'custom.png'});
project.objects=[gift,{id:2,type:'heartjar',size:100}];render(0);
`,context);
assert.equal(context.result.size,74);assert.equal(context.result.opacity,80);
assert.equal(context.manual.src,'custom.png');
assert(calls.some(c=>c[0]==='fillText'&&c[1]==='Người tặng ×3'));
assert(calls.some(c=>c[0]==='fillText'&&c[1]==='1500 tim'));
vm.runInContext(`project.objects[0].liveExpireAt=9000;globalThis.expired=liveVisual(project.objects[0]);project.live.drop=true;project.objects[0].liveDropAt=9000;globalThis.dropped=liveVisual(project.objects[0]);`,context);
assert.equal(context.expired,null);assert(context.dropped.y>1200);
vm.runInContext(`
project.live.drop=false;project.live.decay=false;project.treeOpacity=30;
project.objects[0]={id:1,type:'ball',live:true,anim:-1,treeAttached:true,treeAnchor:{u:.4,v:.6},x:410,y:820,size:70,rot:31,opacity:80};
globalThis.attached=liveVisual(project.objects[0]);project.treeHidden=true;globalThis.hidden=liveVisual(project.objects[0]);
project.objects[0].treeAttached=false;globalThis.detached=liveVisual(project.objects[0]);
`,context);
assert.equal(context.attached.x,410);assert.equal(context.attached.y,820);assert.equal(context.attached.rot,31);
assert.equal(context.attached.size,70);assert.equal(context.attached.opacity,24);
assert.equal(context.hidden,null);assert.equal(context.detached.opacity,80);
console.log('OBS adapter: syntax, decay, expiry, floor placement, sender, combo count, hearts and plain media PASS');
console.log('OBS adapter: Rust-resolved anchor coordinates, rotation, size, inherited opacity and hide/detach PASS');
vm.runInContext(`
project={live:{decay:false,swing:true},objects:[]};
const rest={id:7,type:'ball',live:true,x:350,y:680,size:90,rot:23,born:1000};
globalThis.hangA=liveVisual(rest);Date.now=()=>2400;globalThis.hangB=liveVisual(rest);
project.objects=[rest];render(0);
project.live.drop=true;rest.liveDropAt=2000;globalThis.floorGift=liveVisual(rest);
project.live.drop=false;rest.treeAttached=false;globalThis.freeGift=liveVisual(rest);
globalThis.plainMedia=liveVisual({type:'media',anim:10,x:300,y:500,size:90});
`,context);
assert.notEqual(context.hangA.x,context.hangB.x);
assert.equal(context.hangA._hanger.x,context.hangB._hanger.x);
assert.equal(context.hangA._hanger.y,context.hangB._hanger.y);
const h=context.hangB._hanger;
assert(Math.abs(Math.hypot(context.hangB.x-h.x,context.hangB.y-h.y)-90*1.13)<1e-6);
assert(calls.some(c=>c[0]==='moveTo'&&Math.abs(c[1]-h.x)<1e-6&&Math.abs(c[2]-h.y)<1e-6));
assert(!context.floorGift._hanger);assert(!context.freeGift._hanger);assert(!context.plainMedia._hanger);
console.log('OBS adapter: fixed hook, pendulum motion, cord drawing, floor/detach and original media PASS');
calls.length=0;
vm.runInContext(`
project={treeMode:'3d',tree3dId:'bach-duong',live:{drop:true},objects:[
  {id:11,type:'ball',live:true,treeAttached:true,x:360,y:600,size:90,sender:'A',liveQty:2},
  {id:12,type:'ball',live:true,treeAttached:true,liveDropAt:1000,x:360,y:600,size:90,sender:'Floor',liveQty:1},
]};
globalThis.in3d=is3dMode();
globalThis.skipAttached=isLiveAttached3d(project.objects[0]);
globalThis.keepDropped=!isLiveAttached3d(project.objects[1]);
render(0);
`,context);
assert.equal(context.in3d,true);
assert.equal(context.skipAttached,true);
assert.equal(context.keepDropped,true);
assert(!calls.some(c=>c[0]==='fillText'&&c[1]==='×2'));
assert(calls.some(c=>c[0]==='fillText'&&c[1]==='×1'));
console.log('OBS adapter: 3D tree mode attached LIVE dedupe and floor drop PASS');
calls.length=0;
vm.runInContext(`
Date.now=()=>10000;
project={treeImage:{width:700,height:1080},treeScale:100,treeX:0,treeY:0,objects:[],live:{heartStormFrom:8000,heartStormUntil:20000,heartStormEffects:['snow','garland_sweep','star_crown']}};
globalThis.msActive=activeHeartFx(10000);
render(2000);
globalThis.arcCountActive=0;
`,context);
assert.deepEqual([...context.msActive],['snow','garland_sweep','star_crown']);
assert(calls.filter(c=>c[0]==='arc').length>80,'expected snow + 2D garland sweep arcs during active heart storm');
calls.length=0;
vm.runInContext(`
Date.now=()=>25000;
globalThis.msExpired=activeHeartFx(25000);
render(25000);
`,context);
assert.deepEqual([...context.msExpired],[]);
assert.equal(calls.filter(c=>c[0]==='arc').length,0,'expected zero milestone arcs after storm expiry');
console.log('OBS adapter: heart milestone multi-effects (snow, 2D garland sweep, star crown) & clean expiry PASS');
calls.length=0;
vm.runInContext(`
Date.now=()=>10000;
project={seasonId:'tet',fx:[0],objects:[],live:{}};
render(1500);
`,context);
assert(calls.filter(c=>c[0]==='ellipse').length>=150,'expected 5-petal apricot blossoms (30*5 ellipses) in Tet season');
console.log('OBS adapter: Tet season apricot blossom falling petals PASS');
