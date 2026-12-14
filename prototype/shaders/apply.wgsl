@group(0) @binding(0) var<storage,read> nodes:array<vec4f>;
@group(0) @binding(1) var<storage,read> src:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> dst:array<vec4f>;
@group(0) @binding(3) var<uniform> params:vec4u;

fn warp(x:vec3f)->vec3f{
 return 0.60*x+0.25*log2(1.0+4000.0*x)/log2(4001.0)+0.15*(1.0-log2(1.0+50.0*(1.0-x))/log2(51.0));
}
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) id:vec3u){
 let i=id.x;
 if i>=arrayLength(&src){return;}
 let n=params.x;
 var y=clamp(src[i].xyz,vec3f(0),vec3f(1));
 if params.y!=0u{y=warp(y);}
 let x=y*f32(n-1u);
 let j=min(vec3u(x),vec3u(n-2u));
 let f=x-vec3f(j);
 if params.z!=0u{
   dst[i]=vec4f(cubic_value(j,f,n),src[i].w);
   return;
 }
 let base=j.x+n*(j.y+n*j.z);
 let end=base+1u+n+n*n;
 let hi=select(select(n*n,n,f.y>=f.z),1u,f.x>=max(f.y,f.z));
 let lo=select(select(1u,n,f.y<=f.x),n*n,f.z<=min(f.x,f.y));
 let h=max(f.x,max(f.y,f.z));
 let l=min(f.x,min(f.y,f.z));
 let m=f.x+f.y+f.z-h-l;
 let a=nodes[base].xyz*(1.0-h)+nodes[base+hi].xyz*(h-m);
 let b=nodes[end-lo].xyz*(m-l)+nodes[end].xyz*l;
 dst[i]=vec4f(a+b,src[i].w);
}
