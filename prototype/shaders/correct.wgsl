@group(0) @binding(0) var<storage,read> nodes:array<vec4f>;
@group(0) @binding(1) var<storage,read> base:array<vec4f>;
@group(0) @binding(2) var<storage,read> starts:array<u32>;
@group(0) @binding(3) var<storage,read> links:array<vec2u>;
@group(0) @binding(4) var<storage,read> grad:array<vec4f>;
@group(0) @binding(5) var<storage,read_write> dst:array<vec4f>;
@group(0) @binding(6) var<storage,read_write> state:array<vec4f>;
@group(0) @binding(7) var<uniform> dims:vec4u;
@group(0) @binding(8) var<uniform> coeff:vec4f;
@group(0) @binding(9) var<uniform> total:vec4f;
const B=0.08001049472089802;
fn delta(i:u32)->vec3f{return (nodes[i].xyz-base[i].xyz)/B;}
@compute @workgroup_size(128)
fn main(@builtin(global_invocation_id) id:vec3u){
 let i=id.x;
 if i>=arrayLength(&base){return;}
 let n=dims.w;
 let mx=max(max(i%n,i/n%n),i/n/n);
 let mn=min(min(i%n,i/n%n),i/n/n);
 if select(mx==mn || f32(mx)/f32(n-1u)<0.74, f32(mx)/f32(n-1u)>0.84,low){dst[i]=base[i];return;}
 let x=delta(i);
 var g=coeff.z*(1.0+base[i].w)*x;
 var stride=1u;
 for(var axis=0;axis<3;axis++){
    let j=(i/stride)%n;
    if j>0u{g+=coeff.w*(x-delta(i-stride));}
    if j+1u<n{g+=coeff.w*(x-delta(i+stride));}
    stride*=n;
 }
 for(var k=starts[i];k<starts[i+1u];k++){
    let p=links[k];g+=grad[p.x].xyz*bitcast<f32>(p.y);
 }
 let k=state[i].w;
 let step=0.012*(0.02+0.98*(1.0-k/total.x)*(1.0-k/total.x));
 let avg=0.9*state[i].xyz+0.1*g;
 let sq=0.99*state[i+arrayLength(&base)].xyz+0.01*g*g;
 state[i]=vec4f(avg,k+1.0);
 state[i+arrayLength(&base)]=vec4f(sq,0);
 let update=step*avg/(sqrt(sq)+0.00001);
 let z=base[i].xyz+B*clamp(x-update,vec3f(-0.45),vec3f(0.45));
 dst[i]=vec4f(select(clamp(z,vec3f(0),vec3f(1)),z,spline),1);
}
