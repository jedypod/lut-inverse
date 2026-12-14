@group(0) @binding(0) var<storage,read> error:array<vec4f>;
@group(0) @binding(1) var<storage,read> deriv:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> grad:array<vec4f>;
@group(0) @binding(3) var<uniform> dims:vec4u;
@group(0) @binding(4) var<uniform> coeff:vec4f;

@group(0) @binding(5) var<uniform> options:vec4f;
// D2 transpose times D2. Only hue wraps. Omit invalid triples at open ends.
fn bending(i:i32,stride:i32,len:i32,k:i32)->vec3f{
 let x=(i/stride)%len;
 let d=k*stride;
 let m=len*stride;
 let a=i-2*d+select(0,m,x<2*k);
 let b=i-d+select(0,m,x<k);
 let c=i+d-select(0,m,x+k>=len);
 let e=i+2*d-select(0,m,x+2*k>=len);
 let y=error[i].xyz;
 let u=error[b].xyz;
 let v=error[c].xyz;
 var g=vec3f(0);
 if stride==1 || x>=2*k{g+=error[a].xyz-2*u+y;}
 if stride==1 || (x>=k && x+k<len){g-=2*(u-2*y+v);}
 if stride==1 || x+2*k<len{g+=y-2*v+error[e].xyz;}
 var slope=vec3f(0);
 if stride==1 || x>=k{slope+=y-u;}
 if stride==1 || x+k<len{slope+=y-v;}
 return coeff.x*g+options.y*slope;
}
@compute @workgroup_size(128)
fn main(@builtin(global_invocation_id) id:vec3u){
 let i=i32(id.x);
 if id.x>=arrayLength(&error){return;}
 if low{grad[i]=vec4f(coeff.y*error[i].xyz*deriv[i].xyz,0);return;}
 let h=i32(dims.x);
 let s=i32(dims.y);
 let l=i32(dims.z);
 var g=vec3f(0);
 for(var k=1;k<=3;k+=2){
 let w=select(0.25,1.0,k==1);
 g+=w*(bending(i,1,h,k)+bending(i,h,s,k)+bending(i,h*s,l,k));
 }
 let weight=select(1.0,options.z,i>=h*s*l);
 let t=1.0-f32((i/h)%s)/f32(s-1);
 let sat=1.0-0.82*t*t;
 let boost=select(1.0+options.w*(1.0-smoothstep(0.45,0.75,sat)),1.0,i>=h*s*l);
 grad[i]=vec4f(weight*(g+coeff.y*boost*error[i].xyz)*deriv[i].xyz,0);
}
